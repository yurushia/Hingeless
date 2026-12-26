//! SDL's activity loads this library and calls SDL_main on its own thread.
//! The launcher passes ordinary command-line options and sets a few variables.
use crate::Result;
use std::{
    env,
    ffi::{c_char, c_int, c_void, CStr, CString, OsStr, OsString},
    os::{fd::AsRawFd, unix::ffi::OsStrExt},
    sync::OnceLock,
};

static ARGS: OnceLock<Vec<OsString>> = OnceLock::new();

/// The standard library has no process arguments here.
pub fn args() -> Vec<OsString> {
    ARGS.get().cloned().unwrap_or_default()
}

#[no_mangle]
pub extern "C" fn SDL_main(argc: c_int, argv: *mut *mut c_char) -> c_int {
    // SAFETY: SDL passes argc valid C strings that outlive this call.
    let args = (0..argc as usize)
        .map(|i| unsafe { CStr::from_ptr(*argv.add(i)) })
        .map(|arg| OsStr::from_bytes(arg.to_bytes()).to_owned())
        .collect();
    let _ = ARGS.set(args);
    if let Err(e) = log_to_file() {
        eprintln!("Cannot open the log: {e}");
    }
    sdl3::hint::set("SDL_ORIENTATIONS", "LandscapeLeft LandscapeRight");
    // Back opens the pause menu instead of closing the game without saving.
    sdl3::hint::set("SDL_ANDROID_TRAP_BACK_BUTTON", "1");
    let result = std::panic::catch_unwind(|| {
        custom_driver()?;
        crate::run()
    });
    let message = match result {
        Ok(Ok(())) => return 0,
        Ok(Err(e)) => e.to_string(),
        Err(_) => "The game stopped unexpectedly. The log has the details.".into(),
    };
    crate::report(&message);
    1
}

/// Android slows the processor while a game waits between frames, then takes
/// too long to speed up again. These tell it how much time each frame needs.
pub struct Performance {
    /// The session and the function that reports to it. Android 13 has both.
    session: Option<(*mut c_void, unsafe extern "C" fn(*mut c_void, i64) -> c_int)>,
    cpu: i64,
}

impl Performance {
    /// Call from the game thread once its helpers run. They would inherit the priority.
    pub fn start() -> Self {
        type Manager = unsafe extern "C" fn() -> *mut c_void;
        type Create = unsafe extern "C" fn(*mut c_void, *const i32, usize, i64) -> *mut c_void;
        // Half a tick. The rest is for the GPU and for a sudden heavy scene.
        const TARGET: i64 = 8_000_000;
        // SAFETY: the signatures match the NDK's performance_hint.h. The library
        // and the session both live as long as the process.
        let (raised, session) = unsafe {
            let raised = libc::setpriority(libc::PRIO_PROCESS, 0, -10) == 0;
            let library = libc::dlopen(c"libandroid.so".as_ptr(), libc::RTLD_NOW);
            let symbol = |name: &CStr| {
                let found = (!library.is_null()).then(|| libc::dlsym(library, name.as_ptr()));
                found.filter(|f| !f.is_null())
            };
            let session = (|| {
                let manager = symbol(c"APerformanceHint_getManager")?;
                let create = symbol(c"APerformanceHint_createSession")?;
                let report = symbol(c"APerformanceHint_reportActualWorkDuration")?;
                let manager = std::mem::transmute::<*mut c_void, Manager>(manager)();
                if manager.is_null() {
                    return None;
                }
                let create = std::mem::transmute::<*mut c_void, Create>(create);
                let session = create(manager, &libc::gettid(), 1, TARGET);
                (!session.is_null()).then(|| (session, std::mem::transmute(report)))
            })();
            (raised, session)
        };
        println!("performance_hints={} priority={raised}", session.is_some());
        Self {
            session,
            cpu: thread_time(),
        }
    }

    /// Report one tick. Processor time leaves out the waits for sound and screen.
    pub fn frame(&mut self) {
        let now = thread_time();
        let spent = now - std::mem::replace(&mut self.cpu, now);
        if let Some((session, report)) = self.session {
            // SAFETY: the session belongs to this thread and is never closed.
            unsafe { report(session, spent.max(1)) };
        }
    }
}

