#!/usr/bin/env python3
"""Pick replay windows once, then compare paced SDL runs of those windows.

Example (run separately for each cache policy):
  replay-bench.py survey routes.json survey/ --game iv --binary MASAKADO --rom IV
  replay-bench.py survey routes.json survey/ --game iva --binary DAGDA --rom IVA
  replay-bench.py select routes.json survey/ plan.json
  replay-bench.py record plan.json intro fixture/ A1 --binary GAME --rom ROM --display 1280x800@60
  replay-bench.py compare plan.json report.json --before results/A* --after results/B*

For warm repeats, add --keep-cache to a cold record run, then pass that
run's cache/ to --cache for each repeat. Prime each build and quality
separately. Keep primer runs out of the warm results.

The private route map is keyed by recording ID. Each entry contains game,
frames, tape (raw replay with a fixed clock), sha (input SHA-256), user (seed
directory or null), save and goal (starting and final file hashes relative to
user/). Paths are relative to the routes file. Survey and record require a
private SDL display. Only survey uses unpaced playback and dummy audio.
Copy the selected tape to fixture/inputs.txt and its seed to fixture/user/.
Each timed run directory contains mido.tsv, optional power.tsv (unix_us,
apu_uW), and result.json. See load_run for the pairing keys. Keep the same
HID tape, starting files, clock, resolution, output and HD content across A/B.
"""
import argparse
import bisect
import collections
import csv
from contextlib import ExitStack
import hashlib
import json
import math
import os
import re
import shutil
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

SCENES = ("Field", "World", "Combat", "Fusion", "Menu", "Movie", "Dialogue")
STEP_US = 1e6 / 59.8312


def read_json(path):
    return json.loads(path.read_text(encoding="utf-8"))


def fingerprint(tree):
    return hashlib.sha256(json.dumps(tree, sort_keys=True).encode()).hexdigest()


def quantile(ordered, percent):
    if ordered:
        return ordered[max(0, math.ceil(len(ordered) * percent / 100) - 1)]
    return None


def chunks(values, n):
    for i in range(0, len(values), n):
        yield values[i:i+n]


def windows(path, count, skip, length):
    """Group by actual scene and score sustained cost, ignoring isolated spikes."""
    def emit(first, scene, values):
        # Full windows carry equal weight. Include a short scene only
        # when it lasted at least half a window. Never span a transition.
        for offset in range(0, max(len(values) - length + 1, 1), length):
            group = values[offset:offset + length]
            if len(group) * 2 < length or scene not in SCENES:
                continue
            block = [sum(c) / len(c) for c in chunks(group, 30)]
            yield scene, first + offset, len(group), statistics.median(block)

    with path.open() as f:
        columns = next(f).strip().split("\t")
        i, kind, work, present, dumped = map(
            columns.index, ("frame", "scene", "work_us", "present_us", "dump")
        )
        extra = [columns.index(k) for k in ("extra_work_us", "extra_present_us") if k in columns]
        first, previous, values, frame = 1, None, [], 0
        for frame, line in enumerate(f, 1):
            row = line.split("\t")
            if int(row[i]) != frame or int(row[dumped]):
                raise ValueError(f"{path} has non-contiguous ticks or screenshots at {frame}")
            if frame <= skip:
                continue
            if row[kind] != previous:
                yield from emit(first, previous, values)
                previous, first, values = row[kind], frame, []
            values.append(int(row[work]) + int(row[present]) +
                          sum(int(row[c]) for c in extra))
        yield from emit(first, previous, values)
        if frame != count:
            raise ValueError(f"{path} has {frame} frames, expected {count}")


