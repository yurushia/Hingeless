# Changelog

What is new in each version. Changes to the 3DS engine itself are listed in [engine/CHANGES.md](engine/CHANGES.md).

## 0.7.1, 26 December 2026

### Shin Megami Tensei IV

![Shin Megami Tensei IV with its new menus](docs/images/smt4.gif)

- **New menus.** Hingeless reads what the bottom screen would show from the game's memory and draws it into the scene:
  the main menu and its pages, battle commands, targets, shops, saves and Burroughs. Before, they were cut from the bottom screen.
- **Lists go up and down.** That includes choosing an ally to heal in a battle.
- **Hits show on the party.** When an enemy strikes, the ally's card flashes and shows the damage.
- **A minimap** in dungeons, once you have the Mapper app.
- **The right stick turns the camera** all the way around, and tilts it. B brings it back.
- **The bottom screen is only drawn while it is on show**, which leaves more room for speed. The left trigger still brings it up.
- **It runs on the same engine as the other games**, in place of the separate one from Masakado. Saves from 0.7.0 are taken
  over the first time a game starts.
- **Gone with that engine:** smooth motion, the 16:10, 21:9 and 5:3 pictures, the other languages, and the choice of where a
  battle turn starts.

### All games

- Smoother motion: each new picture waits for its turn on the screen, so none get lost on the way.
- Exported saves go to Downloads, or to a folder you choose.
- The data folder is now called Hingeless. An old OneScreen folder is renamed, with everything in it.
- The settings list scrolls, so the last entry is no longer cut off, and the version shows its build number.
- Fixed: mods with long names, a damaged mod list, and copies left behind by an import that was stopped.

### Kits

- `hide` leaves out sheets and bands behind a piece, and `around` cuts a panel down to what a list holds.
- `[camera]` gives the right stick to the view, in games on Shin Megami Tensei IV's engine.

### Not done yet

- Fusion and the demon book in Shin Megami Tensei IV still show pieces of the bottom screen, and Tokyo's overworld has no minimap.
- The Fire Emblem games look as they did in 0.7.0.

## 0.7.0, 26 December 2026

The first public version.

- Fire Emblem Awakening, Fates (Special Edition), Echoes and Shin Megami Tensei IV on one screen, USA versions
- Updates from inside the app
- Kits, so that more games can be added
