# Hingeless

**Two-screen 3DS games on one screen.** The game fills the display, and the parts of the bottom screen you need
right now are laid over it: stats when you point at a unit, the map when you don't, nothing during a conversation.
Made for Android handhelds such as the AYN Thor and Odin. It runs on Linux too.

**[Download Hingeless for Android](https://github.com/yurushia/Hingeless/releases/latest/download/Hingeless.apk)** · [all versions](https://github.com/yurushia/Hingeless/releases)

![A turn in Fire Emblem Awakening, with the bottom screen's stats, map and battle info over the full picture](docs/images/battle.gif)

| | |
|---|---|
| ![Fire Emblem Fates, with a unit's stats beside the menu](docs/images/fates-menu.jpg) Fire Emblem Fates | ![Fire Emblem Echoes, a fight with both sides' numbers](docs/images/echoes-fight.jpg) Fire Emblem Echoes |
| ![Fire Emblem Awakening, the forecast before an attack](docs/images/awakening-forecast.jpg) Fire Emblem Awakening | ![Shin Megami Tensei IV, the main menu with the party's health over the scene](docs/images/smt4-menu.jpg) Shin Megami Tensei IV |

![Shin Megami Tensei IV: the minimap, an ambush, healing an ally, an attack and the main menu, all on one screen](docs/images/smt4.gif)

Shin Megami Tensei IV goes further: Hingeless reads its menus from the game's memory and draws them into the scene.
[What is new](CHANGELOG.md) has the rest.

## Supported games

| Game | Region | Title ID | Product code | How |
|---|---|---|---|---|
| Fire Emblem Awakening | USA | `00040000000A0500` | CTR-P-AFEE | [kit](kits/fire-emblem-awakening.toml) |
| Fire Emblem Fates, Special Edition | USA | `0004000000179800` | CTR-P-BFZE | [kit](kits/fire-emblem-fates.toml) |
| Fire Emblem Echoes: Shadows of Valentia | USA | `00040000001B4000` | CTR-P-AJJE | [kit](kits/fire-emblem-echoes.toml) |
| Shin Megami Tensei IV | USA | `00040000000E5C00` | CTR-P-AMXE | [kit](kits/shin-megami-tensei-iv.toml), with menus of its own in `player/src/menu`, tested up to the first demons in Naraku. The right stick turns the camera all the way around, B brings it back |

The title ID decides, not the file's name. Other regions have other IDs and are not supported yet, and neither are
Fates' separate Birthright and Conquest cartridges. The app lists the rest of your files under Settings, Library,
Files found. You can [add a game](#add-a-game) yourself.

**You need your own decrypted copies of the games.** None are included, and none can be asked for here.
None of these has been played from start to finish yet, so expect a scene here and there without its panels.
The left trigger always brings up the whole bottom screen.

## Add a game

What goes where is in a **kit**: one text file for each game, with no programming.

- **With an AI assistant**: open this project in one that can run programs, such as Claude Code, and say
  *"Add my game to Hingeless. The file is at ... and a save is at ..."*. [AGENTS.md](AGENTS.md) tells it how to
  play the game, find what to show, write the kit and check it.
- **By hand**: [Making a kit](docs/making-a-kit.md) explains it from the start.

Then install the kit in the app, or [send it in](CONTRIBUTING.md) so that everyone gets it. The game has to
run in the engine, and games you play by touch all the time do not fit on one screen this way.

## Android

![Browsing the library, a game's page and the settings with a controller](docs/images/app.gif)

Choose the folder with your games, and play. Games can be `.3ds`, `.cci`, `.cxi` or `.cia`, or Azahar's compressed
`.zcci`, `.zcxi` and `.zcia`. It needs Android 11 and a 64-bit ARM processor.

- 16:9 picture, up to 60 frames a second in battles, higher resolutions
- Settings for all games, and for each one
- Custom GPU drivers, controller setup, performance overlay
- Mods and HD texture packs made for Luma3DS, Citra and Azahar
- Quick saves, save backups, import and export
- The library as a grid, a banner or a list, with each game's own logo or a box cover

Tap a game to play it. Hold it, or press X or Y, for its own page.

**Updates**: when there is a new version, the library shows a button for it. You can also look yourself under Settings, This app. The
app asks GitHub once a day, which you can turn off there. Saves and settings stay. Each update has to match the checksum GitHub
gives for it, and Android only installs it if it is signed with the same key.

To build the APK: `python3 android/build.py --new-key` the first time, and without `--new-key` after that. It makes `dist/Hingeless.apk`. It needs the Android SDK with build-tools 36.0.0 and
platform 36, NDK r27, JDK 21, and Rust with the `aarch64-linux-android` target.

## PC

    ./build.sh
    bin/hingeless GAME.cci

It needs Linux, Rust, a C compiler, a Vulkan driver, and the ALSA and udev headers.

| Console | Keyboard | Controller |
|---|---|---|
| A / B / X / Y | X / Z / S / A | right / bottom / top / left button |
| L / R | Q / W | shoulder buttons |
| Start / Select | Enter / Backspace | Start / Select |
| D-pad | Arrow keys | D-pad |
| Circle pad | | Left stick |
| Touch | Click a panel or the popup | |

| Key | Does |
|---|---|
| Tab, right stick click or left trigger | Pops up the whole bottom screen |
| F5 / F9 | Quick save / quick load, apart from the game's own saves |
| F10 | Prints what the game is drawing, for making a kit |
| F11 | Full screen |
| F12 | Screenshot, into the data folder |

The window's title shows the speed and the moment the app thinks the game is in. A kit given with `--kit` is read again each
time it is saved.

## How it is put together

- `engine/`: the 3DS side, from 3comp, Zakuro and Masakado (MIT). `engine/CHANGES.md` lists what is different.
- `player/`: runs the game, recognises the moment from what the game draws, and places the panels.
  It opens no window, so the Android app can use it as it is. `player/src/menu/` draws Shin Megami Tensei IV's menus.
- `desktop/`: the PC window, sound and controls.
- `android/`: the Android app, with parts of Masakado's launcher (MIT).
- `kits/`: one kit for each game. All of them are built in.
- `smt4/`: Masakado (MIT), which ran Shin Megami Tensei IV up to version 0.7.0. Nothing uses it now that the game has a kit.

The game's code is translated to native code each time it starts, which takes about a second. The rest of the console,
its graphics, sound and system software, is emulated.

`./build.sh` rebuilds the app, `cargo test -p player` checks the layouts, and
`cargo run --release -p player --example shots` plays a recording without a window and saves pictures.

## Credits

Hingeless stands on other people's work, all of it MIT unless it says otherwise:

- [Zakuro](https://github.com/fearkov/zakuro) by fearkov, the 3DS engine, in the version of [3comp](https://github.com/teton-dev/3comp),
  whose patches for 16:9 and frame rate the Fire Emblem kits use. Each patch names its author in `enhancements.txt`
- [Masakado](https://github.com/yurushia/Masakado-android) by K1ngst0m and its contributors: the code translator, much of the
  launcher, and Shin Megami Tensei IV's camera: where it is, and devberry-m's free camera for the right stick
- [3dsrecomp](https://github.com/teton-dev/3dsrecomp), the interface between the engine and translated code
- [libadrenotools](https://github.com/bylaws/libadrenotools) (BSD 2-Clause), for custom GPU drivers
- [libretro-thumbnails](https://github.com/libretro-thumbnails/Nintendo_-_Nintendo_3DS), where the app gets box covers when you ask for
  them. None are part of this project

[android/licenses](android/licenses/NOTICES.txt) has the full notices.

## Licence

[MIT](LICENSE). Parts from others keep their own licences, which are in their folders.

Hingeless is not affiliated with Nintendo, Intelligent Systems or Atlus. The games, their names and what the screenshots
show belong to their owners. Please do not ask for games or upload them here.