def select(args):
    routes = read_json(args.routes)
    dist = collections.defaultdict(list)
    rejected, accepted, work = {}, {}, collections.Counter()
    games = sorted({v["game"] for v in routes.values()})
    profiles = {}
    for key, route in sorted(routes.items()):
        manifest = args.survey / f"{key}.json"
        if not manifest.is_file() and args.partial:
            continue
        info = read_json(manifest)
        if info.get("tape", route["sha"]) != route["sha"] or info.get(
                "seed", fingerprint(route["save"])) != fingerprint(route["save"]):
            raise ValueError(f"{manifest} and route map disagree")
        if "goal" in info and info["goal"] != fingerprint(route["goal"]):
            raise ValueError(f"{manifest} uses a different final save reference")
        profile_id = info.get("binary"), info.get("scale")
        if profiles.setdefault(route["game"], profile_id) != profile_id:
            raise ValueError(f"Mixed discovery settings or binaries in {manifest}")
        if not info["matches"] or info["unmapped"] or info["frames"] != route["frames"]:
            rejected[key] = "progress, length or unmapped access"
            continue
        game = route["game"]
        accepted[key] = {k: route[k] for k in ("game", "frames", "sha")}
        accepted[key]["seed"] = fingerprint(route["save"])
        work[game] += route["frames"]
        path = args.survey / f"{key}.tsv"
        for scene, frame, size, score in windows(path, route["frames"], args.skip, args.length):
            dist[game, scene].append((score, key, frame, size))
    plan = dict(length=args.length, skip=args.skip, frames=work, rejected=rejected,
                accepted=len(accepted), total=len(routes), discovery=profiles, routes={}, samples=[], distribution={})
    missing = []
    for game in games:
        for scene in SCENES:
            ordered = sorted(dist[game, scene])
            if not ordered:
                missing.append(f"{game}/{scene}")
                continue
            costs = [v[0] for v in ordered]
            plan["distribution"][f"{game}/{scene}"] = {
                "windows": len(costs), "recordings": len({v[1] for v in ordered}),
                "work_us": {str(p): round(quantile(costs, p), 2) for p in (10, 50, 90, 95, 99)},
            }
            used = []
            for pct in sorted(set(args.targets)):
                # Choose a close representative with a short boot prefix.
                # Bound both rank and score error so outliers or an unusually
                # cheap startup cannot substitute for a demanding scene.
                center = math.ceil(len(ordered) * pct / 100) - 1
                score = costs[center]
                width = math.floor(len(ordered) * .04)
                choices = []
                for j in range(max(0, center - width), min(len(costs), center + width + 1)):
                    cost, key, first, size = ordered[j]
                    if abs(cost - score) > score * .08 or (key, first) in used:
                        continue
                    end = first + size - 1
                    choices.append((end, abs(cost - score), j, key, first))
                if not choices:  # A sole window is measured once, not once per target.
                    continue
                end, _, j, key, first = min(choices)
                used.append((key, first))
                plan["routes"][key] = accepted[key]
                plan["samples"].append(dict(game=game, scene=scene, target=pct, key=key,
                    first=first, last=end, percentile=round((j+1) * 100 / len(costs), 2),
                    score_us=round(costs[j], 2), target_us=round(score, 2)))
    plan["missing"] = missing
    if missing and not args.partial:
        raise ValueError(f"No qualifying recording for {', '.join(missing)}")
    return plan


