//! Runs the game on a thread of its own. Java's calls only leave word for it here.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use ndk::native_window::NativeWindow;
use player::{Options, Player};
use raw_window_handle::{AndroidDisplayHandle, DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle};
use zakuro_common::Screen;
use zakuro_core::services::hid::{InputState, PadState};
use zakuro_core::FrameOutcome;
use zakuro_gpu::backend::{layout, panel_touch, vulkan::VulkanPresenter};
use zakuro_gpu::{Inset, Overlay, PresentError, Presenter, ScreenFilter, ScreenImage, ScreenLayout, ScreenOrientation, Viewport};

use crate::audio::Audio;
use crate::driver::Driver;

/// one of the console's frames, about 16.71 ms.
const FRAME: Duration = Duration::from_nanos(zakuro_core::CYCLES_PER_FRAME * 1_000_000_000 / zakuro_core::kernel::thread::CPU_CLOCK_HZ);
/// further behind than this, it starts over rather than run fast to catch up.
const CATCH_UP: Duration = Duration::from_millis(200);
/// pictures whose times the overlay's graph shows.
const TIMES: usize = 120;
/// how far a stick has to lean before it counts.
const DEADZONE: f32 = 0.15;

/// what Java's Native names by number.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Command {
    Pause,
    Resume,
    Bottom,
    QuickSave,
    QuickLoad,
    Restart,
    Quit,
}

const COMMANDS: [Command; 7] = [Command::Pause, Command::Resume, Command::Bottom, Command::QuickSave, Command::QuickLoad, Command::Restart, Command::Quit];

#[derive(Clone, Default)]
struct Settings(HashMap<String, String>);

impl Settings {
    fn new(words: &[String]) -> Settings {
        Settings(words.chunks_exact(2).map(|pair| (pair[0].clone(), pair[1].clone())).collect())
    }

    fn path(&self, key: &str) -> Option<PathBuf> {
        self.0.get(key).filter(|path| !path.is_empty()).map(PathBuf::from)
    }

    fn number(&self, key: &str, otherwise: f32) -> f32 {
        self.0.get(key).and_then(|value| value.parse().ok()).unwrap_or(otherwise)
    }

    fn on(&self, key: &str, otherwise: bool) -> bool {
        self.0.get(key).map_or(otherwise, |value| value == "true")
    }

    fn volume(&self) -> f32 {
        if self.on("mute", false) { 0.0 } else { self.number("volume", 100.0).clamp(0.0, 100.0) / 100.0 }
    }

    fn panel_size(&self) -> f32 {
        self.number("panel_size", 100.0).clamp(50.0, 150.0) / 100.0
    }
}

#[derive(Default)]
struct Shared {
    settings: Settings,
    /// they changed since the game last looked.
    changed: bool,
    commands: VecDeque<Command>,
    window: Option<NativeWindow>,
    /// counts the windows given and taken, and the one the game thread has dealt with.
    window_number: u64,
    window_taken: u64,
    buttons: u32,
    /// Pressed since the last frame, also when let go already.
    tapped: u32,
    sticks: [[f32; 2]; 2],
    finger: Option<(f32, f32)>,
    running: bool,
    state: String,
    notice: String,
    now: [f32; 3],
    times: VecDeque<f32>,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);
static CHANGED: Condvar = Condvar::new();

fn lock() -> MutexGuard<'static, Option<Shared>> {
    SHARED.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn with<T>(work: impl FnOnce(&mut Shared) -> T) -> T {
    let done = work(lock().get_or_insert_default());
    CHANGED.notify_all();
    done
}

pub fn start(words: &[String]) {
    let settings = Settings::new(words);
    let begin = with(|shared| {
        shared.settings = settings.clone();
        shared.state = "starting".into();
        !std::mem::replace(&mut shared.running, true)
    });
    if !begin {
        return;
    }
    for (name, key) in [("HOME", "data"), ("XDG_CACHE_HOME", "shaders"), ("TMPDIR", "cache")] {
        if let Some(path) = settings.path(key) {
            let _ = std::fs::create_dir_all(&path);
            std::env::set_var(name, path);
        }
    }
    // the game's code runs on this thread, whose stack is as big as a PC program's
    let thread = std::thread::Builder::new().name("game".into()).stack_size(16 << 20).spawn(|| {
        // SAFETY: only this thread's priority, the one Android gives what draws the display
        unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, -8) };
        let ended = std::panic::catch_unwind(run).unwrap_or_else(|panic| {
            let why = panic.downcast_ref::<String>().map(String::as_str).or_else(|| panic.downcast_ref::<&str>().copied());
            Err(format!("Hingeless stopped working. {}", why.unwrap_or_default()))
        });
        if let Err(error) = &ended {
            log::error!("{error}");
        }
        with(|shared| {
            shared.state = ended.map_or_else(|error| format!("failed\n{error}"), |()| "ended".into());
            shared.running = false;
            shared.window_taken = u64::MAX;
        });
    });
    if let Err(error) = thread {
        with(|shared| shared.state = format!("failed\nThe game could not start, {error}"));
    }
}

