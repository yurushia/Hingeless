//! The SDL menus use this picker when a desktop file dialog needs a mouse.
//! Listing is shallow. Nothing is written to the selected folder.
use crate::{i18n as t, Result};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

const PAGE: usize = 7;

/// Inspect from a single open file. No second read from removable storage
/// is necessary when the game also needs a private copy for extraction.
/// The caller owns any partial output and drops it on cancellation.
pub fn read_archive(
    file: &mut fs::File,
    len: u64,
    mut copy: impl std::io::Write,
    progress: &dyn Fn(u8) -> bool,
) -> Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::{Read, Seek};
    file.rewind()?;
    let mut buffer = vec![0u8; 256 * 1024];
    let mut hash = Sha256::new();
    let mut read = 0;
    while read < len {
        if !progress((read.saturating_mul(100) / len) as u8) {
            return Err("Cancelled".into());
        }
        let n = file.read(&mut buffer)?;
        read += n as u64;
        if n == 0 || read > len {
            return Err("File changed during import".into());
        }
        hash.update(&buffer[..n]);
        copy.write_all(&buffer[..n])?;
    }
    if file.read(&mut buffer[..1])? != 0 {
        return Err("File changed during import".into());
    }
    if !progress(100) {
        return Err("Cancelled".into());
    }
    Ok(format!("{:x}", hash.finalize()))
}

#[derive(Clone)]
struct Entry {
    path: PathBuf,
    folder: bool,
    size: u64,
}

#[derive(Clone, Default)]
pub struct Browser {
    here: PathBuf,
    home: PathBuf,
    history: Vec<(PathBuf, usize)>,
    entries: Vec<Entry>,
    roots: Vec<Entry>,
    offset: usize,
    textures: bool,
    mods: PathBuf,
    extra: &'static [&'static str],
}

pub enum Pick {
    Stay(usize),
    Open(PathBuf),
    Exit,
}

