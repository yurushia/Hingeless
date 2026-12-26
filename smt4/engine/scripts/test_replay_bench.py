"""Run with python3 -B scripts/test_replay_bench.py."""
import csv
import json
from pathlib import Path
import runpy
import tempfile
from types import SimpleNamespace
import unittest


bench = SimpleNamespace(**runpy.run_path(Path(__file__).with_name("replay-bench.py")))
HEADER = ("frame scene between unix_us interval_us guest_us work_us present_us "
          "reserve_us refills skips dropped dump extra_interval_us extra_work_us extra_present_us").split()


def save(path, data):
    path.write_text(json.dumps(data), encoding="utf-8")


def columns(path, rows):
    with path.open("w", newline="") as f:
        writer = csv.writer(f, delimiter="\t")
        writer.writerow(HEADER)
        writer.writerows(rows)


class Bench(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name)
        self.route = {"game": "iv", "frames": 5, "sha": "input", "seed": bench.fingerprint({})}
        self.plan = {"routes": {"r": self.route}, "samples": [
            {"key": "r", "first": 2, "last": 5, "scene": "World", "target": 90}
        ]}
        save(self.home/"plan.json", self.plan)
        self.args = SimpleNamespace(partial=True, plan=self.home/"plan.json",
                                    before=[self.run_dir("A")], after=[self.run_dir("B")])

    def run_dir(self, tag):
        folder = self.home/tag
        folder.mkdir()
        d = dict(key="r", game="iv", mode="rt", frames=5, tape="input", seed=self.route["seed"],
                 scale="2", cache="warm", output="1280x800", hd="native", pack="off", binary=tag,
                 power="APU", trial=tag, save={}, values=dict(unmapped=0, completed=5, presented=5,
                                                              audio_samples=100, direct=950))
        save(folder/"result.json", d)
        rows = []
        for i, (t, gap) in enumerate([(10, 0), (26, 16), (58, 16), (70, 0), (115, 57)], 1):
            rows.append([i, "World", 0, 1000*t, 1000*gap, 0, 2000, 1000, 0, int(i==5), int(i>=4),
                         0, 0, 16000 if i==3 else 0, 1500 if i==3 else 0, 500 if i==3 else 0])
        columns(folder/"mido.tsv", rows)
        (folder/"power.tsv").write_text("unix_us\tapu_uW\n0\t6000000\n120000\t6000000\n")
        return folder

    def test_present_intervals_and_queue_events(self):
        report = bench.compare(self.args)
        stats = report["stats"]["iv/native/selected/after"]
        self.assertEqual(report["missing"], [("r", "hd")])
        self.assertEqual(stats["p95_ms"], 57)
        self.assertEqual(stats["work_p95_ms"], 5)
        self.assertEqual(stats["stalls"], 1)
        self.assertEqual(stats["refills"], 1)
        self.assertEqual(stats["skips"], 1)
        self.assertEqual(stats["intervals"], 4)
        self.assertEqual(stats["watts"], 6)
        self.assertEqual(stats["joules"], .63)

    def test_mismatched_progress_input_or_quality(self):
        f = self.home/"B"/"result.json"
        for index, replacement in [("presented", 4), ("completed", 4), ("direct", 0),
                                   ("audio_samples", 99), ("unmapped", 1), ("binary", "A"),
                                   ("tape", "another"), ("scale", "3"), ("pack", "not off"),
                                   ("cache", "cold"), ("save", {"slot": "different"})]:
            d = bench.read_json(f)
            original = f.read_bytes()
            (d if index in d else d["values"])[index] = replacement
            save(f, d)
            with self.subTest(index=index), self.assertRaises(ValueError):
                bench.compare(self.args)
            f.write_bytes(original)

    def test_incomplete_or_repeated(self):
        self.args.partial = False
        with self.assertRaisesRegex(ValueError, "Missing runs"):
            bench.compare(self.args)
        self.args.partial = True
        self.args.after *= 2
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            bench.compare(self.args)

    def test_profile_requires_copy_and_fixed_clock(self):
        tape = self.home/"inputs.txt"
        tape.write_text("1 0 0 0\n")
        with self.assertRaisesRegex(ValueError, "fixed"):
            bench.profile(self.home, tape, None, bench.fingerprint({}), None)
        tape.write_text("clock 123\n")
        seed = self.home/"seed"
        seed.mkdir()
        (seed/"slot").write_bytes(b"original")
        data = self.home/"trial"
        data.mkdir()
        env = bench.profile(data, tape, seed, bench.fingerprint(bench.user_tree(seed)), None)
        (data/"user/slot").write_bytes(b"updated")
        self.assertEqual((seed/"slot").read_bytes(), b"original")
        self.assertEqual(env["MIDO_METRICS"], "1")
        self.assertEqual(env["XDG_CONFIG_HOME"], str(data/"config"))
        with self.assertRaisesRegex(ValueError, "Starting files"):
            bench.profile(self.home, tape, seed, bench.fingerprint({}), None)

    def test_warm_trials_never_write_to_the_primer(self):
        tape = self.home/"inputs.txt"
        tape.write_text("clock 123\n")
        primer = self.home/"primer"
        primer.mkdir()
        (primer/"shader").write_text("first")
        for i in range(2):
            run = self.home/f"trial-{i}"
            env = bench.profile(run, tape, None, self.route["seed"], primer)
            game = Path(env["XDG_CACHE_HOME"])
            self.assertEqual((game/"shader").read_text(), "first")
            (game/"shader").write_text("later")
            (game/"new").write_text("added")
        self.assertEqual((primer/"shader").read_text(), "first")
        self.assertFalse((primer/"new").exists())
        with self.assertRaisesRegex(ValueError, "inside the warm cache"):
            bench.profile(primer/"trial", tape, None, self.route["seed"], primer)

    def test_warm_repeats_match_each_other_per_build(self):
        for side, paths in (("A", self.args.before), ("B", self.args.after)):
            paths.append(self.run_dir(side + "2"))
            for path in paths:
                data = bench.read_json(path/"result.json")
                data.update(binary=side, primer_sha256=side, sampling="ramp")
                save(path/"result.json", data)
        bench.compare(self.args)
        path = self.args.after[1]/"result.json"
        for key in ("primer_sha256", "sampling"):
            data = bench.read_json(self.args.after[0]/"result.json")
            data[key] = "different"
            save(path, data)
            with self.assertRaisesRegex(ValueError, "between repeats"):
                bench.compare(self.args)

    def test_hd_decoding_and_native_bypass(self):
        path = self.args.after[0]
        data = bench.read_json(path/"result.json")
        data["values"]["decoded"] = "3"
        save(path/"result.json", data)
        with self.assertRaisesRegex(ValueError, "native mode"):
            bench.load_run(path, self.plan)
        data.update(hd="hd", pack="my-pack")
        save(path/"result.json", data)
        self.assertEqual(bench.load_run(path, self.plan)[2]["decoded"], 3)
        data["values"]["decoded"] = "0"
        save(path/"result.json", data)
        with self.assertRaisesRegex(ValueError, "did not decode"):
            bench.load_run(path, self.plan)

    def test_actual_scale_must_match_requested(self):
        file = self.home/"B/result.json"
        data = bench.read_json(file)
        data["values"]["resolution"] = 1
        save(file, data)
        with self.assertRaisesRegex(ValueError, "resolution"):
            bench.compare(self.args)

    def test_refuse_stale_survey(self):
        info = dict(game="iv", sha="first", save={}, goal={}, frames=121)
        save(self.home/"routes", {"r": info})
        args = SimpleNamespace(routes=self.home/"routes", survey=self.home, skip=1,
                               length=90, targets=[50, 90], partial=True)
        for field in ["goal", "tape", "seed"]:
            save(self.home/"r.json", {field: "another"})
            with self.assertRaisesRegex(ValueError, "reference|disagree"):
                bench.select(args)

    def test_integrate_power(self):
        power = [(0, 2), (100_000, 4), (200_000, 6)]
        self.assertAlmostEqual(bench.watt_seconds(power, 50_000, 150_000), .4)
        self.assertIsNone(bench.watt_seconds(power, 1, 220_000))
        self.assertIsNone(bench.watt_seconds([(0, 2), (2_000_000, 4)], 1, 100))

    def test_select_ignores_single_spike_and_boot(self):
        route = dict(game="iv", frames=301, sha="x", save={})
        save(self.home/"routes", {"r": route})
        save(self.home/"r.json", dict(matches=True, unmapped=0, frames=301))
        rows = []
        for f in range(1, 302):
            scene = "Field" if f <= 181 else "World"
            cost = 9_000_000 if f in (1, 4) else (2000 if f < 182 else 3000)
            rows.append([f, scene, 0, f, 1, 5, cost, 0, 0, 0, 0, 0, 0, 0, 0, 0])
        columns(self.home/"r.tsv", rows)
        args = SimpleNamespace(routes=self.home/"routes", survey=self.home, skip=1, length=90,
                               targets=[50, 90], partial=True)
        picked = bench.select(args)
        self.assertEqual([s["first"] for s in picked["samples"]], [2, 92, 182])
        self.assertEqual(picked["samples"][0]["score_us"], 2000)
        self.assertIn("iv/Movie", picked["missing"])
        rows[100][12] = 1
        columns(self.home/"r.tsv", rows)
        with self.assertRaisesRegex(ValueError, "screenshots"):
            bench.select(args)


if __name__ == "__main__":
    unittest.main()