def load_run(path, plan):
    data = read_json(path / "result.json")
    key = data["key"]
    route = plan["routes"][key]
    if data["mode"] != "rt" or data["game"] != route["game"] or data["tape"] != route["sha"]:
        raise ValueError(f"{path} is not a matching paced replay")
    if data["seed"] != route["seed"] or int(data["values"]["unmapped"]) != 0:
        raise ValueError(f"{path} has the wrong save or unmapped reads")
    with (path / "mido.tsv").open() as stream:
        rows = [{k: (v if k == "scene" else int(v)) for k, v in r.items()}
                for r in csv.DictReader(stream, delimiter="\t")]
    if len(rows) != data["frames"] or any(r["dump"] or r["frame"] != i
                                           for i, r in enumerate(rows, 1)):
        raise ValueError(f"{path} has incomplete or captured frames")
    counts = data["values"]
    if not rows or "extra_interval_us" not in rows[0]:
        raise ValueError(f"{path} needs metrics with separate correction intervals")
    shown = 1 + sum((r["interval_us"] > 0) + (r["extra_interval_us"] > 0) for r in rows)
    if shown != int(counts["presented"]) or len(rows) != int(counts["completed"]):
        raise ValueError(f"{path} has incorrect presentation or tick counts")
    cumulative = ("unix_us", "skips", "dropped", "refills")
    if any(b[k] < a[k] for a, b in zip(rows, rows[1:]) for k in cumulative):
        raise ValueError(f"{path} has reversed timestamps or counters")
    actual = counts.get("actual_scale" if data["game"] == "iva" else "resolution")
    if actual is not None and int(actual) != int(data["scale"]):
        raise ValueError(f"{path} fell back to a different internal resolution")
    if data["hd"] not in ("hd", "native") or (data["pack"] == "off") != (data["hd"] == "native"):
        raise ValueError(f"{path} has inconsistent HD status")
    decoded = int(counts["decoded"]) if "decoded" in counts else None
    if data["hd"] == "hd" and decoded == 0:
        raise ValueError(f"{path} did not decode any replacement textures")
    if data["hd"] == "native" and decoded:
        raise ValueError(f"{path} decoded textures in native mode")
    power = []
    if (path / "power.tsv").is_file():
        with (path / "power.tsv").open() as stream:
            power = [(int(r["unix_us"]), int(r["apu_uW"]) * 1e-6)
                     for r in csv.DictReader(stream, delimiter="\t")]
    identity = tuple(data[k] for k in ("key", "frames", "hd", "scale", "cache",
                                       "output", "pack", "power"))
    # Both replays use the same input. A change in progress invalidates a speedup.
    direct = counts["direct"] if "direct" in counts else counts["direct_instructions"]
    progress = (fingerprint(data["save"]), int(counts["audio_samples"]), int(direct))
    return identity, progress, dict(rows=rows, power=power, path=path.name,
                                    trial=data["trial"], binary=data["binary"], decoded=decoded,
                                    sampling=data.get("sampling"), primer=data.get("primer_sha256"))


def watt_seconds(power, start, end):
    """Integrate sensor readings only if the interval is fully covered."""
    if not power or power[0][0] > start or power[-1][0] < end:
        return None
    total = 0.
    for (t, p), (u, q) in zip(power, power[1:]):
        lo, hi = max(t, start), min(u, end)
        if t >= u or (hi > lo and u - t > 1_000_000):
            return None
        if hi > lo:
            midpoint = (lo + hi) * .5
            total += (hi - lo) * (p + (q-p) * ((midpoint - t) / (u - t)))
    return total / 1e6


class Stats:
    def __init__(self):
        self.gaps, self.costs = [], []
        self.counts = collections.Counter()
        self.seconds = self.joules = 0.
        self.complete = True

    def add(self, run, first, last):
        rows = run["rows"]
        if not 1 < first <= last <= len(rows):
            raise ValueError("Missing lead-in or end of interval")
        prev, end = rows[first-2], rows[last-1]
        for row in rows[first-1:last]:
            for key in ("interval_us", "extra_interval_us"):
                if row[key]:
                    self.gaps.append(row[key])
            self.costs.append(row["work_us"] + row["present_us"] +
                              row["extra_work_us"] + row["extra_present_us"])
        for key in ("skips", "refills", "dropped"):
            self.counts[key] += end[key] - prev[key]
        start, stop = prev["unix_us"], end["unix_us"]
        energy = watt_seconds(run["power"], start, stop)
        self.complete &= energy is not None and stop > start
        self.seconds += (stop - start) / 1e6
        self.joules += energy or 0

    def summarize(self):
        gaps = sorted(self.gaps)
        costs = sorted(self.costs)
        if not gaps:
            raise ValueError("No presented frames")
        return dict(ticks=len(costs), intervals=len(gaps),
                    p95_ms=quantile(gaps, 95)/1000, p99_ms=quantile(gaps, 99)/1000,
                    max_ms=gaps[-1]/1000, work_p95_ms=quantile(costs, 95)/1000,
                    work_mean_ms=round(statistics.mean(costs)/1000, 4),
                    seconds=round(self.seconds, 4),
                    fps=round(len(gaps)/self.seconds, 3) if self.seconds else None,
                    work_p99_ms=quantile(costs, 99)/1000,
                    stalls=len(gaps) - bisect.bisect_right(gaps, 1.5 * STEP_US),
                    over_50ms=len(gaps) - bisect.bisect_right(gaps, 50_000),
                    watts=round(self.joules/self.seconds, 3) if self.complete else None,
                    joules=round(self.joules, 3) if self.complete else None,
                    **self.counts)