impl Browser {
    pub fn open(data: &Path, textures: bool) -> Result<Self> {
        let home = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| data.to_path_buf());
        let mut browser = Self {
            textures,
            home: home.clone(),
            mods: data.join("mods"),
            ..Self::default()
        };
        let mut roots = vec![
            home.join("Downloads"),
            data.join("mods/inbox"),
            browser.mods.clone(),
            home,
            PathBuf::from("/run/media"),
        ];
        #[cfg(windows)]
        for d in b'C'..=b'Z' {
            roots.push(PathBuf::from(format!("{}:\\", d as char)));
        }
        #[cfg(not(windows))]
        roots.push(PathBuf::from("/"));
        for path in roots {
            if path.is_dir() && !browser.entries.iter().any(|e| e.path == path) {
                browser.entries.push(Entry {
                    path,
                    folder: true,
                    size: 0,
                });
            }
        }
        Ok(browser)
    }

    pub fn with_extensions(mut self, extensions: &'static [&'static str]) -> Self {
        self.extra = extensions;
        self
    }

    fn read(&mut self, dir: &Path) -> Result<()> {
        let mut items = vec![];
        for e in fs::read_dir(dir)? {
            let e = e?;
            let name = e.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') || name.chars().any(char::is_control) {
                continue;
            }
            let path = e.path();
            let Ok(meta) = path.metadata() else { continue };
            let kind = meta.file_type();
            if kind.is_dir() {
                items.push(Entry {
                    path,
                    folder: true,
                    size: 0,
                });
            } else if kind.is_file()
                && path.extension().is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("zip")
                        || self.extra.iter().any(|s| ext.eq_ignore_ascii_case(s))
                })
            {
                items.push(Entry {
                    path,
                    folder: false,
                    size: meta.len(),
                });
            }
        }
        items.sort_by_cached_key(|e| {
            (
                e.folder,
                e.path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase(),
            )
        });
        self.here = dir.to_owned();
        self.entries = items;
        self.offset = 0;
        Ok(())
    }

    fn folder_option(&self) -> bool {
        self.textures && !self.here.as_os_str().is_empty() && self.here.parent().is_some()
    }

    pub fn rows(&self) -> Vec<(String, String)> {
        let row = |s: &str| (s.to_owned(), String::new());
        let mut result = vec![];
        if self.folder_option() {
            result.push(row(t::MOD_USE_FOLDER));
        }
        for e in self.entries.iter().skip(self.offset).take(PAGE) {
            let label = if self.here.as_os_str().is_empty() {
                if e.path == self.mods {
                    t::MOD_PROFILE_FOLDER.to_owned()
                } else if e.path == self.mods.join("inbox") {
                    format!("{}/inbox", t::MOD_PROFILE_FOLDER)
                } else if e.path == self.home {
                    "~".into()
                } else if let Ok(relative) = e.path.strip_prefix(&self.home) {
                    Path::new("~").join(relative).to_string_lossy().into_owned()
                } else {
                    e.path.to_string_lossy().into_owned()
                }
            } else {
                e.path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            };
            let size = if e.folder {
                ">".into()
            } else if e.size >= 1 << 20 {
                format!("{:.1} MiB", e.size as f64 / 1048576.)
            } else {
                format!("{} KiB", e.size.div_ceil(1024))
            };
            result.push((label, size));
        }
        if self.offset + PAGE < self.entries.len() {
            result.push(row(t::NEXT_PAGE));
        }
        if self.offset > 0 {
            result.push(row(t::PREVIOUS_PAGE));
        }
        result.push(row(t::GO_BACK));
        result
    }

    pub fn hint(&self) -> &str {
        if self.here.as_os_str().is_empty() {
            t::MOD_BROWSE_HINT
        } else if self.entries.is_empty() && !self.folder_option() {
            t::MOD_EMPTY
        } else {
            self.here.to_str().unwrap_or(t::MOD_BROWSE_HINT)
        }
    }

    pub fn back(&mut self) -> Result<Pick> {
        let Some((dir, idx)) = self.history.last().cloned() else {
            return Ok(Pick::Exit);
        };
        if dir.as_os_str().is_empty() {
            self.here = dir;
            self.entries = std::mem::take(&mut self.roots);
        } else {
            self.read(&dir)?;
        }
        self.history.pop();
        let idx = idx.min(self.entries.len().saturating_sub(1));
        self.offset = idx / PAGE * PAGE;
        Ok(Pick::Stay(idx % PAGE + usize::from(self.folder_option())))
    }

    pub fn select(&mut self, row: usize) -> Result<Pick> {
        if self.folder_option() && row == 0 {
            return Ok(Pick::Open(self.here.clone()));
        }
        let row = row - usize::from(self.folder_option());
        if row < PAGE {
            let idx = self.offset + row;
            if let Some(e) = self.entries.get(idx) {
                if !e.folder {
                    return Ok(Pick::Open(e.path.clone()));
                }
                let dir = e.path.clone();
                let from = self.here.clone();
                let roots = from.as_os_str().is_empty().then(|| self.entries.clone());
                self.read(&dir)?;
                if let Some(roots) = roots {
                    self.roots = roots;
                }
                self.history.push((from, idx));
                return Ok(Pick::Stay(usize::from(
                    self.folder_option() && !self.entries.is_empty(),
                )));
            }
        }
        let shown = (self.entries.len() - self.offset).min(PAGE);
        let more = self.offset + PAGE < self.entries.len();
        if row == shown && more {
            self.offset += PAGE;
        } else if self.offset > 0 && row == shown + usize::from(more) {
            self.offset -= PAGE;
        } else {
            return self.back();
        }
        Ok(Pick::Stay(usize::from(self.folder_option())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archive_progress_is_cancellable_and_rejects_size_changes() -> Result<()> {
        use std::cell::RefCell;
        use std::io::Write;
        let mut input = tempfile::tempfile()?;
        let block = vec![7u8; 512 * 1024];
        input.write_all(&block)?;
        let mut out = Vec::new();
        let n = block.len() as u64;
        assert!(read_archive(&mut input, n, &mut out, &|pct| pct == 0).is_err());
        assert_eq!(out.len(), block.len() / 2);
        out.clear();
        let observed = RefCell::new(vec![]);
        let digest = read_archive(&mut input, n, &mut out, &|pct| {
            observed.borrow_mut().push(pct);
            true
        })?;
        assert_eq!(out, block);
        assert_eq!(digest.len(), 64);
        assert_eq!(*observed.borrow(), [0, 50, 100]);
        for wrong in [n - 1, n + 1] {
            assert!(read_archive(&mut input, wrong, std::io::sink(), &|_| true).is_err());
        }
        Ok(())
    }

    #[test]
    fn controller_browser_uses_only_explicitly_selected_paths() -> Result<()> {
        let root = tempfile::tempdir()?;
        for i in 0..10 {
            fs::write(root.path().join(format!("demo {i}.ZIP")), b"a")?;
        }
        fs::write(root.path().join(".hidden.zip"), b"")?;
        fs::write(root.path().join("extra.7z"), b"")?;
        fs::write(root.path().join("save.dat"), b"")?;
        fs::create_dir(root.path().join("sub"))?;
        let mut b = Browser::default();
        b.read(root.path())?;
        assert_eq!(b.entries.len(), 11);
        b = b.with_extensions(&["7z"]);
        b.read(root.path())?;
        assert_eq!(b.entries.len(), 12);
        assert!(matches!(b.select(PAGE)?, Pick::Stay(0)));
        assert!(matches!(b.select(2)?,Pick::Open(p) if p.ends_with("demo 9.ZIP")));
        assert!(matches!(b.select(4)?, Pick::Stay(0)));
        assert!(matches!(b.back()?, Pick::Stay(4)));
        assert!(matches!(b.select(5)?, Pick::Stay(0)));
        assert_eq!(b.rows()[0].0, "demo 0.ZIP");
        b.textures = true;
        b.extra = &[];
        b.read(root.path())?;
        assert_eq!(b.entries.len(), 11);
        assert!(matches!(b.select(0)?,Pick::Open(p) if p==root.path()));
        Ok(())
    }
}