pub fn configure(words: &[String]) {
    with(|shared| {
        shared.settings = Settings::new(words);
        shared.changed = true;
    });
}

pub fn window(window: Option<NativeWindow>) {
    let gone = window.is_none();
    let number = with(|shared| {
        shared.window = window;
        shared.window_number += 1;
        shared.window_number
    });
    if gone {
        // Android takes the window back as this returns. a game that is loading holds its own reference meanwhile
        let waiting = |shared: &mut Option<Shared>| shared.as_ref().is_some_and(|shared| shared.running && shared.window_taken < number);
        let _ = CHANGED.wait_timeout_while(lock(), Duration::from_secs(1), waiting);
    }
}

pub fn pad(buttons: u32, left: [f32; 2], right: [f32; 2]) {
    with(|shared| {
        (shared.buttons, shared.sticks) = (buttons, [left, right]);
        shared.tapped |= buttons;
    });
}

pub fn touch(at: Option<(f32, f32)>) {
    with(|shared| shared.finger = at);
}

pub fn command(number: i32) {
    if let Some(command) = usize::try_from(number).ok().and_then(|number| COMMANDS.get(number)) {
        with(|shared| shared.commands.push_back(*command));
    }
}

pub fn state() -> String {
    with(|shared| shared.state.clone())
}

pub fn notice() -> String {
    with(|shared| std::mem::take(&mut shared.notice))
}

pub fn stats() -> ([f32; 3], Vec<f32>) {
    with(|shared| (shared.now, shared.times.iter().copied().collect()))
}

struct Window(NativeWindow);

impl Window {
    fn size(&self) -> (u32, u32) {
        (self.0.width().max(1) as u32, self.0.height().max(1) as u32)
    }

    /// asks for a display rate the game's 60 frames fit evenly.
    fn ask_for_60(&self) {
        #[link(name = "nativewindow")]
        extern "C" {
            fn ANativeWindow_setFrameRate(window: *mut ndk_sys::ANativeWindow, rate: f32, compatibility: i8) -> i32;
        }
        const FIXED_SOURCE: i8 = 1;
        // SAFETY: a window this holds a reference to
        unsafe { ANativeWindow_setFrameRate(self.0.ptr().as_ptr(), 60.0, FIXED_SOURCE) };
    }
}

impl HasWindowHandle for Window {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        self.0.window_handle()
    }
}

impl HasDisplayHandle for Window {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        // SAFETY: Android has one display handle, with nothing in it
        Ok(unsafe { DisplayHandle::borrow_raw(AndroidDisplayHandle::new().into()) })
    }
}

/// why the game stopped.
enum Ended {
    Quit,
    Restart,
}

fn run() -> Result<(), String> {
    let settings = with(|shared| shared.settings.clone());
    let driver = Driver::load(settings.path("driver").as_deref(), &settings.path("libraries").unwrap_or_default())?;
    let window = loop {
        let mut shared = CHANGED.wait_while(lock(), |shared| shared.as_ref().is_some_and(|shared| shared.window.is_none() && !shared.commands.contains(&Command::Quit))).unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(shared) = shared.as_mut() else { continue };
        if shared.commands.contains(&Command::Quit) {
            return Ok(());
        }
        shared.window_taken = shared.window_number;
        if let Some(window) = shared.window.clone() {
            break Window(window);
        }
    };
    window.ask_for_60();
    let presenter = VulkanPresenter::with_entry(&window, window.size(), driver.entry.clone()).map_err(|error| format!("The picture could not start. Hingeless needs a GPU driver with Vulkan 1.3. {error}"))?;
    let mut view = View { presenter, window: Some(window), bottom: false, width: 400.0 };
    view.presenter.set_scaling(ScreenFilter::Smooth, false);
    // in turn, each on its own refresh. a newer picture that takes the place of a waiting one, as mailbox has it,
    // loses both when the GPU has not finished the newer. the console's rate is just below 60, so none pile up
    // not with a short queue: a picture over 17 ms, as every other one of SMT IV's, then holds the game to 40 a second
    view.presenter.set_vsync(true);
    loop {
        with(|shared| {
            shared.state = "starting".into();
            shared.changed = false;
            shared.commands.retain(|command| *command != Command::Restart);
        });
        // the game goes before the view it draws in
        if let Ended::Quit = play(&mut view)? {
            return Ok(());
        }
    }
}