impl Drop for Performance {
    fn drop(&mut self) {
        // A restart starts new helper threads from this one.
        // SAFETY: this only changes the calling thread.
        unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, 0) };
    }
}

/// Nanoseconds of processor time this thread has used.
fn thread_time() -> i64 {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: the clock always exists and the structure is ours.
    unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut time) };
    time.tv_sec * 1_000_000_000 + time.tv_nsec
}

/// Android discards both standard streams. Keep the last run for reports.
fn log_to_file() -> Result<()> {
    let Some(path) = env::var_os("MASAKADO_LOG") else {
        return Ok(());
    };
    // Pressing Play after a crash must not erase what the crash left behind.
    let path = std::path::PathBuf::from(path);
    let _ = std::fs::rename(&path, path.with_file_name("log-previous.txt"));
    let file = std::fs::File::create(path)?;
    for stream in [libc::STDOUT_FILENO, libc::STDERR_FILENO] {
        // SAFETY: both descriptors are valid. The streams keep their own copy.
        if unsafe { libc::dup2(file.as_raw_fd(), stream) } < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    Ok(())
}

/// Open the system Vulkan loader with a user-supplied Adreno driver behind it.
/// SDL and the renderer exchange handles, so both have to use this one library.
fn custom_driver() -> Result<()> {
    let Some(path) = env::var_os("MASAKADO_DRIVER").map(std::path::PathBuf::from) else {
        println!("driver=system");
        return Ok(());
    };
    const CUSTOM: c_int = 1;
    type Open = unsafe extern "C" fn(
        c_int,
        c_int,
        *const c_char,
        *const c_char,
        *const c_char,
        *const c_char,
        *const c_char,
        *mut *mut c_void,
    ) -> *mut c_void;
    let text = |s: &OsStr| CString::new(s.as_bytes());
    let name = text(path.file_name().ok_or("Invalid GPU driver path")?)?;
    // libadrenotools joins the folder and file name without a separator.
    let mut folder = path.parent().ok_or("Invalid GPU driver path")?.to_owned();
    folder.push("");
    let folder = text(folder.as_os_str())?;
    let hooks = text(&env::var_os("MASAKADO_LIBS").ok_or("Missing library folder")?)?;
    let failed = || {
        format!(
            "Cannot load the GPU driver {}. Choose another driver in the launcher.",
            path.display()
        )
    };
    // SAFETY: the signature matches libadrenotools' driver.h. Neither library
    // is ever closed, so the loader's entry point stays valid.
    unsafe {
        let library = libc::dlopen(c"libadrenotools.so".as_ptr(), libc::RTLD_NOW);
        if library.is_null() {
            return Err(failed().into());
        }
        let open = libc::dlsym(library, c"adrenotools_open_libvulkan".as_ptr());
        if open.is_null() {
            return Err(failed().into());
        }
        let open = std::mem::transmute::<*mut c_void, Open>(open);
        let null = std::ptr::null();
        let vulkan = open(
            libc::RTLD_NOW,
            CUSTOM,
            null,
            hooks.as_ptr(),
            folder.as_ptr(),
            name.as_ptr(),
            null,
            std::ptr::null_mut(),
        );
        if vulkan.is_null() {
            return Err(failed().into());
        }
        let entry = libc::dlsym(vulkan, c"vkGetInstanceProcAddr".as_ptr());
        if entry.is_null() {
            return Err(failed().into());
        }
        zakuro_gpu::set_vulkan_loader(std::mem::transmute::<*mut c_void, _>(entry));
        // Read by the bundled SDL. See android/sdl.cmake.
        if !sdl3::sys::properties::SDL_SetPointerProperty(
            sdl3::sys::properties::SDL_GetGlobalProperties(),
            c"mido.vulkan_library".as_ptr(),
            vulkan,
        ) {
            return Err(sdl3::get_error().into());
        }
    }
    println!("driver={}", path.display());
    Ok(())
}
