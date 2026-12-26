//! A two-screen game played on one screen: runs it, follows what it shows, and says which pieces of
//! the bottom screen go where over the top one. It opens no window, so every frontend shares it.

pub mod compose;
pub mod layout;
pub mod logo;
pub mod menu;
pub mod mods;
pub mod kit;
pub mod scene;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use image::RgbaImage;
use zakuro_common::Screen;
use zakuro_core::orbit::Orbit;
use zakuro_core::services::hid::InputState;
use zakuro_core::{Config, FrameOutcome, System};
use zakuro_gpu::{Overlay, Panel, SharedDevice, Viewport, Watch, NO_TEXTURE};

use layout::Layout;
use kit::Kit;
use menu::Menus;
use scene::Scene;

/// the top screen's width at its height of 240, on a 16:9 display.
pub const WIDE: f32 = 240.0 * 16.0 / 9.0;

/// replaces a file in one step. a crash or an empty battery leaves the old one or the new one, never a part.
pub fn replace(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let partial = path.with_extension("new");
    let mut file = std::fs::File::create(&partial)?;
    file.write_all(data)?;
    file.sync_all()?;
    std::fs::rename(&partial, path)
}

pub struct Options {
    pub game: PathBuf,
    /// where the saves are.
    pub data: PathBuf,
    /// how many times the console's resolution the 3D is drawn at.
    pub resolution: u32,
    /// the window's GPU device, to draw on.
    pub device: Option<Arc<SharedDevice>>,
    /// a clock to start at, for runs that repeat exactly.
    pub clock: Option<u64>,
    /// the game's update and downloaded content, as CIAs.
    pub update: Option<PathBuf>,
    pub dlc: Vec<PathBuf>,
    /// draw the picture 16:9 where the game's kit can, and not 5:3 as on the console.
    pub wide: bool,
    /// keep the glow the game lays over its 3D picture, which leaves ghosts around characters above 1x.
    pub glow: bool,
    /// draw the battles at 60 frames a second, not at 30 as on the console.
    pub smooth: bool,
    /// use the texture pack that is on.
    pub textures: bool,
    /// use this kit and not the one there is for the game, while making one.
    pub kit: Option<PathBuf>,
    /// draw the bottom screen even while nothing of it shows, for tools that look at it.
    pub keep_bottom: bool,
}

impl Options {
    pub fn new(game: PathBuf, data: PathBuf) -> Options {
        Options { game, data, resolution: 1, device: None, clock: None, update: None, dlc: Vec::new(), wide: true, glow: false, smooth: false, textures: true, kit: None, keep_bottom: false }
    }
}

/// how many frames pictures begun before hiding still come up for.
const OLD_PICTURES: u32 = 4;

pub struct Player {
    pub system: System,
    kit: Option<Kit>,
    scene: Scene,
    layout: Layout,
    panels: Vec<Panel>,
    /// how big the panels are, by what the kit says, or none of them.
    panel_size: Option<f32>,
    /// turns the game's camera with the right stick, when the kit says where it is.
    orbit: Option<Orbit>,
    /// draws the game's menus from its memory, for a game there is a reader for.
    menus: Option<Menus>,
    /// the frontend shows the whole bottom screen, which nothing may be missing from.
    whole: bool,
    /// how many frames the bottom screen has been drawn, and without what the kit hides.
    clean: u32,
    keep_bottom: bool,
    /// nothing of the bottom screen shows, so it is not drawn.
    unseen: bool,
    /// the game's own boxes on the top screen are left out, as a menu here has all that they say.
    boxless: bool,
    /// the top screen's width at its height of 240.
    width: f32,
    program_id: u64,
}

/// whether a game's layout goes with its update, build as in "update 1". The patches a layout needs are made
/// for one version of the game. A game without a layout has nothing to lose.
pub fn goes_with_update(data: &Path, program_id: u64, build: &str) -> bool {
    Kit::find(data, program_id).is_none_or(|kit| kit.goes_with(program_id, build))
}