struct View {
    // the presenter goes before the window it draws in
    presenter: VulkanPresenter,
    window: Option<Window>,
    /// the whole bottom screen is up over the top one.
    bottom: bool,
    width: f32,
}

impl View {
    fn arrangement(&self) -> ScreenLayout {
        ScreenLayout::OneScreen { bottom: self.bottom, inset: Inset::POPUP }
    }

    fn arrange(&mut self, player: &Player) {
        self.width = player.width();
        self.presenter.set_top_width(self.width);
        self.presenter.set_layout(self.arrangement());
    }

    /// takes the window Java gave last, or lets go of the one it took.
    fn follow(&mut self) -> Result<(), String> {
        let Some((window, number)) = with(|shared| (shared.window_taken != shared.window_number).then(|| (shared.window.clone(), shared.window_number))) else { return Ok(()) };
        let same = matches!((&self.window, &window), (Some(old), Some(new)) if old.0.ptr() == new.ptr());
        if let (true, Some(window)) = (same, &self.window) {
            let (width, height) = window.size();
            self.presenter.resize(width, height);
        } else {
            if self.window.is_some() {
                self.presenter.detach_surface();
                self.window = None;
            }
            if let Some(window) = window.map(Window) {
                window.ask_for_60();
                self.presenter.attach_surface(&window, window.size()).map_err(|error| format!("The picture could not come back, {error}"))?;
                self.window = Some(window);
            }
        }
        with(|shared| shared.window_taken = number);
        Ok(())
    }

    /// where the top screen is in the window.
    fn top(&self) -> Option<Viewport> {
        let (width, height) = self.window.as_ref()?.size();
        layout(width, height, self.arrangement(), ScreenOrientation::North, self.width, false).0
    }

    /// the spot of the bottom screen under the finger.
    fn touch(&self, player: &Player, (x, y): (f32, f32)) -> Option<(u16, u16)> {
        let (width, height) = self.window.as_ref()?.size();
        let (top, bottom) = layout(width, height, self.arrangement(), ScreenOrientation::North, self.width, false);
        if let Some(Viewport { x: left, y: up, width, height }) = bottom.filter(|_| self.bottom) {
            let (u, v) = ((x - left) / width, (y - up) / height);
            return ((0.0..1.0).contains(&u) && (0.0..1.0).contains(&v)).then_some(((u * 320.0) as u16, (v * 240.0) as u16));
        }
        panel_touch(top?, player.panels(), x, y)
    }

    fn show(&mut self, player: &mut Player) -> Result<(), String> {
        if self.window.is_none() {
            return Ok(());
        }
        player.show_whole(self.bottom);
        // the whole bottom screen has the pieces on it already
        self.presenter.set_panels(if self.bottom { &[] } else { player.panels() });
        let scale = player.system.gpu.scale();
        let [top, bottom] = [Screen::Top, Screen::Bottom].map(|screen| match player.system.gpu_screen(screen) {
            Some(gpu) => (Default::default(), screen.width() * scale, screen.height() * scale, Some(gpu)),
            None => {
                let (pixels, width, height) = player.system.read_screen_scaled(screen);
                (pixels, width, height, None)
            }
        });
        let overlay = self.top().map_or_else(Overlay::default, |top| player.overlay(top));
        let shown = self.presenter.present(
            ScreenImage { width: top.1, height: top.2, pixels: &top.0, gpu: top.3 },
            ScreenImage { width: bottom.1, height: bottom.2, pixels: &bottom.0, gpu: bottom.3 },
            ScreenImage { width: 0, height: 0, pixels: &[], gpu: None },
            &overlay,
        );
        match shown {
            Ok(()) | Err(PresentError::OutOfDate) => Ok(()),
            // Android can take the window before it says so
            Err(error) if with(|shared| shared.window_taken != shared.window_number) => {
                log::warn!("a picture went missing with the window, {error}");
                Ok(())
            }
            Err(error) => Err(format!("The picture could not be shown, {error}")),
        }
    }
}