def compare(args):
    plan = read_json(args.plan)
    totals, pairs = collections.defaultdict(Stats), {}
    binaries = collections.defaultdict(set)
    paths_seen = set()
    expected = {(k, q) for k in plan["routes"] for q in ("native", "hd")}
    if not args.partial and plan.get("missing"):
        raise ValueError("Plan has missing scenes")
    cache = set()
    for label, paths in (("before", args.before), ("after", args.after)):
        grouped = collections.defaultdict(list)
        settings = {}
        for path in sorted(paths):
            if path.resolve() in paths_seen:
                raise ValueError(f"Duplicate run: {path}")
            paths_seen.add(path.resolve())
            identity, progress, run = load_run(path, plan)
            # Builds can have different caches and different defaults.
            # Repetitions of one build must use the same primer and mode.
            config = run["primer"], run["sampling"]
            if settings.setdefault(identity, config) != config:
                raise ValueError(f"{path} changed the cache primer or sampling between repeats")
            key, n, quality, *_ = identity
            game = plan["routes"][key]["game"]
            binaries[game, label].add(run["binary"])
            cache.add(identity[4])
            grouped[identity].append(progress)
            selected = Stats()
            samples = []
            seen = False
            for sample in plan["samples"]:
                if sample["key"] != key:
                    continue
                first, last = sample["first"], sample["last"]
                if n < last:
                    raise ValueError(f"{path} does not reach {last}")
                scene = sample["scene"]
                if any(r["scene"] != scene for r in run["rows"][first-1:last]):
                    raise ValueError(f"{path} left {scene} in {first}..{last}")
                for group in (scene, "selected"):
                    totals[game, quality, group, label].add(run, first, last)
                sample_stats = Stats()
                sample_stats.add(run, first, last)
                selected.add(run, first, last)
                samples.append(dict(first=first, last=last, target=sample["target"],
                                    scene=scene, stats=sample_stats.summarize()))
                seen = True
            if not seen:
                raise ValueError(f"No sample for {path}")
            totals[game, quality, "full", label].add(run, 2, n)
            full = Stats()
            full.add(run, 2, n)
            pairs.setdefault("runs", []).append(dict(side=label, run=run["path"],
                trial=run["trial"], binary=run["binary"], key=key, quality=quality,
                frames=n, samples=samples, full=full.summarize(), selected=selected.summarize(),
                decoded=run["decoded"], sampling=run["sampling"], primer_sha256=run["primer"]))
        pairs[label] = {k: sorted(v) for k, v in grouped.items()}
    if pairs["before"] != pairs["after"]:
        raise ValueError("The two sides have different settings, repetitions or progress")
    grouped = pairs["before"]
    captured = {(k[0], k[2]) for k in grouped}
    if not args.partial and captured != expected:
        raise ValueError(f"Missing runs: {sorted(expected - captured)}")
    if len(cache) != 1 or len(grouped) != len(captured):
        raise ValueError("Separate cache states, frame limits and settings")
    if any(len(set(progress)) != 1 for progress in grouped.values()):
        raise ValueError("A repetition changed guest execution or saved progress")
    if not args.partial and len({len(v) for v in grouped.values()}) > 1:
        raise ValueError("Use equal repetitions across scenes")
    if any(len(v) != 1 for v in binaries.values()):
        raise ValueError("Mixed executables for one game and side")
    for game, side in binaries:
        if binaries[game, "before"] == binaries[game, "after"]:
            raise ValueError(f"{game} used the same executable on both sides")
    return {"runs": pairs["runs"], "plan_sha256": fingerprint(plan),
            "cache": next(iter(cache)), "missing": sorted(expected - captured), "stats": {
        "/".join(key): value.summarize() for key, value in sorted(totals.items())
    }}


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def user_tree(path):
    return {str(p.relative_to(path)): digest(p) for p in path.rglob("*") if p.is_file()}


