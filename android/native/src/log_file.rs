//! The log, in logcat and in a file.

use std::fs::File;
use std::io::Write;
use std::sync::{Mutex, Once};
use std::time::Instant;

static FILE: Mutex<Option<(File, Instant)>> = Mutex::new(None);

struct Log;

impl log::Log for Log {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        let ours = ["zakuro", "player", "onescreen"].iter().any(|name| metadata.target().starts_with(name));
        metadata.level() <= if ours { log::Level::Info } else { log::Level::Warn }
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let text = format!("{}: {}", record.target(), record.args());
        if let Some((file, since)) = &mut *FILE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) {
            let _ = writeln!(file, "{:9.3} {:5} {text}", since.elapsed().as_secs_f32(), record.level());
        }
        let priority = match record.level() {
            log::Level::Error => 6,
            log::Level::Warn => 5,
            _ => 4,
        };
        if let Ok(text) = std::ffi::CString::new(text) {
            // SAFETY: both are C strings, which it copies
            unsafe { ndk_sys::__android_log_write(priority, c"Hingeless".as_ptr(), text.as_ptr()) };
        }
    }

    fn flush(&self) {}
}

pub fn start(path: &str) {
    match File::create(path) {
        Ok(file) => *FILE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((file, Instant::now())),
        Err(error) => log::warn!("there is no log file, {error}"),
    }
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let _ = log::set_logger(&Log);
        log::set_max_level(log::LevelFilter::Info);
        std::panic::set_hook(Box::new(|panic| log::error!("{panic}\n{}", std::backtrace::Backtrace::force_capture())));
    });
}
