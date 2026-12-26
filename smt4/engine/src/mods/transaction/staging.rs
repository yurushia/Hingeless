//! A large import can be interrupted before there is anything to journal.
//! Keep its receipt outside the extracted tree, under a separate lock for
//! the lifetime of the worker. A cancelled worker may outlive its menu.
use super::{checked, random_suffix};
use crate::Result;
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};

const PREFIX: &str = ".mido-unpack-";
const OWNER: &str = "owner";
const PAYLOAD: &str = "files";

pub struct Staging {
    // Drop the file before TempDir removes the containing directory.
    _lease: File,
    root: tempfile::TempDir,
    payload: PathBuf,
}

impl Staging {
    pub fn new(parent: &Path) -> Result<Self> {
        let root = tempfile::Builder::new()
            .prefix(PREFIX)
            .rand_bytes(16)
            .tempdir_in(parent)?;
        let mut lease = File::create_new(root.path().join(OWNER))?;
        crate::try_lock(&lease)?;
        lease.write_all(root.path().file_name().unwrap().as_encoded_bytes())?;
        let payload = root.path().join(PAYLOAD);
        fs::create_dir(&payload)?;
        Ok(Self {
            _lease: lease,
            root,
            payload,
        })
    }

    pub fn path(&self) -> &Path {
        &self.payload
    }

    /// Keep the existing library format when promoting a texture pack.
    pub fn pack_name(&self) -> String {
        let name = self.root.path().file_name().unwrap().to_str().unwrap();
        format!("pack-{}", &name[PREFIX.len()..])
    }
}

pub(super) fn reclaim(data: &Path) {
    for subdir in ["texture-packs", "mods/packages", "add-ons"] {
        let Ok(parent) = checked(data, subdir) else {
            continue;
        };
        if !parent.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            continue;
        }
        let Ok(entries) = fs::read_dir(parent) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str().filter(|n| random_suffix(n, PREFIX)) else {
                continue;
            };
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            // Best effort. Unknown files and read-only or busy directories
            // must never prevent an otherwise valid game from starting.
            let _ = remove_idle(&entry.path(), name);
        }
    }
}

fn remove_idle(dir: &Path, name: &str) -> Result<()> {
    let marker = dir.join(OWNER);
    if !marker.symlink_metadata()?.is_file() {
        return Ok(());
    }
    let file = File::options().read(true).write(true).open(&marker)?;
    if crate::try_lock(&file).is_err() {
        return Ok(());
    }
    let mut owner = String::new();
    (&file).take(64).read_to_string(&mut owner)?;
    if owner != name {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let name = entry?.file_name();
        if name != OWNER && name != PAYLOAD {
            return Ok(());
        }
    }
    let files = dir.join(PAYLOAD);
    match files.symlink_metadata() {
        Ok(t) if t.is_dir() => fs::remove_dir_all(files)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        _ => return Ok(()),
    }
    drop(file);
    fs::remove_file(marker)?;
    fs::remove_dir(dir)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reclaim_only_idle_owned_extractions() -> Result<()> {
        let data = tempfile::tempdir()?;
        for name in ["texture-packs", "mods/packages", "add-ons"] {
            let base = data.path().join(name);
            fs::create_dir_all(&base)?;
            let stage = Staging::new(&base)?;
            let held = stage.path().join("first");
            fs::write(&held, "work")?;
            assert!(random_suffix(&stage.pack_name(), "pack-"));
            reclaim(data.path());
            assert!(held.exists());
            drop(stage._lease);
            let lost = stage.root.keep();
            let fake = base.join(format!("{PREFIX}{}", "8".repeat(16)));
            fs::create_dir(&fake)?;
            fs::write(fake.join(OWNER), "wrong")?;
            reclaim(data.path());
            assert!(!lost.exists());
            assert!(fake.join(OWNER).exists());
        }
        Ok(())
    }

    #[test]
    fn leave_unexpected_files_and_replaced_directories_alone() -> Result<()> {
        let data = tempfile::tempdir()?;
        let base = data.path().join("texture-packs");
        fs::create_dir(&base)?;
        let stage = Staging::new(&base)?;
        drop(stage._lease);
        let path = stage.root.keep();
        fs::write(path.join("mine"), "manual")?;
        reclaim(data.path());
        assert!(path.join("mine").exists());
        #[cfg(unix)]
        {
            fs::remove_file(path.join("mine"))?;
            fs::remove_dir(path.join(PAYLOAD))?;
            std::os::unix::fs::symlink(data.path(), path.join(PAYLOAD))?;
            reclaim(data.path());
            assert!(path.join(PAYLOAD).is_symlink());
        }
        Ok(())
    }
}
