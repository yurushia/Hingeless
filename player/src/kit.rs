//! A kit: how one game's two screens become one, read from a text file. The ones in kits/ are built into
//! the program, and a player can install more. docs/making-a-kit.md explains the format.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer};
use zakuro_core::cheats::{is_code, Cheat};
use zakuro_core::enhancements::{self, Enhancement};
use zakuro_core::orbit::Camera;
use zakuro_gpu::{Hidden, Sprite, SpriteTexture, NO_TEXTURE};

/// the version of the format this program reads. raise it when kits need something older programs lack.
const FORMAT: u32 = 1;
/// far above any kit, and far below what a wrong file could be.
const BIGGEST: u64 = 1 << 20;
/// the bottom screen, in pixels.
const BOTTOM: [f32; 2] = [320.0, 240.0];

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Kit {
    /// the version of the format, see FORMAT.
    pub kit: u32,
    /// the game's name, for the library.
    pub name: String,
    pub author: String,
    /// raised with each change.
    pub version: u32,
    pub title_ids: Vec<String>,
    #[serde(default)]
    pub enhancements: Vec<String>,
    /// the enhancement that draws at 60 what the game draws at 30, at its own speed.
    pub smooth: Option<String>,
    /// enhancements the engine does not come with.
    #[serde(default)]
    pub patches: Vec<Patch>,
    /// where the game's code turns the camera, for the right stick to turn it all the way around. only games on
    /// the engine of Shin Megami Tensei IV have it.
    pub camera: Option<Camera>,
    pub markers: BTreeMap<String, Marker>,
    /// markers of what the game draws and the player is not to see, such as the sheet behind a menu. with any, the
    /// bottom screen is drawn on transparency, and panels show what is left.
    #[serde(default)]
    pub hide: Vec<String>,
    #[serde(default)]
    pub pages: BTreeMap<String, Page>,
    #[serde(default)]
    pub latches: BTreeMap<String, Latch>,
    pub moments: Vec<Moment>,
}

/// changes to the game's code or data while it runs, written as cheat codes. they reach nothing but the game's own memory.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Patch {
    pub name: String,
    /// "rev0" for a cartridge as it came, "update 1" for that update, or "any".
    pub build: String,
    pub author: String,
    #[serde(default)]
    pub note: String,
    pub code: String,
}

impl Patch {
    fn lines(&self) -> Vec<String> {
        self.code.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#')).map(str::to_owned).collect()
    }

    fn check(&self) -> Result<(), String> {
        let lines = self.lines();
        if let Some(line) = lines.iter().find(|line| !is_code(line)) {
            return Err(format!("'{line}' in the patch '{}' is not a code, such as 0012F0A4 E3A00001", self.name));
        }
        match Cheat::new(&self.name, lines, Vec::new()).unsupported {
            Some(why) => Err(format!("the patch '{}' cannot run: {why}", self.name)),
            None => Ok(()),
        }
    }
}

