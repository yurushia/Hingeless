mod import;
#[cfg(test)]
mod tests;
pub use import::{stage, Staged};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
use zakuro_gpu::pack::{Pack, Rules};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Demons,
    Portraits,
    Backgrounds,
    Models,
    Fonts,
    Interface,
    Other,
}
impl Category {
    // Classify the nearest specific folder first (e.g. UI & Misc/Font).
    pub fn of(file: &Path) -> Self {
        for name in file.ancestors().skip(1).filter_map(Path::file_name) {
            return match name.to_string_lossy().to_ascii_lowercase().as_str() {
                "demons"
                | "demon artwork"
                | "demon conversation"
                | "conversation demons"
                | "compendium demons" => Self::Demons,
                "portraits" | "characters" | "humans" | "character portraits" => Self::Portraits,
                "backgrounds" | "background" | "stage cards" => Self::Backgrounds,
                "3d models textures" | "3d models" | "models" | "armor" | "environments" => {
                    Self::Models
                }
                "fonts" | "font" => Self::Fonts,
                "ui & misc" | "interface" | "ui" | "hud" | "misc" => Self::Interface,
                _ => continue,
            };
        }
        Self::Other
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Demons => text::PACK_DEMONS,
            Self::Portraits => text::PACK_PORTRAITS,
            Self::Backgrounds => text::PACK_BACKGROUNDS,
            Self::Models => text::PACK_MODELS,
            Self::Fonts => text::PACK_FONTS,
            Self::Interface => text::PACK_UI,
            Self::Other => text::PACK_OTHER,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    directory: String,
    digest: String,
    pub bytes: u64,
    pub counts: BTreeMap<Category, usize>,
    pub disabled: BTreeSet<Category>,
    pub prewarm: bool,
    pub enabled: bool,
}
impl Entry {
    // The two observed Drive halves each contain seven different font
    // sheets. Match the distribution, never the font count by itself.
    pub(crate) fn incomplete_hd(&self) -> bool {
        use Category::*;
        let counts = [Demons, Portraits, Backgrounds, Models, Fonts, Interface]
            .map(|k| self.counts.get(&k).copied().unwrap_or(0));
        self.counts.len() == 6
            && matches!(
                counts,
                [302, 201, 131, 4, 7, 112] | [297, 208, 126, 4, 7, 115]
            )
    }
    pub fn recommended(&mut self) {
        use Category::*;
        self.disabled.clear();
        // A renamed copy of the tested distribution can still be recognized.
        // Other packs should retain all categories, including their fonts.
        let hd = self.name.eq_ignore_ascii_case("SMTIVAHD")
            || [
                (Demons, 599),
                (Portraits, 409),
                (Backgrounds, 257),
                (Models, 8),
                (Fonts, 14),
                (Interface, 227),
            ]
            .iter()
            .all(|(k, n)| self.counts.get(k) == Some(n));
        if hd && self.counts.contains_key(&Backgrounds) {
            self.disabled.insert(Backgrounds);
        }
        self.prewarm = hd || PREWARM_BY_DEFAULT;
    }
    pub fn selected(&self) -> usize {
        self.counts
            .iter()
            .filter(|(k, _)| !self.disabled.contains(k))
            .map(|(_, n)| n)
            .sum()
    }
    pub fn open_with(&self, data: &Path, profile: Option<&Rules>) -> Option<Pack> {
        let directory = root(data).join(&self.directory);
        let rules = Rules {
            prewarm: self.prewarm || profile.is_some_and(|r| r.prewarm),
            exclude: profile.map_or_else(Vec::new, |r| r.exclude.clone()),
        };
        Pack::open_filtered(&directory, &rules, |p| {
            !self.disabled.contains(&Category::of(p))
        })
    }
}

fn root(data: &Path) -> PathBuf {
    data.join("texture-packs")
}

#[derive(Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Library {
    pub packs: Vec<Entry>,
}
impl Library {
    pub fn read(data: &Path) -> Result<Self> {
        let json = match fs::read(root(data).join("library.json")) {
            Ok(j) => j,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        let lib: Self = serde_json::from_slice(&json)?;
        let mut seen = BTreeSet::new();
        for p in &lib.packs {
            if !p
                .directory
                .strip_prefix("pack-")
                .is_some_and(|n| n.len() == 16 && n.bytes().all(|c| c.is_ascii_alphanumeric()))
                || !seen.insert(p.directory.to_ascii_lowercase())
                || p.name.chars().any(char::is_control)
            {
                return Err("Invalid texture pack entry".into());
            }
        }
        Ok(lib)
    }
    pub fn activate(&mut self, index: usize) {
        for (i, entry) in self.packs.iter_mut().enumerate() {
            entry.enabled = i == index;
        }
    }
    pub fn existing(&self, pack: &Entry) -> Option<usize> {
        self.packs
            .iter()
            .position(|e| e.name.eq_ignore_ascii_case(&pack.name))
    }
    pub fn add(&mut self, mut pack: Entry, replace: Option<usize>) -> usize {
        if let Some(i) = replace {
            let old = &self.packs[i];
            pack.disabled.clone_from(&old.disabled);
            pack.prewarm = old.prewarm;
            pack.enabled = old.enabled;
            pack.name.clone_from(&old.name);
            self.packs[i] = pack;
            i
        } else {
            self.packs.push(pack);
            let index = self.packs.len() - 1;
            self.activate(index);
            index
        }
    }

    /// The game session lock serializes writers. Publish the new index before
    /// retiring a generation. No paths supplied by the player are deleted.
    #[cfg(test)]
    pub fn commit(&self, data: &Path, previous: &Self, stage: Option<Staged>) -> Result<()> {
        let mut batch = mido::mods::transaction::Batch::new(data);
        self.publish(data, previous, stage, &mut batch)?;
        batch.finish()?;
        Ok(())
    }

    pub(crate) fn publish(
        &self,
        data: &Path,
        previous: &Self,
        stage: Option<Staged>,
        batch: &mut mido::mods::transaction::Batch,
    ) -> Result<()> {
        if Self::read(data)? != *previous {
            return Err("Texture packs changed on disk. Reopen the menu.".into());
        }
        let base = root(data);
        let mut file = tempfile::NamedTempFile::new_in(&base)?;
        serde_json::to_writer_pretty(file.as_file_mut(), self)?;
        file.as_file().sync_all()?;
        if let Some(s) = stage {
            batch.promote(
                s.temp.path(),
                &base.join(&s.entry.directory),
                s.entry.digest,
            )?;
        }
        batch.publish(&base.join("library.json"), file)?;
        for p in &previous.packs {
            if !self
                .packs
                .iter()
                .any(|current| current.directory == p.directory)
            {
                batch.retire(base.join(&p.directory), p.digest.clone())?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
fn install_pack(data: &Path, path: &Path) -> Result<()> {
    let mut batch = mido::mods::transaction::Batch::new(data);
    install_into(data, path, &mut batch)?;
    batch.finish()?;
    Ok(())
}

pub fn install_into(
    data: &Path,
    path: &Path,
    batch: &mut mido::mods::transaction::Batch,
) -> Result<()> {
    let mut last = 0;
    install_with(data, path, batch, |n| {
        if n / 32 != last {
            last = n / 32;
            println!(
                "progress {:.3} Reading texture files ({n})",
                0.55 + 0.25 * n as f32 / (n + 800) as f32
            );
        }
        true
    })
}

/// `progress` gets the number of files so far and returns false to cancel.
pub fn install_with(
    data: &Path,
    path: &Path,
    batch: &mut mido::mods::transaction::Batch,
    progress: impl FnMut(usize) -> bool,
) -> Result<()> {
    let prev = Library::read(data)?;
    let st = stage(data, path, progress)?;
    let mut next = prev.clone();
    let old = prev.existing(&st.entry);
    if old.is_some_and(|i| {
        prev.packs[i].digest == st.entry.digest
            && root(data).join(&prev.packs[i].directory).is_dir()
    }) {
        println!("Texture pack already installed. Keeping your choices.");
        return Ok(());
    }
    let i = next.add(st.entry.clone(), old);
    let pack = &next.packs[i];
    println!(
        "{}: {} selected / {} textures",
        pack.name,
        pack.selected(),
        pack.counts.values().sum::<usize>()
    );
    next.publish(data, &prev, Some(st), batch)
}

use std::sync::{Arc, Weak};
#[derive(Default, Clone)]
pub struct Live {
    directory: Option<String>,
    folder: Option<PathBuf>,
    pack: Weak<Pack>,
}
impl Live {
    #[allow(dead_code)] // Used by Dagda’s live preview.
    pub fn mounted(&self) -> Option<Arc<Pack>> {
        self.pack.upgrade()
    }

    pub fn counts(&self, entry: &Entry) -> Option<(usize, usize)> {
        if self.directory.as_ref() != Some(&entry.directory) {
            return None;
        }
        let pack = self.pack.upgrade()?;
        let counts = self
            .folder
            .as_ref()
            .map_or_else(|| pack.counts(), |path| pack.counts_in(path));
        (counts.0 > 0).then_some(counts)
    }

    #[allow(dead_code)] // IV mounts a second, independent button overlay.
    pub fn bind(&mut self, data: &Path, entry: Option<&Entry>, pack: &Arc<Pack>) {
        self.directory = entry.map(|e| e.directory.clone());
        self.folder = self.directory.as_ref().map(|d| root(data).join(d));
        self.pack = Arc::downgrade(pack);
        if entry.is_some_and(|e| self.counts(e).is_none()) {
            *self = Self::default();
        }
    }
}
