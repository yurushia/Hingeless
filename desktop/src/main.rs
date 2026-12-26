//! Plays a two-screen game in one window.
//!
//! hingeless --check KIT
//! hingeless GAME [--data DIR] [--kit FILE] [--fullscreen] [--state FILE] [--play RECORDING]
//!
//! --check tells whether a kit is sound, and what is wrong with it. --kit plays with a kit and reads it
//! again each time it is saved. F10 prints what the game is drawing, as markers for a kit.
//! --state starts from a quick save, and --play presses the buttons of a recording, for checking layouts.

mod audio;
mod input;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use player::{kit::Kit, Options, Player, WIDE};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};
use zakuro_common::Screen;
use zakuro_core::{replay::Replay, FrameOutcome};
use zakuro_gpu::backend::{layout, panel_touch, vulkan::VulkanPresenter};
use zakuro_gpu::{Inset, Overlay, PresentError, Presenter, ScreenFilter, ScreenImage, ScreenLayout, ScreenOrientation, Viewport};

/// one of the console's frames, about 16.71 ms.
const FRAME: Duration = Duration::from_nanos(zakuro_core::CYCLES_PER_FRAME * 1_000_000_000 / zakuro_core::kernel::thread::CPU_CLOCK_HZ);
/// further behind than this, it starts over rather than run fast to catch up.
const CATCH_UP: Duration = Duration::from_millis(200);

struct Arguments {
    game: PathBuf,
    data: PathBuf,
    kit: Option<PathBuf>,
    fullscreen: bool,
    state: Option<PathBuf>,
    play: Option<PathBuf>,
}

const USAGE: &str = "hingeless GAME [--data DIR] [--kit FILE] [--fullscreen] [--state FILE] [--play RECORDING]";

fn arguments() -> Result<Arguments, String> {
    let home = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/share")));
    let home = home.unwrap_or_default();
    let mut data = home.join("hingeless");
    // the program's first name
    if !data.exists() && home.join("onescreen").is_dir() {
        data = home.join("onescreen");
    }
    let (mut game, mut kit, mut fullscreen, mut state, mut play) = (None, None, false, None, None);
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().map(PathBuf::from).ok_or(USAGE);
        match arg.to_str() {
            Some("--data") => data = value()?,
            Some("--kit") => kit = Some(value()?),
            Some("--fullscreen") => fullscreen = true,
            Some("--state") => state = Some(value()?),
            Some("--play") => play = Some(value()?),
            Some(option) if option.starts_with("--") => return Err(USAGE.into()),
            _ => game = Some(PathBuf::from(arg)),
        }
    }
    Ok(Arguments { game: game.ok_or(USAGE)?, data, kit, fullscreen, state, play })
}

/// the kit being edited, read again whenever it is saved.
struct Edited {
    path: PathBuf,
    read: Option<SystemTime>,
}

struct App {
    arguments: Arguments,
    // the presenter goes before the window it draws in
    presenter: Option<VulkanPresenter>,
    window: Option<Arc<Window>>,
    player: Option<Player>,
    input: input::Input,
    sound: Option<audio::Audio>,
    kit: Option<Edited>,
    /// a recording being played, and the frame it is at.
    recording: Option<(Replay, u64)>,
    /// the whole bottom screen is up over the top one.
    bottom: bool,
    /// the pointer, in window pixels, and whether it is pressing.
    pointer: (f32, f32),
    pressing: bool,
    next_frame: Instant,
    /// frames since the title was last changed, and when that was.
    counted: (u32, Instant),
    failed: Option<String>,
}