/// something the game draws, by its texture and where it lands.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Marker {
    pub screen: Screen,
    #[serde(deserialize_with = "texture")]
    pub texture: SpriteTexture,
    pub at: [Range; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Screen {
    Top,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Range {
    Near(f32),
    Between([f32; 2]),
}

impl Range {
    fn bounds(self) -> [f32; 2] {
        match self {
            Range::Near(at) => [at - 0.03, at + 0.03],
            Range::Between(bounds) => bounds,
        }
    }

    fn holds(self, value: f32) -> bool {
        let [low, high] = self.bounds();
        (low..=high).contains(&value)
    }
}

impl Marker {
    pub fn matches(&self, sprite: &Sprite) -> bool {
        let [left, top, right, bottom] = sprite.span;
        sprite.bottom == (self.screen == Screen::Bottom)
            && sprite.texture == self.texture
            && self.at.iter().zip([left, top, right - left, bottom - top]).all(|(range, value)| range.holds(value))
    }
}

/// one of the pages the bottom screen switches between, and the tab that brings it up.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub marker: String,
    pub tap: (u16, u16),
    /// the sounds the tab makes, by their length in samples. they go unheard when the app taps it.
    #[serde(default)]
    pub sounds: Vec<u32>,
}

/// something that stays true after its marker is gone. with a button, it is set when pressing it
/// makes `on` go away while `while` stays, without one as soon as `on` shows. it lasts until `until`
/// shows, or until `while` goes when there is none.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Latch {
    pub button: Option<Button>,
    pub on: String,
    #[serde(rename = "while")]
    pub during: String,
    pub until: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub enum Button {
    A,
    B,
    X,
    Y,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Moment {
    pub name: String,
    /// markers or latches that all have to be there.
    #[serde(default)]
    pub when: Vec<String>,
    /// and at least one of these, when there are any.
    #[serde(default)]
    pub any: Vec<String>,
    #[serde(default)]
    pub unless: Vec<String>,
    /// the page its panels are cut from.
    pub page: Option<String>,
    /// frames it has to last before it counts.
    #[serde(default)]
    pub after: u32,
    /// markers on the top screen its panels move to the other side for.
    #[serde(default)]
    pub avoid: Vec<String>,
    #[serde(default)]
    pub panels: Vec<PanelSpec>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PanelSpec {
    pub from: [f32; 4],
    pub to: Anchor,
    #[serde(default)]
    pub shift: [f32; 2],
    #[serde(default = "one")]
    pub size: f32,
    #[serde(default = "five")]
    pub round: f32,
    #[serde(default = "yes")]
    pub shadow: bool,
    /// a marker it needs.
    pub when: Option<String>,
    pub follow: Option<Follow>,
    /// cut the panel down to the box around these markers inside `from`, and leave it out when there are none.
    #[serde(default)]
    pub around: Vec<String>,
    /// how much more than that box, sideways and up and down.
    #[serde(default)]
    pub pad: [f32; 2],
}

/// the piece moves on the bottom screen with a marker, whose left top corner rests here.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Follow {
    pub marker: String,
    pub rest: [f32; 2],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Anchor {
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

fn one() -> f32 {
    1.0
}

fn five() -> f32 {
    5.0
}

fn yes() -> bool {
    true
}

/// "D:256x512", or "none" for a draw with no texture.
fn texture<'de, D: Deserializer<'de>>(from: D) -> Result<SpriteTexture, D::Error> {
    let text = String::deserialize(from)?;
    let parse = || {
        let (format, size) = text.split_once(':')?;
        let (width, height) = size.split_once('x')?;
        Some((u32::from_str_radix(format, 16).ok()?, width.parse().ok()?, height.parse().ok()?))
    };
    if text == "none" {
        return Ok(NO_TEXTURE);
    }
    parse().ok_or_else(|| serde::de::Error::custom(format!("'{text}' is not a texture, such as D:256x512")))
}

/// the kits built into the program, by their file's name. build.rs lists them.
const BUILT_IN: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/kits.rs"));

/// a kit the program knows of, or why its file cannot be used.
pub struct Known {
    /// the file a player installed, or none for one that is built in.
    pub file: Option<PathBuf>,
    pub kit: Result<Kit, String>,
}

fn folder(data: &Path) -> PathBuf {
    data.join("kits")
}

/// the kits a player installed, the newest first.
fn installed(data: &Path) -> Vec<Known> {
    let files = std::fs::read_dir(folder(data)).into_iter().flatten().flatten().map(|entry| entry.path());
    let mut files: Vec<_> = files.filter(|path| path.extension().is_some_and(|extension| extension == "toml")).collect();
    files.sort_by_key(|path| std::cmp::Reverse(std::fs::metadata(path).and_then(|file| file.modified()).ok()));
    files.into_iter().map(|file| Known { kit: Kit::read(&file), file: Some(file) }).collect()
}

/// every kit there is, installed ones first. the first for a game is the one it uses.
pub fn known(data: &Path) -> Vec<Known> {
    let built_in = BUILT_IN.iter().map(|(_, text)| Known { file: None, kit: Kit::parse(text) });
    installed(data).into_iter().chain(built_in).collect()
}

/// checks a kit's file and keeps a copy of it. returns the kit.
pub fn install(data: &Path, file: &Path) -> Result<Kit, String> {
    let kit = Kit::read(file)?;
    let folder = folder(data);
    let place = folder.join(format!("{}.toml", kit.title_ids[0].to_uppercase()));
    std::fs::create_dir_all(&folder)
        .and_then(|()| std::fs::read(file))
        .and_then(|text| crate::replace(&place, &text))
        .map_err(|error| format!("the kit could not be kept, {error}"))?;
    Ok(kit)
}

/// removes an installed kit, by its file's name.
pub fn remove(data: &Path, name: &str) -> Result<(), String> {
    let file = installed(data).into_iter().filter_map(|known| known.file).find(|file| file.file_name().is_some_and(|known| known == name));
    std::fs::remove_file(file.ok_or("this kit is not installed")?).map_err(|error| error.to_string())
}

impl Kit {
    pub fn parse(text: &str) -> Result<Kit, String> {
        #[derive(Deserialize)]
        struct Format {
            kit: Option<u32>,
        }
        let format: Format = toml::from_str(text).map_err(|error| error.to_string())?;
        match format.kit {
            None => return Err("this is not a kit. A kit starts with kit = 1".into()),
            Some(format) if format > FORMAT => return Err("this kit needs a newer version of Hingeless".into()),
            Some(_) => {}
        }
        let kit: Kit = toml::from_str(text).map_err(|error| error.to_string())?;
        kit.check()?;
        Ok(kit)
    }

    pub fn read(file: &Path) -> Result<Kit, String> {
        let size = std::fs::metadata(file).map_err(|error| error.to_string())?.len();
        if size > BIGGEST {
            return Err("this is not a kit, it is too big".into());
        }
        Kit::parse(&std::fs::read_to_string(file).map_err(|error| error.to_string())?)
    }

    /// the kit for a game: the player's own, else the built-in one, else none.
    pub fn find(data: &Path, program_id: u64) -> Option<Kit> {
        known(data).into_iter().filter_map(|known| known.kit.ok()).find(|kit| kit.is_for(program_id))
    }

    #[cfg(test)]
    pub fn built_in(program_id: u64) -> Option<Kit> {
        BUILT_IN.iter().map(|(_, text)| Kit::parse(text).unwrap()).find(|kit| kit.is_for(program_id))
    }

    pub fn is_for(&self, program_id: u64) -> bool {
        self.title_ids.iter().any(|id| u64::from_str_radix(id, 16) == Ok(program_id))
    }

    /// whether it has a switch for this in its game's settings.
    pub fn offers(&self, enhancement: &str) -> bool {
        self.enhancements.iter().any(|name| name == enhancement)
    }

    /// its own patches, for the engine.
    pub fn patches(&self) -> Vec<enhancements::Patch> {
        self.patches
            .iter()
            .map(|patch| enhancements::Patch {
                build: patch.build.clone(),
                enhancement: Enhancement { name: patch.name.clone(), author: patch.author.clone(), note: patch.note.clone(), lines: patch.lines() },
            })
            .collect()
    }

    /// whether what it always turns on exists for this build of the game.
    pub fn goes_with(&self, program_id: u64, build: &str) -> bool {
        let engine = enhancements::for_title(program_id, build);
        self.enhancements.iter().all(|name| {
            engine.iter().any(|patch| patch.name == *name) || self.patches.iter().any(|patch| patch.name == *name && (patch.build == "any" || patch.build == build))
        })
    }

    /// what to leave out, for the engine.
    pub fn hidden(&self) -> Vec<Hidden> {
        let hidden = |marker: &Marker| Hidden { bottom: marker.screen == Screen::Bottom, texture: marker.texture, at: marker.at.map(Range::bounds) };
        self.hide.iter().map(|name| hidden(&self.markers[name])).collect()
    }

    pub fn textures(&self) -> Vec<SpriteTexture> {
        let mut textures: Vec<_> = self.markers.values().map(|marker| marker.texture).collect();
        textures.sort();
        textures.dedup();
        textures
    }

    /// every name used is one there is, and every place is on its screen.
    fn check(&self) -> Result<(), String> {
        if self.name.trim().is_empty() || self.author.trim().is_empty() {
            return Err("it needs a name and an author".into());
        }
        if self.title_ids.is_empty() {
            return Err("it needs a title ID in title_ids".into());
        }
        if let Some(id) = self.title_ids.iter().find(|id| id.len() != 16 || !id.to_uppercase().starts_with("00040000") || u64::from_str_radix(id, 16).is_err()) {
            return Err(format!("'{id}' is not a game's title ID, such as 00040000000A0500"));
        }
        self.patches.iter().try_for_each(Patch::check)?;
        let ids = || self.title_ids.iter().filter_map(|id| u64::from_str_radix(id, 16).ok());
        for name in self.enhancements.iter().chain(&self.smooth) {
            if !self.patches.iter().any(|patch| patch.name == *name) && !ids().any(|id| enhancements::known(id, name)) {
                return Err(format!("there is no enhancement '{name}' for this game. The kit can bring it, under [[patches]]"));
            }
        }
        let marker = |name: &String| self.markers.contains_key(name).then_some(()).ok_or_else(|| format!("there is no marker '{name}'"));
        if let Some(camera) = &self.camera {
            let at = camera.at;
            if [at.control, at.walk, at.place].iter().any(|at| at % 4 != 0 || !(0x100000..0x4000000).contains(at)) {
                return Err("control, walk and place of the camera have to be where functions of the game begin".into());
            }
        }
        self.hide.iter().try_for_each(marker)?;
        for (name, page) in &self.pages {
            marker(&page.marker)?;
            if f32::from(page.tap.0) >= BOTTOM[0] || f32::from(page.tap.1) >= BOTTOM[1] {
                return Err(format!("the tap of the page '{name}' is outside the bottom screen, which is 320 by 240"));
            }
        }
        for latch in self.latches.values() {
            [&latch.on, &latch.during].into_iter().chain(&latch.until).try_for_each(marker)?;
        }
        for moment in &self.moments {
            for name in moment.when.iter().chain(&moment.any).chain(&moment.unless) {
                if !self.latches.contains_key(name) {
                    marker(name)?;
                }
            }
            moment.avoid.iter().chain(moment.panels.iter().filter_map(|panel| panel.when.as_ref())).try_for_each(marker)?;
            moment.panels.iter().filter_map(|panel| panel.follow.as_ref()).try_for_each(|follow| marker(&follow.marker))?;
            moment.panels.iter().flat_map(|panel| &panel.around).try_for_each(marker)?;
            if let Some(page) = moment.page.as_ref().filter(|page| !self.pages.contains_key(*page)) {
                return Err(format!("there is no page '{page}'"));
            }
            for panel in &moment.panels {
                let [x, y, w, h] = panel.from;
                // written so that nan fails too
                if !(x >= 0.0 && y >= 0.0 && w > 0.0 && h > 0.0 && x + w <= BOTTOM[0] && y + h <= BOTTOM[1]) {
                    return Err(format!("a panel of '{}' is cut from outside the bottom screen, which is 320 by 240: {:?}", moment.name, panel.from));
                }
                if panel.follow.is_some() && !panel.around.is_empty() {
                    return Err(format!("a panel of '{}' has both follow and around, and can only have one", moment.name));
                }
                if !(0.1..=4.0).contains(&panel.size) || !panel.pad.iter().all(|by| (0.0..=320.0).contains(by)) || !(0.0..=120.0).contains(&panel.round) || !panel.shift.iter().all(|by| (-400.0..=400.0).contains(by)) {
                    return Err(format!("a panel of '{}' has a size, round, pad or shift that makes no sense", moment.name));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = include_str!("../../docs/example-kit.toml");

    fn error(from: &str, to: &str) -> String {
        assert!(EXAMPLE.contains(from), "{from}");
        Kit::parse(&EXAMPLE.replacen(from, to, 1)).expect_err(to)
    }

    #[test]
    fn every_kit_in_the_folder_is_sound() {
        let mut games = BTreeMap::new();
        for (file, text) in BUILT_IN {
            let kit = Kit::parse(text).unwrap_or_else(|error| panic!("kits/{file}: {error}"));
            for id in kit.title_ids {
                if let Some(other) = games.insert(id.to_uppercase(), file) {
                    panic!("kits/{file} and kits/{other} are for the same game, {id}");
                }
            }
        }
        assert!(games.len() >= 3);
    }

    #[test]
    fn mistakes_are_named() {
        Kit::parse(EXAMPLE).unwrap();
        for (from, to, says) in [
            ("kit = 1", "", "not a kit"),
            ("kit = 1", "kit = 99", "newer version"),
            ("00040000", "00050000", "title ID"),
            ("from = [0, 0,", "from = [10, 0,", "outside the bottom screen"),
            ("from = [0, 0,", "from = [nan, 0,", "outside the bottom screen"),
            ("when = [\"", "when = [\"no-such-", "no marker"),
            ("tap = [", "tap = [9", "outside the bottom screen"),
            ("author", "auther", "auther"),
            ("0012F0A4 E3A00001", "0012F0A4 hello", "not a code"),
            ("enhancements = [\"16:9\"", "enhancements = [\"Magic\"", "no enhancement 'Magic'"),
        ] {
            let error = error(from, to);
            assert!(error.contains(says), "{to}: {error}");
        }
    }

    #[test]
    fn an_installed_kit_goes_before_the_built_in_one() {
        let data = std::env::temp_dir().join(format!("hingeless-kits-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(&data).unwrap();
        let awakening = 0x0004_0000_000A_0500;
        let name = |data: &Path| Kit::find(data, awakening).map(|kit| kit.name);
        assert_eq!(name(&data).as_deref(), Some("Fire Emblem Awakening"));

        let file = data.join("mine.toml");
        let own = BUILT_IN.iter().find(|(file, _)| file.contains("awakening")).unwrap().1.replacen("name = \"Fire Emblem Awakening\"", "name = \"Mine\"", 1);
        std::fs::write(&file, own).unwrap();
        assert_eq!(install(&data, &file).unwrap().name, "Mine");
        assert_eq!(name(&data).as_deref(), Some("Mine"));

        // a broken file is listed with its error, and the game goes back to the built-in one
        let kept = data.join("kits/00040000000A0500.toml");
        std::fs::write(&kept, "kit = 1").unwrap();
        assert_eq!(name(&data).as_deref(), Some("Fire Emblem Awakening"));
        assert!(known(&data)[0].kit.is_err());

        // nothing but what is in the folder can be removed
        assert!(remove(&data, "../mine.toml").is_err() && file.exists());
        remove(&data, "00040000000A0500.toml").unwrap();
        assert!(!kept.exists());
        std::fs::write(&file, "title_ids = []").unwrap();
        assert!(install(&data, &file).is_err() && !kept.exists());
        std::fs::remove_dir_all(&data).unwrap();
    }

    #[test]
    fn a_kit_names_what_to_hide_and_where_the_camera_is() {
        let kit = Kit::built_in(0x0004_0000_000E_5C00).unwrap();
        assert_eq!(kit.hidden().len(), kit.hide.len());
        assert_eq!(kit.camera.unwrap().at.place, 0x276CAC);
        let wrong = EXAMPLE.replace("[markers]", "[camera]\nbuild = \"rev0\"\nat = { control = 5, walk = 5, place = 5, walker = 0, follow = 0, scene = 0, lock = 0, options = 0, zoom = 0 }\n[markers]");
        assert!(Kit::parse(&wrong).unwrap_err().contains("camera"));
        let wrong = EXAMPLE.replace("[markers]", "hide = [\"nowhere\"]\n[markers]").replacen("moments = []\n", "", 1);
        assert!(Kit::parse(&wrong).is_err());
    }

    #[test]
    fn a_kit_brings_its_own_patches() {
        let kit = Kit::parse(EXAMPLE).unwrap();
        let id = u64::from_str_radix(&kit.title_ids[0], 16).unwrap();
        assert!(kit.goes_with(id, "rev0") && !kit.goes_with(id, "update 1"));
        let patches = enhancements::patches(&kit.patches(), "rev0", &kit.enhancements);
        assert!(patches.iter().any(|patch| patch.name == "16:9" && patch.enabled));
        assert!(enhancements::patches(&kit.patches(), "update 1", &kit.enhancements).is_empty());
    }
}
