# Making a kit

A kit puts one two-screen 3DS game on one screen. It is a single text file. It says how to recognise what the
game is showing, and which pieces of the bottom screen to lay over the top one at that moment. You need no
programming to make one, only the game and some patience.

A kit never has any part of a game in it: no pictures, no files, no save.

## What a kit can and cannot do

| It can | It cannot yet |
|---|---|
| Show pieces of the bottom screen when they matter, and hide them when they don't | Draw something new, such as a menu the game does not have |
| Move pieces away from the cursor | Turn a game around that you play by drawing or touching all the time |
| Turn the game's own tabs to the page it needs | Read the game's memory |
| Bring small code patches, such as 16:9 or 60 FPS | Change the game's files. Those are mods |

Games that keep a map, stats or a menu on the bottom screen suit this best.

## Try one

- **Android**: shared settings, Kits, Install a kit. The game shows up in the library after the next scan.
- **PC**: `bin/hingeless GAME.cci --kit my-game.toml`

A kit a player installs goes before the built-in one for the same game.

## Make one

An AI assistant can do most of this for you, if it can run programs: open the project in it and ask it to add your
game. [AGENTS.md](../AGENTS.md) is its guide. You still have to play the result, as you know the game.

You need Linux with Rust, your own decrypted copy of the game, and `./build.sh`. Save data from a point well
into the game saves hours.

### 1. See if the game runs

    bin/hingeless GAME.cci --data work

Without a kit it shows the top screen, and Tab pops up the bottom one. If the game does not run, a kit cannot
help. Use a data folder of its own, such as `work`, and only copies of your saves.

### 2. Start from the example

Copy [example-kit.toml](example-kit.toml). It explains every line. Put your game's title ID in it, 16 digits
that start with 00040000. If you get it wrong, Hingeless tells you the right one.

    bin/hingeless GAME.cci --data work --kit my-game.toml

Leave it running. Each time you save the file, the game follows at once. A mistake is printed in the terminal,
and the last good version stays. The window's title says which moment the kit thinks it is.

### 3. Find the markers

Go to a moment you want, press **F5** to save the spot, then **F10**. The terminal lists what the game is
drawing, ready to paste:

    { screen = "top", texture = "D:256x256", at = [0.640, 0.021, 0.360, 0.172] }

Do the same in another moment and look for what is in one list and not in the other. **F9** goes back to the spot.

- Pick big, still pieces: frames, bars, plates. Text and characters change all the time.
- Where something moves or slides in, use a range: `[0.0, 0.5]` in place of one number.
- One marker is often not enough. A moment can ask for several, and `unless` rules others out.

### 4. Write the moments

The first moment that fits wins, so put the narrow ones first. A moment without panels is useful too: it keeps a
later one from showing in a conversation, say. Start with what the player looks at most.

Panels are cut from the bottom screen's 320x240 pixels. F12 saves a picture to measure in.

To make a piece look like part of the scene, leave out what is behind it: name markers of the sheet, bands and empty
slots in `hide = ["sheet", "band"]` at the top of the kit. The game then never draws those, and panels show the rest
with its own soft edges. `around = ["row"]` in a panel cuts it down to the markers that are there, for lists of any
length. [The Shin Megami Tensei IV kit](../kits/shin-megami-tensei-iv.toml) uses both, and [AGENTS.md](../AGENTS.md)
has the full list of what a kit can say.

### 5. Patches, if you have them

The engine already brings some, listed in `engine/zakuro-core/src/enhancements.txt`. Name one in `enhancements`
to turn it on. Anything else goes under `[[patches]]`. Say who made it.

### 6. Check it

    bin/hingeless --check my-game.toml
    cargo test -p player

- Walk through every kind of scene, menus and saving too. Nothing important may stay hidden.
- Put the cursor in all four corners. Panels have to move aside without flickering.
- Try it on a small screen. Can you still read the numbers?

For checks that repeat exactly, `player/examples/shots.rs` plays recorded buttons without a window and saves
pictures. [converting-fire-emblem-games.md](converting-fire-emblem-games.md) shows a whole game done that way.

## Share it

Put the file into `kits/`, named after the game. That is all it takes to build it in: no list to add it to.
Then open a pull request with:

- the game's region and version, and whether you had an update installed
- a picture of each moment
- how far you played with it

One kit serves one game. Other regions can go into the same `title_ids` if you tried them and the screens are the
same. If their patches differ, make a kit for each. Raise `version` with each change.

Never add game files, saves, texture packs or keys to a pull request.

## When the format grows

`kit = 1` is the version of the format. A program refuses a kit with a higher number and asks for a newer
Hingeless. So whoever adds something older programs would trip over raises `FORMAT` in `player/src/kit.rs`.