impl App {
    fn start(&mut self, events: &ActiveEventLoop) -> Result<(), String> {
        let screen = Some(Fullscreen::Borderless(None)).filter(|_| self.arguments.fullscreen);
        let attributes = Window::default_attributes().with_title("Hingeless").with_inner_size(PhysicalSize::new(1920, 1080)).with_fullscreen(screen);
        let window = Arc::new(events.create_window(attributes).map_err(|error| error.to_string())?);
        let size = window.inner_size();
        let mut presenter = VulkanPresenter::new(&window, (size.width.max(1), size.height.max(1))).map_err(|error| format!("Vulkan did not start, {error}"))?;
        presenter.set_top_width(WIDE);
        presenter.set_scaling(ScreenFilter::Smooth, false);
        presenter.set_layout(self.arrangement());
        let player = Player::open(Options {
            resolution: 5,
            device: presenter.shared_device(),
            clock: self.recording.as_ref().map(|(recording, _)| recording.clock()),
            kit: self.arguments.kit.clone(),
            ..Options::new(self.arguments.game.clone(), self.arguments.data.clone())
        })?;
        self.sound = audio::Audio::open(zakuro_core::AUDIO_SAMPLE_RATE).inspect_err(|error| log::warn!("no sound, {error}")).ok();
        (self.presenter, self.window, self.player) = (Some(presenter), Some(window), Some(player));
        self.next_frame = Instant::now();
        if let Some(state) = self.arguments.state.clone() {
            self.load(&state)?;
        }
        Ok(())
    }

    fn arrangement(&self) -> ScreenLayout {
        ScreenLayout::OneScreen { bottom: self.bottom, inset: Inset::POPUP }
    }

    fn toggle_bottom(&mut self) {
        self.bottom = !self.bottom;
        if let Some(player) = &mut self.player {
            player.show_whole(self.bottom);
        }
        let arrangement = self.arrangement();
        if let Some(presenter) = &mut self.presenter {
            presenter.set_layout(arrangement);
        }
    }

    /// the spot of the bottom screen under the pointer while it presses.
    fn touch(&self) -> Option<(u16, u16)> {
        let (window, player) = (self.window.as_ref()?, self.player.as_ref()?);
        if !self.pressing {
            return None;
        }
        let size = window.inner_size();
        let (top, bottom) = layout(size.width, size.height, self.arrangement(), ScreenOrientation::North, WIDE, false);
        let (x, y) = self.pointer;
        if let Some(Viewport { x: left, y: up, width, height }) = bottom.filter(|_| self.bottom) {
            let (u, v) = ((x - left) / width, (y - up) / height);
            return ((0.0..1.0).contains(&u) && (0.0..1.0).contains(&v)).then_some(((u * 320.0) as u16, (v * 240.0) as u16));
        }
        panel_touch(top?, player.panels(), x, y)
    }

    fn step(&mut self) -> Result<bool, String> {
        self.reload();
        if self.input.poll() {
            self.toggle_bottom();
        }
        let input = match &mut self.recording {
            Some((recording, frame)) => {
                *frame += 1;
                recording.input(*frame - 1)
            }
            None => self.input.state(self.touch()),
        };
        let Some(player) = &mut self.player else { return Ok(true) };
        match player.frame(input) {
            FrameOutcome::Completed => {}
            FrameOutcome::Exited => return Ok(false),
            FrameOutcome::Faulted => return Err(format!("the game stopped, {}", player.system.fatal_errors.join("; "))),
        }
        let sound = player.system.take_audio();
        if let Some(audio) = &self.sound {
            audio.push(&sound);
        }
        self.show()?;
        self.count();

        self.next_frame += FRAME;
        let now = Instant::now();
        if now < self.next_frame {
            std::thread::sleep(self.next_frame - now);
        } else if now - self.next_frame > CATCH_UP {
            self.next_frame = now;
        }
        Ok(true)
    }

