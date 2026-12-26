# Guide for AI assistants

Hingeless plays two-screen 3DS games on one screen. Someone has most likely asked you to **add a game**, which means
writing a kit: one text file in `kits/`. This page is the whole way there. For other work, see the end.

[docs/making-a-kit.md](docs/making-a-kit.md) is the same for people.

## What a kit does

The game keeps drawing both of its screens. A kit names **markers** (things the game draws, by which a scene can be
recognised), **moments** (what is happening, told by its markers) and **panels** (pieces of the bottom screen, laid
over the top one during a moment). It cannot draw anything new, and it needs no programming.

## Rules

- Use only the game file and saves the person gives you. Never look for games, keys or saves online.
- Never change or move their files. `tools/step.py` works on copies of saves.
- Never put anything from a game into the project: no files, saves, dumps or texture packs. Keep your work in `work/`,
  which git ignores. Show pictures to the person, and ask before one goes into a pull request.
- Adding a game changes one file, `kits/NAME.toml`. If you think you have to change the engine, stop and say why.
- Say what you saw and what you did not. A moment you never reached is not done.

## 1. Ask first

Ask for all of this in one message:

1. The path of their own decrypted game file (`.3ds`, `.cci`, `.cxi`, `.cia`, `.zcci`), and its region.
2. A save from well into the game, best of all in the middle of what they do most. It saves hours. You need a folder
   with `user/savedata/` in it. A save ZIP exported by Hingeless or 3comp has that inside. Saves from Citra or
   Azahar have to go through the Android app once: import them there, then export.
3. What they look at the bottom screen for while they play, and what never matters there.
4. How to get past the intro, and whether some scenes are long.

## 2. Set up

You need Linux, Rust, a C compiler, the ALSA and udev headers, a Vulkan driver, and Python with Pillow.

    cargo build --release -p player --example shots --example draws
    ./build.sh          # bin/hingeless, to check kits and for the person to play

The build takes some minutes the first time.

## 3. Play without a window

`tools/step.py` is your hands and eyes. It plays a short step, keeps where it ended, and writes one picture with the
one-screen game on top and the bottom screen below. **Open that picture after every step.**

    tools/step.py GAME work - title 600 --save THEIR_SAVE -- 200:START 320:START
    tools/step.py GAME work title loaded 600 -- 20:A 140:A
    tools/step.py GAME work loaded map 900 -- every:40:A:20:800

Each step starts from one you name (`-` is a fresh start) and gets a new name. If one goes wrong, repeat it from the
same start with other presses. `tools/step.py --help` has the rest.

- 60 frames are a second. Start with steps of 300 to 900.
- Look first, then press. Blind presses through menus can start a new game or save over something.
- Cutscenes often skip with START, while conversations may only go on with A. Try both by turns:
  `every:100:A:20:900 every:100:START:70:900`. A tutorial can swallow presses until it is closed.
- `130:DOWN:130` holds DOWN from frame 130 for 130 frames.
- With a kit, the printed moments show the frame at which you can act again.
- A step takes about 30 MB. Delete the ones you no longer need, with their picture.
- A black screen for a few seconds is mostly loading. Go on for 300 more frames before you worry.
- Never compare steps by their numbers, only by what the pictures show.

If the game stops or stays black for more than a minute, a kit cannot help. Tell the person what you saw and stop.

## 4. Collect the moments

Keep a step at each of these, as far as the game has them, under a clear name:

- moving about, and standing still
- each kind of menu, and each kind of target or selection
- a fight from start to end, and what comes after it
- a conversation, a cutscene, a loading screen, a save menu, a world map

For each, note what the bottom screen shows and **whether the player needs it then**. Most moments need nothing.
Show the person this list with pictures before you go on. They know the game.

## 5. Find markers

    tools/step.py GAME work menu menu-list 10 --draws --not-in map --not-in talk

It prints what is drawn at the end of the step, largest first and ready to paste. `--not-in` leaves out what is also drawn in
other steps, so what is left are the candidates:

    { screen = "top", texture = "D:256x256", at = [0.640, 0.021, 0.360, 0.172] }

`at` is left, top, width and height, as shares of that screen. Then:

- Choose large, still pieces: frames, bars, plates. Never text, characters or effects.
- A number matches within 0.03. Write `[low, high]` where something moves or slides in, and keep it narrow.
- The same texture size turns up in many places, so the position has to tell them apart. Test each marker against
  **every** moment you kept, not just its own.
- Prefer the top screen. The bottom one may still show an earlier page.
- Menus change in width and height with their entries, and the highlighted entry can be a piece of its own. List a menu
  with one entry and one with many, and make the ranges fit both.
- A cursor is often still drawn in conversations and previews. Ask for a second thing that goes away there, such as
  the plate that names the terrain.

## 6. Write the kit

Begin with this and play one step with `--kit`. It tells you the right title ID, as this one is wrong.

```toml
kit = 1
name = "Game Name"
author = "the person's name for this, ask"
version = 1
title_ids = ["0004000000000000"]
moments = []

[markers]
```

Then replace `moments = []` with `[[moments]]` entries. [docs/example-kit.toml](docs/example-kit.toml) explains the common
parts, and `kits/fire-emblem-awakening.toml` is a finished one. Everything a kit can say:

