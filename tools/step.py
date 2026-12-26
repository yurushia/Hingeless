#!/usr/bin/env python3
"""Plays a game without a window, one short step at a time, and shows both of its screens.

    tools/step.py GAME WORK FROM TO FRAMES [options] [-- PRESS ...]

FROM and TO are names you choose. A step starts at FROM and keeps where it ended as TO, so later steps go on from there.
FROM is - for a fresh start. WORK is a folder for all of it. The game file is only read.

PRESS is FRAME:BUTTON, FRAME:BUTTON+BUTTON or FRAME:BUTTON:LENGTH, counted from the start of the step at 60 a second.
Buttons are A B X Y L R START SELECT UP DOWN LEFT RIGHT. T160,120 touches the bottom screen there, C1,0 pushes the
circle pad right and S1,0 the right stick. every:40:A:100:900 presses A each 40 frames, from frame 100 to 900.

  --save DIR    save data to begin with, for a fresh start. It is copied. DIR is an earlier data folder
  --kit FILE    play with this kit
  --every N     a picture each N frames. Without it there are six over the step
  --at F,F      pictures at these frames
  --draws       list what the game is drawing at the end, as markers for a kit, the largest first
  --not-in NAME with --draws, leave out what was drawn at the end of that step too. More than once is fine
  --frames DIR  also keep each picture of the one-screen game in 1920x1080 there

It writes WORK/TO.png: each picture has the one-screen game above and the whole bottom screen below. It prints the
moments the kit saw, with the frame each began at. Needs Pillow, and once:
cargo build --release -p player --example shots --example draws
"""
import argparse
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
BUILT = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")) / "release/examples"
CLOCK = 1766700000000
BUTTONS = dict(A=1, B=2, SELECT=4, START=8, RIGHT=0x10, LEFT=0x20, UP=0x40, DOWN=0x80, R=0x100, L=0x200, X=0x400, Y=0x800)
# A press of one frame gets lost in some games.
PRESS = 6
NOTHING = (0, (0, 0), (-1, -1), (0, 0))


def recording(presses):
    """The presses as the engine's recordings have them: a line at each change of what is held."""
    changes = {}

    def put(frame, what, length):
        buttons, pad, touch, stick = NOTHING
        if what[0] == "T" and "," in what:
            touch = tuple(map(int, what[1:].split(",")))
        elif what[0] == "C" and "," in what:
            pad = tuple(map(float, what[1:].split(",")))
        elif what[0] == "S" and "," in what:
            stick = tuple(map(float, what[1:].split(",")))
        else:
            for button in what.upper().split("+"):
                buttons |= BUTTONS[button]
        changes[frame] = (buttons, pad, touch, stick)
        changes.setdefault(frame + length, NOTHING)

    for press in presses:
        try:
            parts = press.split(":")
            if parts[0] == "every":
                for frame in range(int(parts[3]), int(parts[4]), int(parts[1])):
                    put(frame, parts[2], PRESS)
            else:
                put(int(parts[0]), parts[1], int(parts[2]) if len(parts) > 2 else PRESS)
        except (KeyError, ValueError, IndexError):
            sys.exit(f"{press} is not a press, such as 200:A or every:40:A:100:900")
    lines = [f"{frame} {b:x} {p[0]} {p[1]} {t[0]} {t[1]} 0 0 {s[0]} {s[1]}" for frame, (b, p, t, s) in sorted(changes.items())]
    return "\n".join([f"clock {CLOCK}", *lines]) + "\n"


def drawn(command):
    """The markers draws prints, each once, by their area."""
    found = {}
    for line in subprocess.run(command, capture_output=True, text=True, check=True).stdout.splitlines():
        head, _, at = line.partition("at = [")
        if at:
            found[(head, tuple(float(number) for number in at.rstrip("] }").split(",")))] = line
    return dict(sorted(found.items(), key=lambda item: -item[0][1][2] * item[0][1][3]))


def among(marker, others):
    """Whether a kit's marker made from this one would match any of the others."""
    return any(marker[0] == head and all(abs(a - b) <= 0.03 for a, b in zip(marker[1], at)) for head, at in others)