    fn show(&mut self) -> Result<(), String> {
        let (Some(player), Some(presenter)) = (&mut self.player, &mut self.presenter) else { return Ok(()) };
        // the whole bottom screen has the pieces on it already
        presenter.set_panels(if self.bottom { &[] } else { player.panels() });
        let scale = player.system.gpu.scale();
        let [top, bottom] = [Screen::Top, Screen::Bottom].map(|screen| match player.system.gpu_screen(screen) {
            Some(gpu) => (Default::default(), screen.width() * scale, screen.height() * scale, Some(gpu)),
            None => {
                let (pixels, width, height) = player.system.read_screen_scaled(screen);
                (pixels, width, height, None)
            }
        });
        let image = |(pixels, width, height, gpu): &(Arc<Vec<u8>>, u32, u32, Option<zakuro_gpu::GpuScreen>)| (pixels.clone(), *width, *height, *gpu);
        let (top, bottom) = (image(&top), image(&bottom));
        let right = ScreenImage { width: 0, height: 0, pixels: &[], gpu: None };
        let size = self.window.as_ref().map(|window| window.inner_size()).unwrap_or_default();
        let place = layout(size.width, size.height, ScreenLayout::OneScreen { bottom: self.bottom, inset: Inset::POPUP }, ScreenOrientation::North, WIDE, false).0;
        let overlay = place.map_or_else(Overlay::default, |place| player.overlay(place));
        let shown = presenter.present(
            ScreenImage { width: top.1, height: top.2, pixels: &top.0, gpu: top.3 },
            ScreenImage { width: bottom.1, height: bottom.2, pixels: &bottom.0, gpu: bottom.3 },
            right,
            &overlay,
        );
        match shown {
            Ok(()) | Err(PresentError::OutOfDate) => Ok(()),
            Err(error) => Err(format!("the picture could not be shown, {error}")),
        }
    }

    /// the speed and the moment in the title, for debugging layouts.
    fn count(&mut self) {
        self.counted.0 += 1;
        let elapsed = self.counted.1.elapsed();
        if elapsed >= Duration::from_millis(500) {
            if let (Some(window), Some(player)) = (&self.window, &self.player) {
                window.set_title(&format!("Hingeless - {:.0} fps - {}", self.counted.0 as f32 / elapsed.as_secs_f32(), player.moment().unwrap_or("no layout")));
            }
            self.counted = (0, Instant::now());
        }
    }

    /// reads the kit being edited when its file changed.
    fn reload(&mut self) {
        let (Some(edited), Some(player)) = (&mut self.kit, &mut self.player) else { return };
        let changed = std::fs::metadata(&edited.path).and_then(|file| file.modified()).ok();
        if changed.is_none() || changed == edited.read {
            return;
        }
        edited.read = changed;
        match std::fs::read_to_string(&edited.path).map_err(|error| error.to_string()).and_then(|text| player.set_kit(&text)) {
            Ok(()) => println!("Read {}", edited.path.display()),
            Err(error) => println!("{} was not used: {error}", edited.path.display()),
        }
    }

    /// the game's one quick save, apart from its own saves.
    fn quick_save(&self) -> PathBuf {
        let title = self.player.as_ref().map_or(0, |player| player.system.kernel.program_id);
        self.arguments.data.join(format!("quick-{title:016X}.state"))
    }

    fn save(&mut self) -> Result<(), String> {
        let path = self.quick_save();
        let Some(player) = &mut self.player else { return Ok(()) };
        let state = player.system.save_state().map_err(|error| error.to_string())?;
        // put in place whole, the last one stays when this one cannot be written
        player::replace(&path, &state).map_err(|error| error.to_string())
    }

    fn load(&mut self, path: &std::path::Path) -> Result<(), String> {
        let Some(player) = &mut self.player else { return Ok(()) };
        let state = std::fs::read(path).map_err(|error| format!("could not read {}, {error}", path.display()))?;
        player.load_state(&state)?;
        if let Some(audio) = &self.sound {
            audio.clear();
        }
        self.next_frame = Instant::now();
        Ok(())
    }

