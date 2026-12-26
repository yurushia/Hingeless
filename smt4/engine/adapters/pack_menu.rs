use mido::mods::browser::{Browser, Pick};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    thread,
};

const PAGE_SIZE: usize = 8;
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Screen {
    Library,
    Source,
    Files,
    Reading,
    Detail,
    Categories,
    Apply,
    Remove,
}
#[derive(Default)]
pub struct Manager {
    pub live: Live,
    // A game may also have a global opt-in, independent of the active pack.
    pub hd_off: bool,
    pub confirmed_hd: bool,
    browser: Browser,
    original: Library,
    draft: Library,
    index: usize,
    offset: usize,
    update: bool,
    stage: Option<Staged>,
    pub picker: Option<super::Picker>,
    job: Option<Job>,
    count: usize,
}

struct Job {
    name: String,
    progress: Arc<AtomicUsize>,
    handle: thread::JoinHandle<std::result::Result<Staged, String>>,
}
impl Drop for Manager {
    fn drop(&mut self) {
        self.cancel();
    }
}
impl Manager {
    fn cancel(&mut self) {
        if let Some(job) = self.job.take() {
            // A read on removable or network storage may still be blocked.
            // Only poll_textures can accept the result. The detached worker
            // owns a leased staging directory and drops it on completion.
            job.progress.store(usize::MAX, Ordering::Relaxed);
        }
    }
    fn reset(&mut self) {
        self.confirmed_hd = false;
        self.picker = None;
        self.browser = Browser::default();
        self.stage = None;
        self.cancel();
        self.update = false;
        self.draft.clone_from(&self.original);
    }
    fn offer_hd(&self) -> bool {
        self.hd_off
            && self
                .draft
                .packs
                .get(self.index)
                .is_some_and(|pack| pack.enabled && pack.selected() > 0)
    }
    fn hd_action(&self) -> usize {
        if self.stage.is_some() {
            3
        } else if self.draft != self.original {
            2
        } else {
            1
        }
    }
    pub fn heading(&self, screen: Screen) -> String {
        use Screen::*;
        match screen {
            Library => t::TEXTURE_PACKS,
            Source if self.update => t::PACK_REPLACE,
            Source => t::PACK_INSTALL,
            Files => t::MOD_BROWSE,
            Reading => t::PACK_PROGRESS,
            Detail => &self.draft.packs[self.index].name,
            Categories => t::PACK_CATEGORIES,
            Apply if self.stage.is_some() && self.update => t::PACK_UPDATE_ASK,
            Apply
                if self.stage.is_some()
                    && (self.hd_off || self.draft.packs[self.index].selected() == 0) =>
            {
                t::PACK_INSTALL_ASK
            }
            Apply if self.stage.is_some() => t::PACK_PROMPT,
            Apply => t::PACK_CHANGE,
            Remove => t::PACK_REMOVE_ASK,
        }
        .into()
    }
    fn changing_pack(&self) -> Option<(&str, &str)> {
        let previous = self.original.packs.iter().find(|p| p.enabled)?;
        let next = self.draft.packs.get(self.index)?;
        (next.enabled && next.name != previous.name).then_some((&previous.name, &next.name))
    }
    pub fn hint(&self, screen: Screen, row: usize) -> &str {
        use Screen::*;
        match screen {
            Library if self.draft.packs.is_empty() => t::PACK_PICK,
            Library => t::PACK_HELP,
            Source => t::PACK_PICK,
            Files => self.browser.hint(),
            Detail | Categories if self.draft.packs[self.index].incomplete_hd() => t::PACK_PARTS,
            Detail | Categories | Apply
                if self.draft.packs[self.index].enabled
                    && self.draft.packs[self.index].selected() == 0 =>
            {
                t::MOD_EMPTY_PACK
            }
            Categories => t::PACK_CATEGORY_HINT,
            Detail if self.changing_pack().is_some() => t::MOD_PACK_SWITCH,
            Detail if row != 2 && self.offer_hd() => t::PACK_HD_OFF,
            Detail if row == 2 => t::PACK_PREWARM_HELP,
            Detail => t::PACK_HELP,
            Apply | Remove => t::RESTARTING_DISCARDS_UNSAVED_PROGRESS,
            Reading => t::READING,
        }
    }
    pub fn summary(&self, screen: Screen) -> Option<(String, String)> {
        if screen == Screen::Reading {
            let job = self.job.as_ref()?;
            return Some((
                job.name.clone(),
                format!("{}  {}", t::PACK_ENTRIES, self.count),
            ));
        }
        if !matches!(
            screen,
            Screen::Detail | Screen::Apply | Screen::Remove | Screen::Categories
        ) {
            return None;
        }
        let pack = &self.draft.packs[self.index];
        if screen == Screen::Apply {
            if let Some((from, to)) = self.changing_pack() {
                return Some((
                    format!(
                        "{}  {from}",
                        if self.hd_off {
                            t::PACK_COUNT
                        } else {
                            t::CURRENT
                        }
                    ),
                    format!("{}  {to}", t::MOD_NEXT),
                ));
            }
        }
        let total: usize = pack.counts.values().sum();
        let size = if pack.bytes >= 1 << 30 {
            format!("{:.2} GiB", pack.bytes as f64 / (1u64 << 30) as f64)
        } else if pack.bytes >= 1 << 20 {
            format!("{:.1} MiB", pack.bytes as f64 / 1048576.)
        } else {
            format!("{} KiB", pack.bytes.div_ceil(1024))
        };
        let live = self.live.counts(pack);
        let right = if screen == Screen::Detail {
            if let Some((keys, n)) = live {
                format!("{} {keys}   {} {n}", t::PACK_INDEXED, t::PACK_LOADED)
            } else if pack.enabled {
                t::MOD_INACTIVE.into()
            } else {
                t::OFF.into()
            }
        } else {
            pack.name.clone()
        };
        let mut left = format!("{} {} / {total}", t::PACK_COUNT, pack.selected());
        left.push_str(&format!("   {size}"));
        Some((left, right))
    }
    pub fn rows(&self, screen: Screen) -> Vec<(String, String)> {
        use Screen::*;
        let row = |s: &str| (s.into(), String::new());
        let on = |b| if b { t::ON } else { t::OFF };
        match screen {
            Library => {
                let mut rows: Vec<_> = self
                    .draft
                    .packs
                    .iter()
                    .skip(self.offset)
                    .take(PAGE_SIZE)
                    .map(|entry| {
                        let status = if !entry.enabled {
                            t::OFF
                        } else if self.live.counts(entry).is_some() {
                            t::MOD_NOW
                        } else {
                            t::MOD_INACTIVE
                        };
                        (entry.name.clone(), status.into())
                    })
                    .collect();
                rows.push(row(t::PACK_INSTALL));
                if self.offset + PAGE_SIZE < self.draft.packs.len() {
                    rows.push(row(t::NEXT_PAGE))
                }
                if self.offset > 0 {
                    rows.push(row(t::PREVIOUS_PAGE))
                }
                rows
            }
            Source => vec![row(t::PACK_ZIP), row(t::PACK_FOLDER), row(t::MOD_BROWSE)],
            Files => self.browser.rows(),
            Reading => vec![row(t::CANCEL)],
            Detail => {
                let pack = &self.draft.packs[self.index];
                let mut v = vec![
                    (
                        if self.hd_off {
                            t::PACK_SELECT
                        } else {
                            t::PACK_ACTIVE
                        }
                        .into(),
                        if self
                            .original
                            .packs
                            .get(self.index)
                            .is_some_and(|p| p.enabled != pack.enabled)
                        {
                            format!("{} > {}", on(!pack.enabled), on(pack.enabled))
                        } else {
                            on(pack.enabled).into()
                        },
                    ),
                    (
                        t::PACK_CATEGORIES.into(),
                        format!(
                            "{} / {}",
                            pack.counts
                                .keys()
                                .filter(|k| !pack.disabled.contains(*k))
                                .count(),
                            pack.counts.len()
                        ),
                    ),
                    (
                        t::PACK_PREWARM.into(),
                        if self
                            .original
                            .packs
                            .get(self.index)
                            .is_some_and(|p| p.prewarm != pack.prewarm)
                        {
                            format!("{} > {}", on(!pack.prewarm), on(pack.prewarm))
                        } else {
                            on(pack.prewarm).into()
                        },
                    ),
                    (
                        if self.offer_hd() && self.draft == self.original {
                            t::PACK_HD_ENABLE
                        } else {
                            t::APPLY_AND_RESTART
                        }
                        .into(),
                        if self.draft != self.original {
                            t::PENDING.into()
                        } else {
                            String::new()
                        },
                    ),
                ];
                if self.stage.is_none() {
                    v.push(row(t::PACK_REPLACE));
                    v.push(row(t::PACK_REMOVE))
                }
                v
            }
            Categories => {
                let pack = &self.draft.packs[self.index];
                let mut rows: Vec<_> = pack
                    .counts
                    .iter()
                    .map(|(k, n)| {
                        (
                            format!("{}   ({n})", k.label()),
                            if let Some(before) = self.original.packs.get(self.index).filter(|p| {
                                p.counts.contains_key(k)
                                    && p.disabled.contains(k) != pack.disabled.contains(k)
                            }) {
                                format!(
                                    "{} > {}",
                                    on(!before.disabled.contains(k)),
                                    on(!pack.disabled.contains(k))
                                )
                            } else {
                                on(!pack.disabled.contains(k)).into()
                            },
                        )
                    })
                    .collect();
                rows.push(row(t::PACK_DEFAULTS));
                rows.push(row(t::BACK));
                rows
            }
            Apply => {
                let mut actions = vec![row(t::GO_BACK)];
                let offer = self.offer_hd();
                if !offer || self.draft != self.original || self.stage.is_some() {
                    actions.push(row(if offer {
                        t::PACK_HD_KEEP
                    } else {
                        t::APPLY_AND_RESTART
                    }));
                }
                if self.stage.is_some() {
                    actions.push(row(t::PACK_CATEGORIES))
                }
                if offer {
                    debug_assert_eq!(actions.len(), self.hd_action());
                    actions.push(row(t::PACK_HD_ENABLE))
                }
                actions
            }
            Remove => vec![row(t::GO_BACK), row(t::PACK_REMOVE_RESTART)],
        }
    }
}