impl Player {
    pub fn open(options: Options) -> Result<Player, String> {
        let title = zakuro_fs::Title::load(&options.game).map_err(|error| format!("could not read {}, {error}", options.game.display()))?;
        let program_id = title.program_id();
        let kit = match &options.kit {
            Some(file) => Some(Kit::read(file).map_err(|error| format!("{}: {error}", file.display()))?),
            None => Kit::find(&options.data, program_id),
        };
        if kit.as_ref().is_some_and(|kit| !kit.is_for(program_id)) {
            return Err(format!("the kit is for another game. This one's title ID is {program_id:016X}"));
        }
        let wide = |name: &String| name == "16:9";
        let width = if options.wide && kit.iter().any(|kit| kit.enhancements.iter().any(wide)) { WIDE } else { 400.0 };
        let enhancements = kit.iter().map(|kit| (program_id, kit.enhancements.iter().filter(|name| options.wide || !wide(name)).filter(|name| !options.glow || *name != "No glow").chain(kit.smooth.iter().filter(|_| options.smooth)).cloned().collect())).collect();
        let config = Config {
            // to this machine's, at each start
            translate: Some(options.data.join("code")),
            data_dir: Some(options.data),
            // the game's code runs compiled, or not at all
            require_recompiled: true,
            hardware_renderer: true,
            resolution: options.resolution,
            device: options.device,
            clock: options.clock,
            enhancements,
            orbit: kit.as_ref().and_then(|kit| kit.camera.clone()),
            patches: kit.as_ref().map(Kit::patches).unwrap_or_default(),
            update: options.update,
            dlc: options.dlc,
            texture_packs: options.textures,
            ..Config::default()
        };
        let system = zakuro_core::loader::load(&options.game, config).map_err(|error| error.to_string())?;
        let orbit = kit.as_ref().and_then(|kit| kit.camera.as_ref()).map(|camera| Orbit::new(camera.at));
        let menus = Menus::new(program_id, Arc::new(title));
        let mut player = Player { system, kit, orbit, menus, keep_bottom: options.keep_bottom, unseen: false, boxless: false, scene: Scene::default(), layout: Layout::default(), panels: Vec::new(), panel_size: Some(1.0), whole: false, clean: 0, width, program_id };
        player.watch();
        Ok(player)
    }

    /// goes back to a state the system saved.
    pub fn load_state(&mut self, state: &[u8]) -> Result<(), String> {
        self.system.load_state(state).map_err(|error| error.to_string())?;
        self.start_over();
        Ok(())
    }

    /// forgets what was on the screens, which are other ones now.
    fn start_over(&mut self) {
        if let Some(orbit) = &mut self.orbit {
            orbit.start_over();
        }
        self.scene = Scene::default();
        self.layout = Layout::default();
        self.panels.clear();
        self.menus.iter_mut().for_each(Menus::start_over);
        self.watch();
    }

    fn watch(&mut self) {
        let boxes = self.menus.iter().flat_map(Menus::boxes).map(|hidden| hidden.texture);
        let watch = self.kit.as_ref().map_or(Watch::Nothing, |kit| Watch::Textures(kit.textures().into_iter().chain(boxes).collect()));
        self.system.gpu.watch_sprites(watch);
        self.hide();
    }

    /// has the game leave out what the kit hides, while pieces of the bottom screen show and not all of it.
    fn hide(&mut self) {
        self.clean = 0;
        let kit = self.kit.as_ref().filter(|_| !self.whole);
        let mut hidden = kit.map_or_else(Vec::new, Kit::hidden);
        self.boxless = !self.whole && self.menus.as_ref().is_some_and(Menus::whole);
        if self.boxless {
            hidden.extend(self.menus.iter().flat_map(Menus::boxes));
        }
        self.system.gpu.hide_sprites(hidden);
    }

    /// tells whether the frontend shows the whole bottom screen now, over the top one say.
    pub fn show_whole(&mut self, whole: bool) {
        if self.whole != whole {
            self.whole = whole;
            self.hide();
        }
    }

    /// takes another kit for the game, one being edited say.
    pub fn set_kit(&mut self, text: &str) -> Result<(), String> {
        let kit = Kit::parse(text)?;
        if !kit.is_for(self.program_id) {
            return Err(format!("it is for another game. This one's title ID is {:016X}", self.program_id));
        }
        self.kit = Some(kit);
        self.start_over();
        Ok(())
    }

    /// what the game is drawing in small pieces, as markers to put into a kit. takes a few frames.
    pub fn draws(&mut self) -> String {
        self.system.gpu.watch_sprites(Watch::Everything);
        let mut drawn = Vec::new();
        for _ in 0..6 {
            self.system.run_frame();
            drawn = self.system.gpu.shown_sprites().copied().collect();
        }
        self.watch();
        let mut text = String::new();
        for sprite in drawn {
            let (format, width, height) = sprite.texture;
            let texture = if sprite.texture == NO_TEXTURE { "none".into() } else { format!("{format:X}:{width}x{height}") };
            let [left, top, right, bottom] = sprite.span;
            let screen = if sprite.bottom { "bottom" } else { "top" };
            text += &format!("{{ screen = \"{screen}\", texture = \"{texture}\", at = [{left:.3}, {top:.3}, {:.3}, {:.3}] }}\n", right - left, bottom - top);
        }
        text
    }

