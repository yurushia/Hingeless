//! A package update can touch more than one index and the player's settings.
//! Keep the previous files on the same volume until every write succeeds.
//! Removing the journal commits the batch. The session lock serializes both
//! writers and recovery, including a restart after the process was killed.
use crate::Result;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

mod staging;
pub use staging::Staging;

const JOURNAL: &str = ".mido-pending.json";
const BACKUP: &str = ".mido-before-";
const CREATING: &str = ".mido-creating-";

#[must_use = "finish the batch after the last write or drop it to roll back"]
pub struct Batch {
    root: PathBuf,
    pending: Pending,
    recorded: bool,
    retired: Vec<Generation>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pending {
    files: Vec<Replacement>,
    added: Vec<Generation>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Replacement {
    path: String,
    before: Option<(String, [u8; 32])>,
    // Multiple setup inputs can update the same index. An interrupted
    // rename can leave any one of our versions, including the original.
    writes: Vec<[u8; 32]>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Generation {
    path: String,
    digest: String,
    seal: Option<String>,
}

fn hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn random_suffix(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix)
        .is_some_and(|s| s.len() == 16 && s.bytes().all(|b| b.is_ascii_alphanumeric()))
}

fn relative(root: &Path, path: &Path) -> Result<String> {
    let suffix = path
        .strip_prefix(root)?
        .to_str()
        .ok_or("Invalid mod path")?;
    Ok(suffix.replace(std::path::MAIN_SEPARATOR, "/"))
}

// Only recognized manager paths are recoverable. Never use an arbitrary
// filename in a journal to select a save, manual mod or external directory.
fn checked(root: &Path, path: &str) -> Result<PathBuf> {
    let mut p = root.to_owned();
    let mut parts = path.split('/').peekable();
    while let Some(part) = parts.next() {
        if part.is_empty() || part == "." || part == ".." || part.contains(['\\', ':']) {
            return Err("Invalid mod recovery path".into());
        }
        p.push(part);
        if parts.peek().is_some() && !p.symlink_metadata()?.is_dir() {
            return Err(format!("Expected a local mod directory at {}", p.display()).into());
        }
    }
    Ok(p)
}

fn hash(path: &Path) -> Result<Option<[u8; 32]>> {
    match path.symlink_metadata() {
        Ok(m) if m.is_file() => {
            let mut digest = Sha256::new();
            io::copy(&mut fs::File::open(path)?, &mut digest)?;
            Ok(Some(digest.finalize().into()))
        }
        Ok(_) => Err(format!("Expected a regular file: {}", path.display()).into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

impl Replacement {
    fn target(&self, root: &Path) -> Result<PathBuf> {
        if !matches!(
            self.path.as_str(),
            "settings.toml" | "setup.json" | "mods/installed.toml" | "texture-packs/library.json"
        ) && !self
            .path
            .strip_prefix("mod-profiles/")
            .and_then(|s| s.strip_suffix(".toml"))
            .is_some_and(hex)
        {
            return Err("Unrecognized mod recovery file".into());
        }
        checked(root, &self.path)
    }

    fn capture(root: &Path, path: &Path) -> Result<Self> {
        let mut change = Self {
            path: relative(root, path)?,
            before: None,
            writes: vec![],
        };
        let dest = change.target(root)?;
        if let Some(digest) = hash(&dest)? {
            let mut tmp = tempfile::Builder::new()
                .prefix(BACKUP)
                .rand_bytes(16)
                .tempfile_in(dest.parent().unwrap())?;
            io::copy(&mut fs::File::open(&dest)?, tmp.as_file_mut())?;
            tmp.as_file().sync_all()?;
            let name = tmp.path().file_name().unwrap().to_str().unwrap().to_owned();
            if hash(tmp.path())? != Some(digest) {
                return Err(format!("{} changed while saving", dest.display()).into());
            }
            tmp.keep()?;
            change.before = Some((name, digest));
        }
        Ok(change)
    }

    fn backup(&self, root: &Path) -> Result<Option<PathBuf>> {
        let Some((name, _)) = &self.before else {
            return Ok(None);
        };
        if !random_suffix(name, BACKUP) {
            return Err("Invalid mod backup name".into());
        }
        Ok(Some(self.target(root)?.with_file_name(name)))
    }

    fn restore(&self, root: &Path) -> Result<()> {
        let path = self.target(root)?;
        let current = hash(&path)?;
        let before = self.before.as_ref().map(|(_, digest)| *digest);
        if current == before {
            return Ok(());
        }
        if !current.is_some_and(|d| self.writes.contains(&d)) {
            return Err(format!(
                "{} changed outside the mod manager. Old files retained.",
                path.display()
            )
            .into());
        }
        if let Some(backup) = self.backup(root)? {
            if hash(&backup)? != before {
                return Err(format!("Cannot verify mod backup {}", backup.display()).into());
            }
            fs::rename(backup, path)?;
        } else {
            fs::remove_file(path)?;
        }
        Ok(())
    }
}

impl Generation {
    fn new(root: &Path, path: &Path, digest: String) -> Result<Self> {
        let entry = Self {
            path: relative(root, path)?,
            digest,
            seal: None,
        };
        entry.marker()?;
        Ok(entry)
    }

    fn marker(&self) -> Result<&'static str> {
        if hex(&self.digest) {
            if self.path.strip_prefix("mods/packages/") == Some(self.digest.as_str()) {
                return Ok(".mido-install");
            }
            if self
                .path
                .strip_prefix("texture-packs/")
                .is_some_and(|s| random_suffix(s, "pack-"))
            {
                return Ok(".dagda");
            }
            if matches!(
                self.path.as_str(),
                "add-ons/japanese"
                    | "add-ons/textures/hd"
                    | "add-ons/textures/buttons-normal"
                    | "add-ons/textures/buttons-flipped"
            ) {
                return Ok("installed.sha256");
            }
        }
        Err("Invalid managed generation".into())
    }

    fn seal_path(&self, root: &Path) -> Result<PathBuf> {
        let name = self
            .seal
            .as_deref()
            .filter(|s| random_suffix(s, CREATING))
            .ok_or("Invalid generation receipt")?;
        self.marker()?;
        let path = checked(root, &self.path)?;
        if path.try_exists()? && !path.symlink_metadata()?.is_dir() {
            return Err("Expected a local mod directory".into());
        }
        Ok(path.join(name))
    }

    fn remove(&self, root: &Path) -> Result<()> {
        let path = checked(root, &self.path)?;
        let marker = path.join(self.marker()?);
        if path.symlink_metadata().is_ok_and(|m| m.is_dir())
            && marker.symlink_metadata().is_ok_and(|m| m.is_file())
            && fs::read_to_string(marker)?.as_str() == self.digest
        {
            fs::remove_dir_all(path)?;
        }
        Ok(())
    }
}

impl Pending {
    fn clean(&self, root: &Path) {
        for file in &self.files {
            if let Ok(Some(backup)) = file.backup(root) {
                let _ = fs::remove_file(backup);
            }
        }
    }

    fn rollback(&self, root: &Path, recorded: bool) -> Result<()> {
        for file in self.files.iter().rev() {
            file.restore(root)?;
        }
        // If any file cannot be restored, preserve both generations.
        for g in &self.added {
            // Never delete an already committed generation on the strength
            // of a journal alone, even if its content digest matches.
            if g.seal_path(root)?
                .symlink_metadata()
                .is_ok_and(|m| m.is_file())
            {
                g.remove(root)?;
            }
        }
        if recorded {
            fs::remove_file(root.join(JOURNAL))?;
        }
        self.clean(root);
        Ok(())
    }
}

pub(crate) fn interrupted(data: &Path) -> Result<bool> {
    Ok(data.join(JOURNAL).try_exists()?)
}

/// Call only with the game's exclusive session lock held.
pub(crate) fn recover_locked(data: &Path) -> Result<()> {
    staging::reclaim(data);
    let path = data.join(JOURNAL);
    if interrupted(data)? {
        if !path.symlink_metadata()?.is_file() {
            return Err("Invalid mod recovery journal".into());
        }
        let pending: Pending = serde_json::from_reader(fs::File::open(&path)?)?;
        pending.rollback(data, true)?;
        log::warn!("Restored the previous mod profile after an interrupted update");
    }
    Ok(())
}

impl Batch {
    pub fn new(data: &Path) -> Self {
        Self {
            root: data.to_owned(),
            pending: Pending::default(),
            recorded: false,
            retired: vec![],
        }
    }

    fn checkpoint(&mut self) -> Result<()> {
        let file = self.root.join(JOURNAL);
        let mut tmp = NamedTempFile::new_in(&self.root)?;
        serde_json::to_writer(&mut tmp, &self.pending)?;
        tmp.as_file().sync_all()?;
        if self.recorded {
            tmp.persist(&file)?;
        } else if cfg!(target_os = "android") {
            // Shared storage has neither hard links nor a rename that keeps an
            // existing file. The session lock already excludes other writers.
            if file.symlink_metadata().is_ok() {
                return Err("A mod recovery journal already exists".into());
            }
            tmp.persist(&file)?;
        } else {
            tmp.persist_noclobber(&file)?;
        }
        self.recorded = true;
        Ok(())
    }

    pub fn publish(&mut self, path: &Path, new: NamedTempFile) -> Result<()> {
        let name = relative(&self.root, path)?;
        let digest = hash(new.path())?.ok_or("Missing staged file")?;
        if let Some(file) = self.pending.files.iter_mut().find(|f| f.path == name) {
            file.writes.push(digest);
        } else {
            let mut file = Replacement::capture(&self.root, path)?;
            file.writes.push(digest);
            self.pending.files.push(file);
        }
        self.checkpoint()?;
        new.persist(path)?;
        Ok(())
    }

    /// Journal an addition *before* it can become visible outside the
    /// extraction directory. A crash on either side of rename is recoverable.
    pub fn promote(&mut self, source: &Path, path: &Path, digest: String) -> Result<()> {
        match path.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
            Ok(_) => return Err("Mod destination already exists".into()),
        }
        self.record_addition(source, path, digest)?;
        fs::rename(source, path)?;
        Ok(())
    }

    fn record_addition(&mut self, source: &Path, path: &Path, digest: String) -> Result<()> {
        let mut g = Generation::new(&self.root, path, digest)?;
        let (_, name) = tempfile::Builder::new()
            .prefix(CREATING)
            .rand_bytes(16)
            .tempfile_in(source)?
            .keep()?;
        g.seal = Some(name.file_name().unwrap().to_str().unwrap().to_owned());
        self.pending.added.push(g);
        self.checkpoint()
    }

    pub fn retire(&mut self, path: PathBuf, digest: String) -> Result<()> {
        self.retired
            .push(Generation::new(&self.root, &path, digest)?);
        Ok(())
    }

    pub fn retain(&mut self, path: &Path) {
        self.retired.retain(|g| self.root.join(&g.path) != path);
    }

    pub fn finish(mut self) -> Result<()> {
        if self.recorded {
            fs::remove_file(self.root.join(JOURNAL))?;
            self.recorded = false;
        }
        let pending = std::mem::take(&mut self.pending);
        pending.clean(&self.root);
        for g in &pending.added {
            if let Ok(path) = g.seal_path(&self.root) {
                let _ = fs::remove_file(path);
            }
        }
        for g in &self.retired {
            if let Err(err) = g.remove(&self.root) {
                log::warn!("Cannot retire {}: {err}", g.path);
            }
        }
        Ok(())
    }
}

impl Drop for Batch {
    fn drop(&mut self) {
        if let Err(e) = self.pending.rollback(&self.root, self.recorded) {
            log::error!("Mod recovery incomplete: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn put(batch: &mut Batch, dest: &Path, text: &str) -> Result<()> {
        let mut file = NamedTempFile::new_in(dest.parent().unwrap())?;
        file.write_all(text.as_bytes())?;
        file.as_file().sync_all()?;
        batch.publish(dest, file)
    }

    fn pack(root: &Path, name: char) -> Result<PathBuf> {
        let path = root
            .join("texture-packs")
            .join(format!("pack-{}", name.to_string().repeat(16)));
        fs::create_dir_all(&path)?;
        fs::write(path.join(".dagda"), "a".repeat(64))?;
        Ok(path)
    }

    #[test]
    fn interruption_on_either_side_of_the_directory_rename() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let base = temp.path().join("texture-packs");
        fs::create_dir(&base)?;
        for moved in [false, true] {
            let stage = Staging::new(&base)?;
            let dest = base.join(stage.pack_name());
            let mut batch = Batch::new(temp.path());
            let digest = "e".repeat(64);
            fs::write(stage.path().join(".dagda"), &digest)?;
            if moved {
                batch.promote(stage.path(), &dest, digest)?;
            } else {
                batch.record_addition(stage.path(), &dest, digest)?;
            }
            assert_eq!(dest.exists(), moved);
            assert!(interrupted(temp.path())?);
            std::mem::forget(batch);
            drop(stage);
            recover_locked(temp.path())?;
            assert!(!dest.exists());
            assert!(!interrupted(temp.path())?);
        }
        Ok(())
    }

    #[test]
    fn failed_setup_undoes_multiple_updates_but_not_manual_files() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let file = root.join("settings.toml");
        let new = root.join("setup.json");
        let stage = pack(root, 'x')?;
        let old = pack(root, 'y')?;
        let manual = pack(root, 'z')?;
        fs::write(&file, b"original")?;
        {
            let mut b = Batch::new(root);
            for version in ["first", "second"] {
                put(&mut b, &file, version)?;
            }
            put(&mut b, &new, "partial")?;
            b.record_addition(&stage, &stage, "a".repeat(64))?;
            b.retire(old.clone(), "a".repeat(64))?;
            assert!(put(&mut b, &root.join("profile.toml"), "no").is_err());
            assert!(interrupted(root)?);
        }
        assert_eq!(fs::read(&file)?, b"original");
        assert!(!new.exists() && !stage.exists() && old.is_dir());
        let mut b = Batch::new(root);
        put(&mut b, &file, "final")?;
        b.retire(old.clone(), "a".repeat(64))?;
        b.retire(manual.clone(), "f".repeat(64))?;
        b.finish()?;
        assert!(manual.is_dir() && !old.exists());
        assert!(!interrupted(root)?);
        assert_eq!(fs::read(&file)?, b"final");
        Ok(())
    }

    #[test]
    fn interrupted_setup_recovers_on_session_lock_and_retries() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let file = root.join("settings.toml");
        let new = root.join("setup.json");
        let stage = pack(root, 'x')?;
        let old = pack(root, 'y')?;
        fs::write(&file, b"original")?;
        let lock = crate::saves::Session::lock(root)?;
        let mut batch = Batch::new(root);
        batch.record_addition(&stage, &stage, "a".repeat(64))?;
        batch.retire(old.clone(), "a".repeat(64))?;
        put(&mut batch, &file, "first")?;
        put(&mut batch, &file, "second")?;
        put(&mut batch, &new, "partial")?;
        assert!(crate::saves::Session::recover_mods(root).is_err());
        // Simulate process loss both during publish and during rollback.
        batch.pending.files[0].restore(root)?;
        std::mem::forget(batch);
        drop(lock);
        crate::saves::Session::recover_mods(root)?;
        assert_eq!(fs::read(&file)?, b"original");
        assert!(!new.exists() && !stage.exists() && old.is_dir());
        assert!(!interrupted(root)?);
        let mut batch = Batch::new(root);
        put(&mut batch, &new, "final")?;
        batch.finish()?;
        crate::saves::Session::recover_mods(root)?;
        assert_eq!(fs::read(&new)?, b"final");
        Ok(())
    }

    #[test]
    fn external_edits_keep_the_journal_and_both_generations() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let file = root.join("settings.toml");
        fs::write(&file, b"original")?;
        let mut b = Batch::new(root);
        let stage = pack(root, 'x')?;
        b.record_addition(&stage, &stage, "a".repeat(64))?;
        put(&mut b, &file, "partial")?;
        fs::write(&file, b"external")?;
        drop(b);
        assert!(recover_locked(root).is_err());
        assert_eq!(fs::read(&file)?, b"external");
        assert!(interrupted(root)? && stage.is_dir());
        Ok(())
    }

    #[test]
    fn recovery_does_not_touch_saves_or_unrelated_installs() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let file = root.join("user");
        fs::create_dir(&file)?;
        let save = file.join("slot");
        fs::write(&save, b"save")?;
        let unrelated = pack(root, 'p')?;
        let mut b = Batch::new(root);
        for path in [
            "user/slot",
            "mods/../user/slot",
            "setup.json/../user/slot",
            "mod-profiles/1.toml",
        ] {
            assert!(put(&mut b, &root.join(path), "no").is_err());
        }
        assert!(b.record_addition(&file, &file, "a".repeat(64)).is_err());
        let mut g = Generation::new(root, &unrelated, "a".repeat(64))?;
        g.seal = Some(format!("{CREATING}{}", "Q".repeat(16)));
        b.pending.added.push(g);
        b.checkpoint()?;
        drop(b);
        assert!(unrelated.is_dir());
        assert_eq!(fs::read(&save)?, b"save");
        Ok(())
    }
}