    /// saves what the window shows as a picture.
    fn screenshot(&mut self) {
        let (Some(player), Some(window)) = (&mut self.player, &self.window) else { return };
        let size = window.inner_size();
        let folder = self.arguments.data.join("screenshots");
        let seconds = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |time| time.as_secs());
        let path = folder.join(format!("{seconds}.png"));
        let height = (size.width as f32 * 9.0 / 16.0) as u32;
        let saved = std::fs::create_dir_all(&folder).map_err(|error| error.to_string()).and_then(|()| player.picture(size.width, height).save(&path).map_err(|error| error.to_string()));
        match saved {
            Ok(()) => println!("Saved {}", path.display()),
            Err(error) => println!("The screenshot was not saved, {error}"),
        }
        self.next_frame = Instant::now();
    }

    fn key(&mut self, key: KeyCode, pressed: bool, repeat: bool) {
        match key {
            KeyCode::Tab if pressed && !repeat => self.toggle_bottom(),
            KeyCode::F5 if pressed && !repeat => match self.save() {
                Ok(()) => println!("Quick saved"),
                Err(error) => println!("Not quick saved, {error}"),
            },
            KeyCode::F9 if pressed && !repeat => match self.load(&self.quick_save()) {
                Ok(()) => println!("Quick loaded"),
                Err(error) => println!("Not quick loaded, {error}"),
            },
            KeyCode::F10 if pressed && !repeat => {
                if let Some(player) = &mut self.player {
                    println!("{}", player.draws());
                }
            }
            KeyCode::F12 if pressed && !repeat => self.screenshot(),
            KeyCode::F11 if pressed && !repeat => {
                if let Some(window) = &self.window {
                    window.set_fullscreen(if window.fullscreen().is_some() { None } else { Some(Fullscreen::Borderless(None)) });
                }
            }
            _ => self.input.key(key, pressed),
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.window.is_none() {
            if let Err(error) = self.start(events) {
                self.failed = Some(error);
                events.exit();
            }
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::Focused(false) => self.input.release(),
            WindowEvent::Resized(size) => {
                if let Some(presenter) = &mut self.presenter {
                    presenter.resize(size.width.max(1), size.height.max(1));
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(key) = event.physical_key {
                    self.key(key, event.state == ElementState::Pressed, event.repeat);
                }
            }
            WindowEvent::CursorMoved { position, .. } => self.pointer = (position.x as f32, position.y as f32),
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => self.pressing = state == ElementState::Pressed,
            WindowEvent::RedrawRequested => match self.step() {
                Ok(true) => {}
                Ok(false) => events.exit(),
                Err(error) => {
                    self.failed = Some(error);
                    events.exit();
                }
            },
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _: &ActiveEventLoop) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
}

fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "--check") {
        let file = PathBuf::from(args.get(1).ok_or(USAGE)?);
        let kit = Kit::read(&file).map_err(|error| format!("{} has a mistake: {error}", file.display()))?;
        println!("{} is sound: {} by {}, version {}, {} markers, {} moments", file.display(), kit.name, kit.author, kit.version, kit.markers.len(), kit.moments.len());
        return Ok(());
    }
    let arguments = arguments()?;
    let kit = arguments.kit.clone().map(|path| Edited { path, read: None });
    let recording = arguments.play.as_ref().map(|path| Replay::open(path)).transpose().map_err(|error| format!("the recording did not open, {error}"))?.map(|recording| (recording, 0));
    let mut app = App {
        arguments,
        presenter: None,
        window: None,
        player: None,
        input: input::Input::new(),
        sound: None,
        kit,
        recording,
        bottom: false,
        pointer: (0.0, 0.0),
        pressing: false,
        next_frame: Instant::now(),
        counted: (0, Instant::now()),
        failed: None,
    };
    let events = EventLoop::new().map_err(|error| error.to_string())?;
    let ran = events.run_app(&mut app).map_err(|error| error.to_string());
    // the game lets go of the window's GPU device before the window does
    app.player = None;
    app.failed.take().map_or(ran, Err)
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    if let Err(error) = run() {
        eprintln!("hingeless: {error}");
        std::process::exit(1);
    }
}