def sheet(pictures, to):
    """All pictures side by side, each with the bottom screen under it."""
    columns = min(3, len(pictures))
    lines = -(-len(pictures) // columns)
    page = Image.new("RGB", (columns * 484, lines * 518), (40, 40, 40))
    draw = ImageDraw.Draw(page)
    for i, picture in enumerate(pictures):
        x, y = i % columns * 484, i // columns * 518
        page.paste(Image.open(picture).convert("RGB").resize((480, 270)), (x, y))
        page.paste(Image.open(picture.with_name(picture.stem + "-bottom.png")).convert("RGB").resize((320, 240)), (x + 80, y + 272))
        draw.text((x + 4, y + 276), str(int(picture.stem)), fill=(255, 255, 0))
    page.save(to)


def main():
    parser = argparse.ArgumentParser(usage=__doc__)
    for name in ("game", "work", "start", "to"):
        parser.add_argument(name)
    parser.add_argument("length", type=int)
    parser.add_argument("--save")
    parser.add_argument("--kit")
    parser.add_argument("--every", type=int)
    parser.add_argument("--at")
    parser.add_argument("--draws", action="store_true")
    parser.add_argument("--not-in", action="append", default=[])
    parser.add_argument("--frames")
    arguments = sys.argv[1:]
    cut = arguments.index("--") if "--" in arguments else len(arguments)
    args, presses = parser.parse_args(arguments[:cut]), arguments[cut + 1:]
    if not (BUILT / "shots").exists():
        sys.exit("First run: cargo build --release -p player --example shots --example draws")

    work = Path(args.work)
    begin, end = work / args.start, work / args.to
    if args.start == args.to:
        sys.exit("TO has to be another name than FROM, so that FROM can be tried again")
    if args.start != "-" and not (begin / "state").exists():
        sys.exit(f"There is no step called {args.start} in {work}")
    held = recording(presses)
    pictures = Path(args.frames) if args.frames else end / "pictures"
    for name in args.not_in:
        if not (work / name / "state").exists():
            sys.exit(f"There is no step called {name} in {work}")
    if shutil.disk_usage(work if work.exists() else ROOT).free < 500 << 20:
        sys.exit(f"The disk with {work} is nearly full. Delete steps you no longer need")
    shutil.rmtree(end, ignore_errors=True)
    end.mkdir(parents=True)
    # Saves belong to a moment as much as its state does, so each step has its own copy.
    source = begin / "data" if args.start != "-" else args.save
    if source:
        shutil.copytree(source, end / "data")
    (end / "presses.txt").write_text(held)

    command = [BUILT / "shots", args.game, end / "data", end / "presses.txt", pictures, str(args.length), "--both", "--save-state", end / "state"]
    command += ["--size", "1920x1080"] if args.frames else ["--size", "960x540", "--resolution", "2"]
    command += ["--at", args.at] if args.at else ["--every", str(args.every or max(1, args.length // 6))]
    command += ["--kit", args.kit] if args.kit else []
    command += ["--state", begin / "state"] if args.start != "-" else []
    began = time.time() - 1
    ran = subprocess.run(list(map(str, command)), capture_output=True, text=True)
    print("\n".join(line for line in ran.stdout.splitlines() if line[:5].strip().isdigit()))
    if "RUST_LOG" in os.environ:
        print(ran.stderr)
    if ran.returncode:
        wrong = re.search(r'on an `Err` value: "(.*)"', ran.stderr)
        sys.exit(wrong[1] if wrong else f"The game stopped:\n{ran.stderr[-2000:]}")
    taken = sorted(picture for picture in pictures.glob("*.png") if picture.stem.isdigit() and picture.stat().st_mtime >= began)
    if taken:
        sheet(taken, work / f"{args.to}.png")
        print(f"Look at {work / args.to}.png")
    if args.draws:
        def at(step):
            return drawn([str(BUILT / "draws"), args.game, str(step / "data"), str(step / "state"), *([args.kit] if args.kit else [])])

        others = [marker for name in args.not_in for marker in at(work / name)]
        print("\n".join(line for marker, line in at(end).items() if not among(marker, others)))


if __name__ == "__main__":
    main()
