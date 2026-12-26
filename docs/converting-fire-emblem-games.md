# Putting a Fire Emblem game on one screen

What we did for Awakening, Fates and Echoes, written down for the next game. Last updated 26 December 2026.

![Awakening's attack screen](images/awakening-fight.jpg)

## Where things stand

| Game | Title ID | Runs in the engine | 16:9 patch | One-screen layout |
|---|---|---|---|---|
| Awakening (USA) | `00040000000A0500` | Yes, on PC and Android | Yes | **Done** |
| Fates: Special Edition (USA) | `0004000000179800` | Yes, on PC and Android | Yes | First battle, second turn. Nothing after it has been seen |
| Echoes (USA) | `00040000001B4000` | Yes, on PC and Android | Yes | Prologue battle and Ram Village. World map and dungeons have not been seen |

None of the three has code modules (`.cro` files), so all of each game's code can be translated as it loads.
The player only supplies the game file.

## The idea

The game still draws both of its screens. Hingeless shows the top one, and lays live pieces of the bottom
one over it when they matter. To know when that is, it looks at what the game draws, not at its memory:

1. **Marker:** one thing the game draws, known by its texture's format and size and by where it lands.
   Example: a `D:32x32` texture anywhere on the top screen's map is the cursor.
2. **Moment:** a set of markers that are there together. Cursor and unit plate means "hovering a unit".
3. **Panel:** a rectangle of the bottom screen, and where it goes on the top one.

All of that is in one file for each game, such as `kits/fire-emblem-awakening.toml`. A new game should
need a new file and no new code. If it does need code, improve the format rather than adding a special case.

### What Awakening shows

| Moment | Over the top screen |
|---|---|
| Hovering or selecting a unit | Portrait, HP, weapons, weaknesses and skills |
| Empty tile | Minimap, victory goal, turn and unit counts |
| Action menu | The unit's panel, on the side the menu is not on |
| Forecast | The enemy's weapon, weaknesses and skills, along the top |
| Attack animation | Both HP banners in the corners; attack, hit and crit in the middle |
| World map | Place name and gold |
| Conversations, cutscenes, map menu | Nothing |

### What Echoes shows

| Moment | Over the top screen |
|---|---|
| Hovering or selecting a unit | Portrait, stats and weapon |
| Empty tile | Goal, turn and how strong both sides are |
| Fight | Both fighters' cards in the lower corners |
| Conversation | The portrait from the bottom screen: top right, or in the middle between two others |
| Tutorial | Its text |
| Village | The map with where to go, top right. Not while examining or moving |
| Order and inventory | The chosen unit's page, right of the list |
| Map menu, forecast | Nothing, as the top screen says it all |

Fates shows what Awakening does. Its markers and places are in `kits/fire-emblem-fates.toml`.

## The parts

| Folder | What it does |
|---|---|
| `engine/` | The 3DS: 3comp's version of Zakuro (MIT). Our changes are in `engine/CHANGES.md` |
| `player/` | Runs a game, recognises moments, places panels, installs mods. Shared by PC and Android |
| `desktop/` | The PC app |
| `android/` | The Android app: launcher in `java/`, engine side in `native/` |
| `kits/` | One kit for each game, see `making-a-kit.md` |

Only the game's **program code** becomes native code. `engine/zakuro-aot`, from Masakado, translates all of it
to ARM64 or x86-64 before the game starts: about half a second on the PC. It needs no compiler, stores no
converted file, and includes the changes mods make to the code. Graphics, sound and the system software are still
emulated. The few functions the 16:9 patch changes run in an interpreter.

Functions the translator missed run in the interpreter too, and are noted in `<data>/code/<title ID>.hints`. The
next start translates them.

## Converting the next game

### 1. Get saves

Ask for a save **in the middle of a battle** and one **just before a conversation**. 3comp's save ZIP works.
Never start a new game to get somewhere: character creation alone costs more time than asking.

### 2. Run it on the PC

    bin/hingeless "../games/GAME.cci" --data data-fates

Use a separate data folder for each test, and only copies of saves. `.zcci` files work as well.

Check the translation of a new game against the interpreter first. Put the game, or a link to it, alone in a folder:

    TEST_GAME_DIR=FOLDER cargo test --release -p zakuro-aot --test audit_x64 -- --ignored --nocapture full_rom

On 26 December 2026 Awakening and Echoes had 0 mismatches. Fates had 5, all where the test ran into data that
is not code. So the test ends in "failed" for Fates; read the MISMATCH lines.

### 3. Record a way into each moment

`shots` plays a list of button presses without a window and saves pictures. Everything else builds on it,
because the same recording always gives the same result.

    cargo run --release -p player --example shots -- GAME DATA_DIR INPUT.txt OUT_DIR FRAMES \
        --every 60 --save-state battle.state

`--both` puts the whole bottom screen under each picture, the quickest way to see what a moment leaves out.
`--resolution 1` is faster when only the layout matters. It prints each moment as it starts, and the frame time.

`INPUT.txt` starts with `clock 1766700000000`. Each line after it is a frame, the buttons in hexadecimal,
circle pad x and y, and touch x and y (`-1 -1` for none):

    200 8 0 0 -1 -1      press Start
    206 0 0 0 -1 -1      let go

Bits: A 1, B 2, Select 4, Start 8, Right 10, Left 20, Up 40, Down 80, R 100, L 200, X 400, Y 800.

Save a state at each moment (`--save-state`) and start from it later (`--state`), so that checks take seconds.

### 4. Find the markers

    cargo run --release -p player --example draws -- GAME DATA_DIR battle.state

It lists each small draw as a marker to paste into a kit: the screen, the texture, then left, top, width and
height as shares of the screen. F10 does the same in the PC app. List every moment and look for what is in one and
not in the others.

- Pick big, still pieces such as frames, bars and plates. Text and unit sprites change.
- Things slide in. Use a range, `[low, high]`, where something moves.
- A single number matches within 0.03.

### 5. Write the kit

Copy Awakening's, change `title_ids`, then replace the markers and moments. The comments in the file explain
the format. Start with "unit" and "empty tile", the two you see most. Every file in `kits/` is built in by
itself.

Edit it while the game runs. The PC app reloads it on each save:

    bin/hingeless "../games/GAME.cci" --data data-fates --kit kits/fire-emblem-fates.toml

Order matters, because the first moment that fits wins. Put the narrow ones first.

### 6. Switch the bottom screen's pages

Awakening's bottom screen shows either stats or the map, so Hingeless taps the game's own tab for the page it
wants (`[pages]`) and keeps the click unheard (`sounds`, the length of each sound in samples). To find the
lengths, tap the tab in a recording and run it with `RUST_LOG=zakuro_core::sounds=trace`. Check first
whether the next game has pages like this. If all it needs is always visible, leave `[pages]` out.

### 7. Check it

- Compare pictures of every moment with mockups at 1920x1080.
- Put the cursor in all four corners. Panels have to change sides, without flickering.
- Watch a whole fight, a level-up, a conversation, the preparations screen and a save menu.
- `cargo test -p player`

### 8. Make the APK

    . ../android-tools/env.sh
    python3 android/build.py --revision 2         # dist/Hingeless.apk; raise the number each time

Nothing in it is made from a game, so the same APK plays every supported one.

## What to expect

- **Fates** was the closest to Awakening: the same moments with new markers. My Castle, the preparations and
  the map menu are still to be looked at.
- **Echoes** differs more, and draws its maps 480 wide where the others use 240. The recogniser now takes both.
  Its dungeons and world map are still to be looked at.
- A screen no moment knows shows the top screen alone. The left trigger always shows the whole bottom one.
- The glow (bloom) these games lay over their 3D leaves ghosts around characters above 1x. All three
  have a "No glow" patch: list it in `enhancements` too. The Glow setting on the game's own page turns it back on (`Library.glows`). Fates'
  is ours, made from the one for Echoes by finding the same functions in Fates' code.
- All three have a 16:9 patch in the engine. Turn it on with `enhancements = ["16:9"]`, then check that panels
  still line up.

## Lessons from Awakening

- **A page can be out of date.** An empty tile keeps the last unit's page up, which
  is why that moment switches to the map.
- **Add a delay** (`after`) where a moment can flash by, such as the cursor passing over units.
- **A mod or texture pack does not break detection.** Textures are matched by the game's own format and
  size. We checked with a pack that recoloured everything, and the panels take on the pack's look too.
- **Measure speed on a quiet PC.** A build in the background took the emulator from 60 to 11 FPS.
- **A black screen for a few seconds before a fight is loading**, not a crash.
- **Presses need two frames.** Shorter ones were lost, so the Android app stretches them.
- **Ask for one file only.** The first APK needed a `.so` made on a PC as well, which was a step too many.
- **The translator and the interpreter have to agree.** Masakado's translator followed rounding rules that 3comp's
  interpreter did not have, so its `vfp.rs` came along. Take both when updating either.
- Eight `zakuro-gpu` tests fail on this PC, and they fail in the untouched 3comp code too.

## The Android app

![The library](images/home.png)

![A game's page](images/game-page.png)

The launcher comes from the Masakado fork. `Native.java` is the door between Java and Rust. Shin Megami Tensei IV
goes through `Smt4.java` to Masakado's own engine in `smt4/`, with SDL, a process and a data folder of its own. The game runs in its own process, because a GPU driver cannot be unloaded.

- **The library** is the main screen (`MainActivity.java`, `Library.java`). `Shelf.java` shows it as a grid, a banner or a list. A tap or A plays, holding a game or
  X/Y opens its page (`GamePage.java`). The grid has 4 columns.
- **A game's look** (`Cover.java`): its logo comes from the HOME Menu banner in its own file (`player/src/logo.rs`),
  so a new game needs no artwork. `BoxArt.java` finds box covers when the player asks, or they pick a picture.
- **Settings**: `settings.toml` is for all games. `settings-<title ID>.toml` holds only what one game has
  different. The GPU driver works the same way, in the app's preferences.
- **Folders**: the player names folders for games and for updates and DLC. `Library.scan` reads each file's
  header once (`identify` in `manage.rs`), adds the games with a kit, and lists the rest as not supported.
  Updates and DLC find their game by title ID. An update is left out when the layout's patches do not cover it
  (`player::goes_with_update`). An empty path in the preferences means the player said no to that file.
- **Frame rate**: `smooth` in a kit names the patch that runs battles at 60 FPS at their normal speed.
- **Kits**: `Library.kits()` lists them, installed ones first (`player/src/kit.rs`). They are in `kits/` of the game data.
- **Several games**: choosing one file also finds the other known games in its folder. Saves, quick saves, updates and the layout are kept per title ID. A quick
  save of one game must never load in another.
- **Extra save data** has its own ID, not the title ID: Fates `1794`, Echoes `1B40`. It is in the game's header.
- **Game data** (saves, mods, settings, backups) is in the app's storage, or in a folder the player chooses.
- **Mods** go into a library and are combined at each change. Luma3DS, Citra and Azahar layouts work.
- **Texture packs**: one at a time, in Citra's and Azahar's naming.
- **Signing**: `android/signing.keystore`. Keep a copy. Without it, an update cannot install over the app.

### Testing without a device

`android-tools/` has an emulator that runs the ARM64 app at 1920x1080. It shows whether things work. It does
not show how fast the Odin is or whether a custom GPU driver works.

## Before calling a game done

- [ ] Every moment looks right on the PC
- [ ] No panel covers the cursor, a menu or the unit in play
- [ ] Conversations and cutscenes are clean
- [ ] The kit is in `kits/`, `bin/hingeless --check` finds it sound, and there is a test like Awakening's
- [ ] The translation checked against the interpreter, and a new APK built
- [ ] Played through one whole chapter on the Odin