def profile(data, tape, user, seed, cache, *, discovery=False):
    with tape.open() as stream:
        if not re.fullmatch(r"clock [0-9]+", stream.readline().strip()):
            raise ValueError("A fixed recording clock is required")
    if user is not None:
        shutil.copytree(user, data/"user")
    if fingerprint(user_tree(data/"user")) != seed:
        raise ValueError("Starting files differ from the route")
    env = {k: v for k, v in os.environ.items() if not k.startswith((
        "RL_", "RECOMPLAUNCHER_", "DAGDA_", "MASAKADO_", "ZAKURO_", "MIDO_",
        "SteamAppId", "SteamGameId"))}
    if cache and discovery:
        cache.mkdir(parents=True, exist_ok=True)
        (data/"cache").symlink_to(cache.resolve(), target_is_directory=True)
    elif cache:
        # Driver and game caches can both change on exit. Mutating the
        # primer makes a second measured run warmer than the first one.
        if (data/"cache").resolve().is_relative_to(cache.resolve()):
            raise ValueError("Trial directory is inside the warm cache")
        shutil.copytree(cache, data/"cache")
    env.update(MIDO_METRICS="1", XDG_CACHE_HOME=str(data/"cache"),
               XDG_DATA_HOME=str(data/"local"), XDG_CONFIG_HOME=str(data/"config"))
    return env


def replay_command(args, data, tape, frames):
    return [args.binary.resolve(strict=True), "--game", args.rom.resolve(strict=True),
            "--data", data, "--raw-replay", tape, "--frames", str(frames),
            "--fullscreen", "--resolution", str(args.scale), "--aspect", "16:10"]


def survey(args):
    """Discover representative scenes outside the timed trials."""
    routes = read_json(args.routes)
    binary = digest(args.binary)
    args.directory.mkdir(parents=True, exist_ok=True)
    for key in args.keys or routes:
        route = routes[key]
        if route["game"] != args.game:
            if args.keys:
                raise ValueError(f"{key} belongs to a different game")
            continue
        if not re.fullmatch(r"[A-Za-z0-9_.-]+", key):
            raise ValueError(f"Invalid recording ID: {key}")
        tape = (args.routes.parent / route["tape"]).resolve(strict=True)
        user = args.routes.parent / route["user"] if route["user"] else None
        info = dict(tape=digest(tape), seed=fingerprint(route["save"]), frames=route["frames"],
                    goal=fingerprint(route["goal"]), binary=binary, scale=args.scale)
        if info["tape"] != route["sha"]:
            raise ValueError(f"{key}: recording changed")
        dest = args.directory / f"{key}.json"
        trace = args.directory / f"{key}.tsv"
        if dest.exists():
            saved = read_json(dest)
            if not trace.is_file() or any(saved.get(k) != v for k, v in info.items()):
                raise ValueError(f"{key}: use a new directory for this survey")
            continue
        with tempfile.TemporaryDirectory(dir=args.directory) as temp:
            data = Path(temp).resolve()
            env = profile(data, tape, user, info["seed"], args.directory/"cache", discovery=True)
            env.update(SDL_AUDIO_DRIVER="dummy", DAGDA_BENCHMARK="1", MASAKADO_UNPACED="1")
            cmd = replay_command(args, data, tape, route["frames"])
            log = args.directory / f"{key}.log"
            with log.open("wb") as out:
                subprocess.run(cmd, cwd=data, env=env, check=True, stdout=out, stderr=subprocess.STDOUT)
            text = log.read_text(errors="replace")
            reads = re.search(r"\bunmapped=(\d+)", text)
            if (not reads or f"completed={route['frames']} " not in text
                    or "presentation=shared-vulkan" not in text):
                raise ValueError(f"Incomplete desktop replay, see {log}")
            info.update(matches=user_tree(data/"user") == route["goal"], unmapped=int(reads[1]))
            (data/"mido.tsv").replace(trace)
            (data/"done").write_text(json.dumps(info) + "\n")
            (data/"done").replace(dest)
            print(key, "matches", info["matches"], "unmapped", info["unmapped"], flush=True)