| In `[[moments]]` | |
|---|---|
| `name` | what the program prints when it sees it |
| `when = []` | markers that all have to be there |
| `any = []` | and at least one of these |
| `unless = []` | and none of these |
| `after` | frames it has to last first, for moments that flash by. 60 are a second |
| `page` | the page the bottom screen has to show, from `[pages]` |
| `avoid = []` | markers on the top screen. When a panel covers any piece that matches, all go to the other side after 20 frames, if that side is free. They come back once their own side has been free for 45 frames |
| `panels = []` | none means the top screen alone |

| In a panel | |
|---|---|
| `from` | x, y, width, height on the bottom screen, which is 320 by 240 |
| `to` | `top`, `bottom`, `top-left`, `top-right`, `bottom-left` or `bottom-right` |
| `shift` | how far in from there. The top screen is 240 high, and 400 wide (427 in 16:9) |
| `size` | 1 is as large as on the bottom screen. 0.5 to 0.7 is usual. Default 1 |
| `round`, `shadow` | corner radius (default 5) and shadow (default true) |
| `when` | a marker this one panel needs |
| `around = []`, `pad = [x, y]` | cut the panel down to the box around these markers inside `from`, with this much room about them, and leave it out when none are there. For lists of any length. Not together with `follow` |
| `follow = { marker, rest = [x, y] }` | the piece slides about with this marker, which is at x, y when it rests |

| Elsewhere | |
|---|---|
| `[pages]` `NAME = { marker, tap = [x, y], sounds = [] }` | a page of the bottom screen, how to tell it is up, and the tab that brings it up. Only if there are tabs. `sounds` mutes the click: the lengths in samples of the sounds that tap makes. To find them, run a step that touches the tab with `RUST_LOG=zakuro_core::sounds=trace` before it. Leave it out at first |
| `[latches]` `NAME = { button, on, while, until }` | something to remember after its marker is gone: with a `button` (A, B, X or Y), it begins when that is pressed while `on` shows, and `on` goes within 24 frames. Without one, it begins as `on` shows. `while` has to show at that moment. It ends when `until` shows, and **only without an `until`** when `while` goes, so a long `until` can outlast menus and fights. Use its name like a marker's |
| `hide = []` | markers of bottom-screen draws that are never drawn: sheets, bands, empty slots. With any, the bottom screen is drawn on transparency, and panels show only what is left, set into the scene. Goes at the top, before `[markers]` |
| `[camera]` | lets the right stick turn and tilt the view. Only for games on the engine of Shin Megami Tensei IV, whose kit shows it. Takes addresses in the game's code, and a restart after a change |
| `enhancements`, `smooth` | names of patches to turn on, from the engine's `enhancements.txt` or `[[patches]]` |
| `[[patches]]` | changes to the game's code. Only take ones the person has, with their author. Do not make them up |

How moments are chosen:

- **The first that fits wins.** Put narrow ones first, and general ones last.
- A moment without panels is how you keep a later one away, such as from a conversation.
- When none fits, the player sees the top screen alone. That is a good result, not a gap to fill.

**Make it look like part of the game.** A piece with its grey or black sheet looks stuck on. Name the sheet under
`hide`, give the pieces `round = 0` and `shadow = false`, and put each where a one-screen game would have it: the
party in one corner, commands in another, lists above them. `kits/shin-megami-tensei-iv.toml` is built this way.
Things that slide or open over others need a look of their own: try it with each member's turn, and short and long lists.

Cut panels close around what the player needs, and leave out what the top screen already shows. Measure in the
320x240 `-bottom.png` files in `work/STEP/pictures/`.

## 7. Check it

    bin/hingeless --check kits/NAME.toml
    tools/step.py GAME work map try 300 --kit kits/NAME.toml -- 60:RIGHT 120:RIGHT

The step prints each moment and the frame it began at. Do this from **every** moment you kept and compare what it
prints with what the picture shows. Then try to break it:

- Put the cursor into all four corners of the map. Panels go to the other side and do not flicker.
- A step forgets latches. To test one, start before the press that begins it.
- Start a conversation and a fight while something is picked. No panel may stay over them.
- Step into and out of each menu, and cancel. Nothing stays behind.
- Watch a whole fight at `--every 20`.
- Take a 1920x1080 picture with `--frames work/large`. The numbers have to be readable on a small screen.

Fix the marker rather than adding a new moment around a wrong one. Then have the person play for a while:

    bin/hingeless GAME --data work/play --kit kits/NAME.toml

The window follows each time the file is saved, so you can change it while they play.

## 8. Hand it over

Tell the person, in this order: which moments work, which you never reached, and what still looks wrong. To play on Android, they
copy the file over and use Settings, Library, Kits. It goes to everyone with a pull request, and what to send along is under
"Share it" in [docs/making-a-kit.md](docs/making-a-kit.md). Do not open one unless they ask.

## Other work on this project

- `README.md` says what each folder is. `docs/converting-fire-emblem-games.md` has what earlier games taught.
- `cargo test -p player` checks the kits and layouts. Eight tests of `zakuro-gpu` failed before our changes too.
- `python3 android/build.py` makes the APK and runs the Java tests.
- Changes in `engine/` go into `engine/CHANGES.md`. Do not raise the engine's version: quick saves check it.
- `smt4/` is the engine Shin Megami Tensei IV had before its kit. Nothing uses it, so do not change it.
- The Android id stays `app.onescreen`, the app's first name. With another, players would lose their saves.