fn play(view: &mut View) -> Result<Ended, String> {
    let settings = with(|shared| shared.settings.clone());
    let data = settings.path("data").ok_or("There is no folder for the game's data.")?;
    let options = Options {
        resolution: settings.number("resolution", 4.0) as u32,
        device: view.presenter.shared_device(),
        update: settings.path("update"),
        dlc: settings.path("dlc").into_iter().collect(),
        wide: settings.0.get("aspect").is_none_or(|aspect| aspect == "16:9"),
        glow: settings.on("glow", false),
        smooth: settings.0.get("frame_rate").is_some_and(|rate| rate == "60"),
        textures: settings.on("hd_textures", true),
        ..Options::new(settings.path("game").ok_or("There is no game to start.")?, data.clone())
    };
    let mut player = Player::open(options)?;
    player.set_panel_size(Some(settings.panel_size()));
    view.arrange(&player);
    let state = data.join(format!("quick-{}.state", settings.0.get("title").map_or("", String::as_str)));
    let mut volume = settings.volume();
    let mut sound = Audio::open().inspect_err(|error| log::warn!("no sound, {error}")).ok();
    let mut paused = false;
    let mut tapped = 0;
    let mut next = Instant::now();
    let mut shown_last = Instant::now();
    let mut counted = (0u32, Duration::ZERO, Instant::now());

    with(|shared| shared.state = "running".into());

    loop {
        view.follow()?;
        while let Some(command) = with(|shared| shared.commands.pop_front()) {
            match command {
                Command::Pause => paused = true,
                Command::Resume => paused = false,
                Command::Bottom => {
                    view.bottom = !view.bottom;
                    view.arrange(&player);
                }
                Command::QuickSave => {
                    let saved = quick_save(&mut player, &state);
                    with(|shared| shared.notice = saved.map_or_else(|error| format!("Not saved. {error}"), |()| "Quick saved".into()));
                }
                Command::QuickLoad => {
                    let loaded = std::fs::read(&state).map_err(|_| "There is no quick save yet.".to_owned()).and_then(|state| player.load_state(&state));
                    if let Some(sound) = &sound {
                        sound.clear();
                    }
                    with(|shared| shared.notice = loaded.map_or_else(|error| format!("Not loaded. {error}"), |()| "Quick save loaded".into()));
                }
                Command::Restart => return Ok(Ended::Restart),
                Command::Quit => return Ok(Ended::Quit),
            }
            next = Instant::now();
        }
        if with(|shared| std::mem::take(&mut shared.changed)) {
            let settings = with(|shared| shared.settings.clone());
            volume = settings.volume();
            player.set_panel_size(Some(settings.panel_size()));
        }
        if paused || view.window.is_none() {
            let idle = |shared: &mut Option<Shared>| shared.as_ref().is_some_and(|shared| shared.commands.is_empty() && !shared.changed && shared.window_taken == shared.window_number);
            let _ = CHANGED.wait_timeout_while(lock(), Duration::from_millis(500), idle);
            next = Instant::now();
            shown_last = next;
            continue;
        }

        let began = Instant::now();
        let (buttons, sticks, finger, new) = with(|shared| (shared.buttons, shared.sticks, shared.finger, std::mem::take(&mut shared.tapped)));
        // two frames at least, for games that look at every other one
        let buttons = buttons | new | std::mem::replace(&mut tapped, new);
        let mut input = InputState { buttons: PadState::from_bits_truncate(buttons & 0xFFF), ..InputState::default() };
        let leaning = |[x, y]: [f32; 2]| Some((x, y)).filter(|(x, y)| x.hypot(*y) > DEADZONE);
        if let Some((x, y)) = leaning(sticks[0]) {
            (input.circle_x, input.circle_y) = (x, y);
        }
        if let Some((x, y)) = leaning(sticks[1]) {
            (input.c_stick_x, input.c_stick_y) = (x, y);
        }
        input.touch = finger.and_then(|at| view.touch(&player, at));
        match player.frame(input) {
            FrameOutcome::Completed => {}
            FrameOutcome::Exited => return Ok(Ended::Quit),
            FrameOutcome::Faulted => return Err(format!("The game stopped. {}", player.system.fatal_errors.join("; "))),
        }
        let samples = player.system.take_audio();
        if sound.as_ref().is_some_and(Audio::lost) {
            sound = Audio::open().inspect_err(|error| log::warn!("no sound, {error}")).ok();
        }
        if let Some(sound) = &sound {
            sound.push(&samples, volume);
        }
        view.show(&mut player)?;

        let now = Instant::now();
        counted.0 += 1;
        counted.1 += now - began;
        let since = now - counted.2;
        with(|shared| {
            shared.times.push_back((now - shown_last).as_secs_f32() * 1000.0);
            if shared.times.len() > TIMES {
                shared.times.pop_front();
            }
            if since >= Duration::from_millis(500) {
                let rate = counted.0 as f32 / since.as_secs_f32();
                shared.now = [rate, rate * FRAME.as_secs_f32() * 100.0, counted.1.as_secs_f32() * 1000.0 / counted.0 as f32];
            }
        });
        if since >= Duration::from_millis(500) {
            counted = (0, Duration::ZERO, now);
        }
        shown_last = now;

        next += FRAME;
        if now < next {
            std::thread::sleep(next - now);
        } else if now - next > CATCH_UP {
            next = now;
        }
    }
}

fn quick_save(player: &mut Player, path: &Path) -> Result<(), String> {
    let state = player.system.save_state().map_err(|error| error.to_string())?;
    // put in place whole, the last one stays when this one cannot be written
    player::replace(path, &state).map_err(|error| error.to_string())
}