    /// runs a frame. a touch of the player's goes before one that turns a page.
    pub fn frame(&mut self, mut input: InputState) -> FrameOutcome {
        input.touch = input.touch.or_else(|| self.scene.tapping());
        let hushed = self.kit.as_ref().map_or(&[][..], |kit| self.scene.hushed(kit));
        self.system.hush_sounds(hushed);
        if let Some(menus) = self.menus.as_ref().filter(|_| !self.whole) {
            menus.steer(&mut input);
        }
        self.system.set_input(input);
        // while nothing shows that the kit has a name for, the player is out in the field
        let field = self.moment().is_none() && !self.whole;
        if let Some(orbit) = &mut self.orbit {
            orbit.update(field, &input);
        }
        let outcome = self.system.run_frame();
        let sprites: Vec<_> = self.system.gpu.shown_sprites().collect();
        if let Some(kit) = &self.kit {
            self.scene.frame(kit, &sprites, input.buttons);
            self.panels = match self.panel_size {
                Some(size) => self.layout.panels(self.scene.moment(kit), &self.scene, self.width, size),
                None => Vec::new(),
            };
        }
        if let Some(menus) = &mut self.menus {
            menus.frame(&self.system.memory, self.kit.as_ref().and_then(|kit| Some(self.scene.moment(kit)?.name.as_str())));
            if !menus.needs_pieces() {
                self.panels.clear();
            }
        }
        if self.boxless != (!self.whole && self.menus.as_ref().is_some_and(Menus::whole)) {
            self.hide();
        }
        // nobody sees the bottom screen while no piece of it shows, so the game's work on it is left out
        let unseen = !self.keep_bottom && !self.whole && self.panels.is_empty();
        if self.unseen != unseen {
            self.unseen = unseen;
            self.system.gpu.leave_out_bottom(unseen);
        }
        // the first pictures of it afterwards are still empty, or have the sheet that the kit leaves out
        let hides = self.kit.as_ref().is_some_and(|kit| !kit.hide.is_empty());
        self.clean = if !unseen && (!hides || self.system.gpu.bottom_layer_ready()) { self.clean + 1 } else { 0 };
        if self.clean <= OLD_PICTURES {
            self.panels.clear();
        } else if hides {
            self.panels.iter_mut().for_each(|panel| panel.clear = true);
        }
        outcome
    }

    /// the pieces of the bottom screen over the top one now.
    pub fn panels(&self) -> &[Panel] {
        &self.panels
    }

    /// the menus drawn here, for a presenter to put over the top screen, which is at place in the window.
    pub fn overlay(&mut self, place: Viewport) -> Overlay {
        self.menus.as_mut().filter(|_| !self.whole).map_or_else(Overlay::default, |menus| menus.overlay(place))
    }

    /// draws the panels at this size of what the kit says, or leaves them out.
    pub fn set_panel_size(&mut self, size: Option<f32>) {
        self.panel_size = size;
    }

    /// the top screen's width at its height of 240, for the frontend to show it by.
    pub fn width(&self) -> f32 {
        self.width
    }

    /// what the game is showing, by its name in the kit.
    pub fn moment(&self) -> Option<&str> {
        Some(self.scene.moment(self.kit.as_ref()?)?.name.as_str())
    }

    /// both screens as the game drew them.
    pub fn screens(&mut self) -> [RgbaImage; 2] {
        [Screen::Top, Screen::Bottom].map(|screen| {
            // reading gives the picture shown the time before, so the second one is what shows now
            self.system.read_screen_scaled(screen);
            let (pixels, width, height) = self.system.read_screen_scaled(screen);
            RgbaImage::from_raw(width, height, pixels.to_vec()).expect("a screen is whole")
        })
    }

    /// the picture on the one screen.
    pub fn picture(&mut self, width: u32, height: u32) -> RgbaImage {
        let [top, bottom] = self.screens();
        let mut picture = compose::compose(&top, &bottom, &self.panels, width, height);
        if let Some(menus) = &mut self.menus {
            menus.onto(&mut picture);
        }
        picture
    }
}
