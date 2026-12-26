//! SMT IV series engine shared by the IV and Apocalypse frontends.
pub mod art;
pub mod camera;
pub mod i18n;
pub mod metrics;
pub mod mods;
pub mod pacing;
pub mod performance;
pub mod presenter;
pub mod saves;
pub mod scene;
pub mod sprites;

/// `File::try_lock` reports Unsupported on Android, whose kernel does have flock.
/// The lock belongs to the open file, as with the standard library's.
#[cfg(target_os = "android")]
pub fn try_lock(file: &std::fs::File) -> std::result::Result<(), std::fs::TryLockError> {
    use std::{fs::TryLockError, io, os::fd::AsRawFd};
    // SAFETY: the descriptor stays open for the duration of the call.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    match error.kind() {
        // SD cards and other shared storage have no locks at all. The app
        // runs a single game process, so nobody else can hold this one.
        io::ErrorKind::Unsupported => Ok(()),
        io::ErrorKind::WouldBlock => Err(TryLockError::WouldBlock),
        _ => Err(TryLockError::Error(error)),
    }
}
#[cfg(not(target_os = "android"))]
pub fn try_lock(file: &std::fs::File) -> std::result::Result<(), std::fs::TryLockError> {
    file.try_lock()
}

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