impl Menu {
    fn texture_page(&mut self, page: Screen, row: usize) {
        self.page = Page::Textures(page);
        self.row = row;
        self.touch();
    }
    pub fn open_textures(&mut self) -> bool {
        if !self.can_manage_packs() {
            return false;
        }
        if self.page == Page::Mods && self.mods.changed() {
            self.notice = t::PACK_PENDING.into();
            return false;
        }
        self.ensure_pack_menu();
        self.textures.reset();
        match Library::read(&self.data) {
            Ok(lib) => {
                self.textures.original = lib.clone();
                self.textures.draft = lib;
                self.textures.offset = 0;
                self.notice.clear();
                self.texture_page(Screen::Library, 0);
                true
            }
            Err(e) => {
                self.notice = e.to_string();
                self.touch();
                false
            }
        }
    }
    pub fn accept_texture_drop(&mut self, source: PathBuf) -> bool {
        if !self.can_manage_packs() {
            return false;
        }
        let page = self.page;
        match page {
            Page::Textures(Screen::Library | Screen::Source) => (),
            Page::Main | Page::Mods if self.open_textures() => (),
            _ => return false,
        }
        self.import_textures(source);
        true
    }
    pub fn import_textures(&mut self, source: PathBuf) {
        if !self.can_manage_packs() || self.textures.job.is_some() {
            return;
        }
        let data = self.data.clone();
        let progress = Arc::new(AtomicUsize::new(0));
        let name = source
            .file_name()
            .unwrap_or_else(|| source.as_os_str())
            .to_string_lossy()
            .into_owned();
        let signal = Arc::clone(&progress);
        let handle = thread::spawn(move || {
            textures::stage(&data, &source, |n| {
                signal.fetch_max(n, Ordering::Relaxed) != usize::MAX
            })
            .map_err(|e| e.to_string())
        });
        self.notice.clear();
        self.textures.count = 0;
        self.textures.job = Some(Job {
            name,
            progress,
            handle,
        });
        self.texture_page(Screen::Reading, 0);
    }
    pub fn poll_textures(&mut self) {
        let tx = &mut self.textures;
        let Some(job) = tx.job.as_ref() else { return };
        if !job.handle.is_finished() {
            let count = job.progress.load(Ordering::Relaxed);
            if count != tx.count {
                tx.count = count;
                self.touch()
            }
            return;
        }
        let job = tx.job.take().unwrap();
        match job
            .handle
            .join()
            .unwrap_or_else(|_| Err("Texture reader stopped".into()))
        {
            Err(e) => {
                self.texture_page(Screen::Source, 0);
                log::warn!("Texture import: {e}");
                self.notice = if e.starts_with("No compatible") {
                    t::PACK_NO_FILES.into()
                } else if e.starts_with("Missing texture pack parts") {
                    t::PACK_PARTS.into()
                } else if e.contains("different game ID") {
                    t::PACK_BAD_ID.into()
                } else {
                    format!("{}: {e}", t::PACK_ERROR)
                };
            }
            Ok(stage) => {
                let existing = tx.draft.existing(&stage.entry);
                if tx.update && existing.is_some_and(|i| i != tx.index) {
                    self.texture_page(Screen::Source, 0);
                    self.notice = t::PACK_EXISTING.into();
                    return;
                }
                let replace = if tx.update { Some(tx.index) } else { existing };
                tx.update = replace.is_some();
                tx.index = tx.draft.add(stage.entry.clone(), replace);
                tx.stage = Some(stage);
                self.texture_page(Screen::Apply, 0);
            }
        }
    }
    pub fn close_textures(&mut self) {
        self.textures.reset();
    }
    fn texture_back(&mut self, s: Screen) {
        use Screen::*;
        let tx = &mut self.textures;
        match s {
            Library => {
                tx.reset();
                self.page = Page::Mods;
                self.row = self.pack_row();
            }
            Reading => {
                tx.reset();
                self.texture_page(Library, 0)
            }
            Files => self.texture_page(Source, 2),
            Source if tx.update => {
                tx.update = false;
                self.texture_page(Detail, 4)
            }
            Source | Detail => {
                let i = tx.index.min(tx.original.packs.len().saturating_sub(1));
                tx.reset();
                tx.offset = i / PAGE_SIZE * PAGE_SIZE;
                self.texture_page(Library, i % PAGE_SIZE)
            }
            Categories if tx.stage.is_some() => self.texture_page(Apply, 2),
            Categories => self.texture_page(Detail, 1),
            Remove => self.texture_page(Detail, 5),
            Apply if tx.stage.is_some() => {
                tx.reset();
                self.texture_page(Library, 0)
            }
            Apply => self.texture_page(Detail, 3),
        }
    }
    pub(super) fn texture_action(&mut self, s: Screen, d: Direction) -> bool {
        use Direction::*;
        use Screen::*;
        if !self.can_manage_packs() {
            return false;
        }
        let row = self.row;
        if s == Files {
            let result = if d == Back {
                self.textures.browser.back()
            } else if d == Accept {
                self.textures.browser.select(row)
            } else {
                return false;
            };
            match result {
                Ok(Pick::Stay(i)) => self.row = i,
                Ok(Pick::Open(path)) => self.import_textures(path),
                Ok(Pick::Exit) => self.texture_back(s),
                Err(e) => self.notice = e.to_string(),
            }
            return false;
        }
        if d == Back {
            self.texture_back(s);
            return false;
        }
        let tx = &mut self.textures;
        let i = tx.index;
        match s {
            Library if d == Accept => {
                let shown = (tx.draft.packs.len() - tx.offset).min(PAGE_SIZE);
                if row < shown {
                    tx.index = tx.offset + row;
                    self.texture_page(Detail, 0)
                } else if row == shown {
                    tx.update = false;
                    self.texture_page(Source, 0)
                } else {
                    if row == shown + 1 && tx.offset + PAGE_SIZE < tx.draft.packs.len() {
                        tx.offset += PAGE_SIZE;
                    } else {
                        tx.offset = tx.offset.saturating_sub(PAGE_SIZE)
                    }
                    self.row = 0;
                }
            }
            Source if d == Accept && row == 2 => match Browser::open(&self.data, true) {
                Ok(browser) => {
                    tx.browser = browser;
                    self.texture_page(Files, 0);
                }
                Err(e) => self.notice = e.to_string(),
            },
            Source if d == Accept => {
                tx.picker = Some(if row == 0 {
                    super::Picker::Textures
                } else {
                    super::Picker::Folder
                })
            }
            Reading if d == Accept => self.texture_back(s),
            Detail => match row {
                0 => {
                    if tx.draft.packs[i].enabled {
                        tx.draft.packs[i].enabled = false
                    } else {
                        tx.draft.activate(i)
                    }
                }
                1 if d == Accept => self.texture_page(Categories, 0),
                2 => tx.draft.packs[i].prewarm ^= true,
                3 if d == Accept && (tx.original != tx.draft || tx.offer_hd()) => {
                    self.texture_page(Apply, 0)
                }
                4 if d == Accept => {
                    if tx.original != tx.draft {
                        self.notice = t::PACK_PENDING.into();
                    } else {
                        tx.update = true;
                        self.texture_page(Source, 0)
                    }
                }
                5 if d == Accept => self.texture_page(Remove, 0),
                _ => (),
            },
            Categories => {
                let pack = &mut tx.draft.packs[i];
                if let Some(&category) = pack.counts.keys().nth(row) {
                    if !pack.disabled.remove(&category) {
                        pack.disabled.insert(category);
                    }
                } else if d == Accept {
                    if row == pack.counts.len() {
                        pack.recommended()
                    } else {
                        self.texture_back(s)
                    }
                }
            }
            Apply if d == Accept && row == 2 && tx.stage.is_some() => {
                self.texture_page(Categories, 0)
            }
            Apply | Remove if d == Accept => {
                if row == 0 {
                    self.texture_back(s);
                    return false;
                }

                tx.confirmed_hd = s == Apply && tx.offer_hd() && row == tx.hd_action();
                if s == Remove {
                    tx.draft = tx.original.clone();
                    tx.draft.packs.remove(i);
                }
                let mut batch = mido::mods::transaction::Batch::new(&self.data);
                let result = tx
                    .draft
                    .publish(&self.data, &tx.original, tx.stage.take(), &mut batch)
                    .and_then(|_| self.finish_packs(batch));
                if let Err(e) = result {
                    self.textures.reset();
                    self.texture_page(Library, 0);
                    self.notice = e.to_string();
                    return false;
                }
                return true;
            }
            _ => (),
        }
        false
    }
}

#[cfg(test)]
mod import_progress_tests {
    use super::*;

    #[test]
    fn cancellation_does_not_wait_for_the_storage_device() {
        let (release, blocked) = std::sync::mpsc::channel();
        let (done, result) = std::sync::mpsc::channel();
        let progress = Arc::new(AtomicUsize::new(12));
        let signal = progress.clone();
        let handle = thread::spawn(move || {
            let released = blocked
                .recv_timeout(std::time::Duration::from_secs(5))
                .is_ok();
            done.send(released && signal.load(Ordering::Relaxed) == usize::MAX)
                .unwrap();
            Err("Cancelled".into())
        });
        let mut manager = Manager::default();
        manager.job = Some(Job {
            name: "test.zip".into(),
            progress,
            handle,
        });
        manager.count = 12;
        assert_eq!(
            manager.summary(Screen::Reading),
            Some(("test.zip".into(), format!("{}  12", t::PACK_ENTRIES)))
        );
        assert_eq!(
            manager.rows(Screen::Reading),
            vec![(t::CANCEL.into(), String::new())]
        );
        manager.cancel();
        assert!(manager.job.is_none());
        release.send(()).unwrap();
        assert!(result
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap());
    }
}