def capture(args, data, log, command, env):
    """The optional hwmon sensor reports microwatts, e.g. AMD's APU slowPPT."""
    with log.open("wb") as out, ExitStack() as files:
        if args.power:
            power = files.enter_context((args.directory/"power.tsv").open("w"))
            print("unix_us", "apu_uW", file=power, sep="\t")

        def sample():
            if args.power:
                reading = int(args.power.read_text().strip())
                print(time.time_ns() // 1000, reading, file=power, sep="\t")

        sample()
        with subprocess.Popen(command, cwd=data, env=env, stdout=out, stderr=subprocess.STDOUT) as proc:
            try:
                while proc.poll() is None:
                    try:
                        proc.wait(timeout=.2)
                    except subprocess.TimeoutExpired:
                        sample()
                sample()
            finally:
                if proc.poll() is None:
                    proc.kill()
            if proc.returncode:
                raise RuntimeError(f"Exited {proc.returncode}, see {log}")


def record(args):
    plan = read_json(args.plan)
    route = plan["routes"][args.key]
    game = route["game"]
    frames = max(s["last"] for s in plan["samples"] if s["key"] == args.key)
    tape = (args.fixture / "inputs.txt").resolve(strict=True)
    user = args.fixture / "user"
    if digest(tape) != route["sha"]:
        raise ValueError("Recording differs from plan")
    if args.cache and (not args.cache.is_dir() or not any(args.cache.iterdir())):
        raise ValueError("Warm runs require a populated private cache")
    args.directory.mkdir(parents=True)
    log = args.directory/"log"
    with tempfile.TemporaryDirectory(dir=args.directory) as temp:
        data = Path(temp).resolve()
        env = profile(data, tape, user if user.exists() else None, route["seed"], args.cache)
        primer = fingerprint(user_tree(data/"cache")) if args.cache else None
        if args.sampling:
            env[("MASAKADO" if game == "iv" else "DAGDA") + "_SAMPLING"] = args.sampling
        command = replay_command(args, data, tape, frames)
        if game == "iv":
            command.append("--hd" if args.hd else "--no-hd")
        pack = "off"
        if args.hd:
            # Use a dedicated copy of an installed library. Only the library
            # index and its immutable generations are needed, never settings.
            pack = digest(args.hd / "library.json")
            (data/"texture-packs").symlink_to(args.hd.resolve(), target_is_directory=True)
        capture(args, data, log, command, env)
        text = log.read_text(errors="replace")
        fields = dict(re.findall(r"\b([a-zA-Z_]+)=([0-9.]+)", text))
        audio = re.search(r"^audio_driver=(\S+)", text, re.M)
        if "presentation=shared-vulkan" not in text or not audio or audio[1] in {"dummy", "disk"}:
            raise ValueError(f"Expected shared Vulkan and SDL audio, see {log}")
        if args.hd:
            if (int(fields.get("decoded", 0)) == 0 or
                    game == "iva" and "mounted=true" not in text):
                raise ValueError(f"No active HD pack, see {log}")
            if digest(args.hd / "library.json") != pack:
                raise ValueError("Texture index changed during the run")
        elif "texture_pack=" in text or "texture_keys=" in text:
            raise ValueError("Unexpected texture pack")
        if fingerprint(user_tree(user)) != route["seed"]:
            raise ValueError("Source save changed during the run")
        (data/"mido.tsv").replace(args.directory/"mido.tsv")
        report = dict(game=game, key=args.key, tape=route["sha"], seed=route["seed"],
                      trial=args.directory.name, frames=frames, values=fields,
                      cache="warm" if args.cache else "cold", pack=pack,
                      output=f"{args.display} 16:10 shared-vulkan {audio[1]}",
                      binary=digest(args.binary), scale=args.scale, mode="rt",
                      hd="hd" if args.hd else "native", save=user_tree(data/"user"),
                      power=args.power.name if args.power else None, sampling=args.sampling,
                      primer_sha256=primer)
        (args.directory/"result.json").write_text(json.dumps(report, indent=2) + "\n")
        load_run(args.directory, plan)
        if args.keep_cache:
            (data/"cache").replace(args.directory/"cache")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(required=True)
    pick = sub.add_parser("select", help="Freeze typical and demanding windows before optimization")
    pick.add_argument("routes", type=Path)
    pick.add_argument("survey", type=Path)
    pick.add_argument("output", type=Path)
    pick.add_argument("--skip", type=int, default=1500)
    pick.add_argument("--length", type=int, default=480)
    pick.add_argument("--targets", type=int, nargs="+", default=[50, 90])
    pick.add_argument("--partial", action="store_true", help="Report missing scenes while recording")
    pick.set_defaults(action=select)
    run = sub.add_parser("record", help="Record one plan entry on an isolated SDL display")
    run.add_argument("plan", type=Path)
    run.add_argument("key", help="Recording ID selected in the plan")
    run.add_argument("fixture", type=Path, help="Private inputs.txt and matching user/ directory")
    run.add_argument("directory", type=Path, help="New results directory for this trial")
    run.add_argument("--display", required=True, help="Label for the test display, e.g. 1280x800@60")
    run.add_argument("--sampling", choices=("phased", "ramp", "adaptive", "midpoint"))
    caches = run.add_mutually_exclusive_group()
    caches.add_argument("--cache", type=Path, help="Copy a warmed cache for this trial, otherwise start cold")
    caches.add_argument("--keep-cache", action="store_true", help="Keep the cold run's cache/ for warm repeats")
    run.add_argument("--hd", type=Path, help="Private texture-packs directory with library.json")
    run.add_argument("--power", type=Path, help="Optional APU power sensor in microwatts")
    run.set_defaults(action=record)
    scan = sub.add_parser("survey", help="Replay matching routes once to find sustained costs")
    scan.add_argument("routes", type=Path)
    scan.add_argument("directory", type=Path)
    scan.add_argument("--keys", nargs="+", help="Run a subset of the route map")
    scan.add_argument("--game", choices=("iv", "iva"), required=True)
    scan.set_defaults(action=survey)
    for command in (run, scan):
        command.add_argument("--binary", type=Path, required=True)
        command.add_argument("--rom", type=Path, required=True)
        command.add_argument("--scale", type=int, default=2)
    report = sub.add_parser("compare", help="Compare repeated paced before/after runs")
    report.add_argument("plan", type=Path)
    report.add_argument("output", type=Path)
    report.add_argument("--before", type=Path, nargs="+", required=True)
    report.add_argument("--after", type=Path, nargs="+", required=True)
    report.add_argument("--partial", action="store_true", help="Report a subset of the plan")
    report.set_defaults(action=compare)
    args = parser.parse_args()
    if args.action == select and (args.length < 60 or args.skip < 1 or
                                  any(not 0 < p <= 100 for p in args.targets)):
        parser.error("Require a positive lead-in, at least 60 ticks and percentiles from 1 to 100.")
    result = args.action(args)
    if result is None:
        return
    args.output.write_text(json.dumps(result, indent=2, sort_keys=True) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
