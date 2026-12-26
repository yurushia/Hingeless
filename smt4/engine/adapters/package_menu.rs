// The two games handle presentation, cancel and confirm bindings. This
// state machine owns the ordered set of edits until an explicit restart.
use crate::i18n as label;
use mido::mods::browser::{Browser, Pick};
use std::sync::{
    atomic::{AtomicU8, Ordering},
    mpsc, Arc, Mutex,
};

enum Inspected {
    Package(Manifest, Source),
    Other(PathBuf),
    Extra(Extra),
}

type ReadResult = std::result::Result<Inspected, String>;
#[derive(Clone)]
struct Reader {
    name: String,
    receiver: Arc<Mutex<mpsc::Receiver<ReadResult>>>,
    progress: Arc<AtomicU8>,
    shown: u8,
}

#[derive(Clone)]
enum Source {
    Zip(PathBuf, String),
    Included(String),
}

impl Source {
    fn open(&self) -> Result<fs::File> {
        match self {
            Self::Zip(path, _) => Ok(fs::File::open(path)?),
            Self::Included(name) => bundled::bundled(name),
        }
    }

    fn matches(&self, digest: &str) -> bool {
        match self {
            Self::Zip(_, expected) => digest == expected,
            Self::Included(_) => true,
        }
    }
}

#[derive(Clone)]
struct Edit {
    id: String,
    file: Option<Source>,
    version: String,
}

#[derive(Clone, Default)]
enum Panel {
    #[default]
    List,
    Manage,
    Files(Browser),
    Reading(Reader),
    Included,
    Remove(usize),
    Order {
        offset: usize,
        from: Option<usize>,
    },
    Review(Edit),
}

pub enum PackageAction {
    Focus(usize),
    Back,
    Apply,
    Picker,
    Other(PathBuf),
    Extra(Extra),
}

impl Selection {
    fn original_ids(&self) -> Vec<&str> {
        self.packages
            .iter()
            .map(String::as_str)
            .chain(
                self.edits
                    .iter()
                    .filter(|e| !self.packages.contains(&e.id))
                    .map(|e| e.id.as_str()),
            )
            .collect()
    }

    // The manually maintained profile is always first. Leave both the
    // loaded catalog and the on-disk comparison key intact until Apply.
    fn manual_count(&self) -> usize {
        self.packages.len() - self.catalog.packages.len()
    }

    fn sort_managed<T>(&self, records: &mut [T], id: impl Fn(&T) -> &str) {
        if !self.order.is_empty() {
            let ranks: BTreeMap<_, _> = self
                .order
                .iter()
                .enumerate()
                .map(|(i, id)| (id.as_str(), i))
                .collect();
            // Keep subsequent additions at the end, in installation order.
            records.sort_by_key(|p| ranks.get(id(p)).copied().unwrap_or(usize::MAX));
        }
    }

    fn ids(&self) -> Vec<&str> {
        let mut ids = self.original_ids();
        self.sort_managed(&mut ids[self.manual_count()..], |id| *id);
        ids
    }

    fn removing(&self, id: &str) -> bool {
        self.edits.iter().any(|e| e.file.is_none() && e.id == id)
    }

    fn movable(&self) -> Vec<&str> {
        self.ids()
            .into_iter()
            .skip(self.manual_count())
            .filter(|id| !self.removing(id))
            .collect()
    }

    fn normalize_order(&mut self) {
        if !self.order.is_empty() && self.ids() == self.original_ids() {
            self.order.clear();
        }
    }

    fn order_command(
        &mut self,
        offset: usize,
        from: Option<usize>,
        row: usize,
        back: bool,
    ) -> usize {
        if back {
            if let Some(i) = from {
                self.panel = Panel::Order {
                    offset: i / PAGE * PAGE,
                    from: None,
                };
                return i % PAGE;
            }
            self.panel = Panel::Manage;
            return self
                .rows()
                .iter()
                .position(|r| r.0 == label::MOD_ORDER)
                .unwrap_or(0);
        }
        let ids = self.movable();
        let pos = offset + row;
        if row >= PAGE || pos >= ids.len() {
            let offset = if row == PAGE && offset + PAGE < ids.len() {
                offset + PAGE
            } else {
                offset.saturating_sub(PAGE)
            };
            self.panel = Panel::Order { offset, from };
            return 0;
        }
        let Some(i) = from else {
            self.panel = Panel::Order {
                offset,
                from: Some(pos),
            };
            return row;
        };
        let mut moved = ids;
        let id = moved.remove(i);
        moved.insert(pos, id);
        // Keep pending removals in their original slots so undoing a
        // removal does not silently move it below a dependent package.
        let row = self
            .ids()
            .into_iter()
            .enumerate()
            .skip(self.manual_count())
            .filter(|(_, name)| !self.removing(name))
            .nth(pos)
            .unwrap()
            .0;
        let mut visible = moved.into_iter();
        self.order = self
            .ids()
            .into_iter()
            .skip(self.manual_count())
            .map(|old| {
                if self.removing(old) {
                    old
                } else {
                    visible.next().unwrap()
                }
                .to_owned()
            })
            .collect();
        self.normalize_order();
        self.panel = Panel::List;
        self.offset = row / PAGE * PAGE;
        row % PAGE + 1
    }

    pub fn in_list(&self) -> bool {
        matches!(self.panel, Panel::List)
    }

    pub fn manage(&mut self) {
        if self.managed {
            self.panel = Panel::Manage;
        }
    }

    pub fn title(&self) -> &'static str {
        match self.panel {
            Panel::List => label::IV_MOD_PACKAGES,
            Panel::Manage => label::MOD_MANAGE,
            Panel::Files(_) => label::MOD_BROWSE,
            Panel::Reading(_) => label::READING,
            Panel::Included => label::MOD_EXAMPLES,
            Panel::Remove(_) => label::MOD_DELETE,
            Panel::Order { .. } => label::MOD_ORDER,
            Panel::Review(ref e) if e.file.is_none() => label::MOD_DELETE,
            Panel::Review(_) => label::MOD_REVIEW,
        }
    }

    pub fn hint(&self, row: usize) -> &str {
        match &self.panel {
            Panel::Files(browser) => browser.hint(),
            Panel::Reading(_) => label::READING,
            Panel::Included => label::MOD_BUILTIN_HINT,
            Panel::Review(e) if e.file.is_none() => label::MOD_REMOVE_HINT,
            Panel::Remove(_) => label::MOD_REMOVE_HINT,
            Panel::Order { from: Some(_), .. } => label::MOD_ORDER_TO,
            Panel::Order { .. } => label::MOD_ORDER_PICK,
            Panel::Manage
                if self
                    .rows()
                    .get(row)
                    .is_some_and(|r| r.0 == label::MOD_ORDER) =>
            {
                label::MOD_ORDER_PICK
            }
            Panel::Manage | Panel::Review(_) => label::MOD_AUTOMATIC,
            Panel::List
                if row > 0
                    && row <= PAGE
                    && self.ids().get(self.offset + row - 1).is_some_and(|id| {
                        !self.original.disabled.contains(*id)
                            && self.versions.contains_key(*id)
                            && self.loaded.as_ref().is_some_and(|s| !s.contains(*id))
                    }) =>
            {
                label::MOD_SKIPPED_LOCALE
            }
            Panel::List if self.changed() => label::MOD_PENDING_HINT,
            Panel::List if self.packages.is_empty() && self.managed => label::MOD_AUTOMATIC,
            Panel::List => label::IV_TURN_PACKAGES_ON_OR_OFF,
        }
    }

    pub fn retry_hint(&self, notice: &str) -> Option<&'static str> {
        if !self.changed() || notice.is_empty() {
            return None;
        }
        Some(if notice.starts_with(label::MOD_CONFLICT) {
            label::MOD_DISABLE_ONE
        } else if notice.starts_with(label::MOD_DEPENDENCY) {
            label::MOD_CHECK_ORDER
        } else if notice.starts_with(label::MOD_INSTALL_DEP) {
            label::IV_INSTALL_MOD
        } else if notice.starts_with(label::MOD_ENABLE_DEP) {
            label::MOD_ENABLE_DEP
        } else if notice.starts_with(label::MOD_LOCALE_DEP) {
            label::LANGUAGES
        } else if notice.starts_with(label::MOD_SELF_DEP) {
            label::MOD_MANAGE
        } else {
            label::PENDING
        })
    }

    pub fn review(&self) -> Option<(String, String)> {
        if let Panel::Reading(job) = &self.panel {
            return Some((
                job.name.clone(),
                format!("{}  {}%", label::READING, job.shown),
            ));
        }
        let Panel::Review(e) = &self.panel else {
            return None;
        };
        let old = self.versions.get(&e.id);
        let version = match (&e.file, old) {
            (None, _) => format!("{}  {}", e.version, label::PACK_REMOVE),
            (_, Some(before)) => format!("{before} > {}", e.version),
            _ => format!("{}  {}", label::MOD_NEW, e.version),
        };
        Some((e.id.clone(), version))
    }

    fn examples(&self) -> Vec<&'static str> {
        ["training", "payout", "wardrobe"]
            .into_iter()
            .filter(|id| example_manifest(id).is_ok() && !self.ids().contains(id))
            .collect()
    }

    fn label(&self, id: &str) -> (String, String) {
        let after = self.staged.disabled.contains(id);
        let original = self.original.disabled.contains(id);
        let before = if original {
            label::OFF
        } else if self.failure.is_some() || self.loaded.as_ref().is_some_and(|s| !s.contains(id)) {
            label::SKIPPED
        } else {
            if self.loaded.is_some() {
                label::MOD_NOW
            } else {
                label::ON
            }
        };
        let edit = self.edits.iter().find(|e| e.id == id);
        let version = edit.map(|e| &e.version).or_else(|| self.versions.get(id));
        let title = match (self.versions.get(id), version) {
            (Some(old), Some(new)) if old != new => format!("{id}  {old} > {new}"),
            (_, Some(v)) => format!("{id}  {v}"),
            _ => id.to_owned(),
        };
        let value = if let Some(edit) = edit {
            if edit.file.is_none() {
                label::PACK_REMOVE.into()
            } else if after {
                format!("{} > {}", label::PENDING, label::OFF)
            } else if self.packages.iter().any(|s| s == id) {
                label::MOD_UPDATE.into()
            } else {
                label::MOD_NEW.into()
            }
        } else if original != after {
            format!("{before} > {}", if after { label::OFF } else { label::ON })
        } else {
            before.into()
        };
        (title, value)
    }

    fn pages(rows: &mut Vec<(String, String)>, offset: usize, count: usize) {
        if offset + PAGE < count {
            rows.push((label::NEXT_PAGE.into(), String::new()));
        }
        if offset > 0 {
            rows.push((label::PREVIOUS_PAGE.into(), String::new()));
        }
    }

    pub fn rows(&self) -> Vec<(String, String)> {
        let row = |s: &str| (s.into(), String::new());
        match &self.panel {
            Panel::List => {
                let ids = self.ids();
                let mut rows = vec![];
                if !ids.is_empty() || !self.managed {
                    rows.push((
                        label::APPLY_AND_RESTART.into(),
                        if self.changed() {
                            label::PENDING.into()
                        } else {
                            String::new()
                        },
                    ));
                    rows.extend(
                        ids.iter()
                            .skip(self.offset)
                            .take(PAGE)
                            .map(|id| self.label(id)),
                    );
                    Self::pages(&mut rows, self.offset, ids.len());
                }
                if self.managed {
                    rows.push(row(if ids.is_empty() {
                        label::IV_INSTALL_MOD
                    } else {
                        label::MOD_MANAGE
                    }));
                }
                rows
            }
            Panel::Manage => {
                let mut rows = vec![row(label::MOD_BROWSE), row(label::PACK_ZIP)];
                if !self.examples().is_empty() {
                    rows.push(row(label::MOD_EXAMPLES));
                }
                if !self.catalog.packages.is_empty() {
                    rows.push(row(label::MOD_DELETE));
                }
                if !self.edits.is_empty() {
                    rows.push(row(label::MOD_UNDO));
                }
                if self.movable().len() >= 2 {
                    rows.push(row(label::MOD_ORDER));
                }
                if !self.order.is_empty() {
                    rows.push(row(label::MOD_ORDER_RESET));
                }
                rows.push(row(label::GO_BACK));
                rows
            }
            Panel::Included => {
                let mut rows: Vec<_> = self.examples().into_iter().map(row).collect();
                rows.push(row(label::GO_BACK));
                rows
            }
            Panel::Files(browser) => browser.rows(),
            Panel::Reading(_) => vec![row(label::CANCEL)],
            Panel::Order { offset, from } => {
                let ids = self.movable();
                let mut rows = ids
                    .iter()
                    .enumerate()
                    .skip(*offset)
                    .take(PAGE)
                    .map(|(i, id)| {
                        (
                            format!("{}.  {id}", i + 1),
                            if *from == Some(i) {
                                label::MOVE.into()
                            } else {
                                String::new()
                            },
                        )
                    })
                    .collect::<Vec<_>>();
                Self::pages(&mut rows, *offset, ids.len());
                rows.push(row(label::GO_BACK));
                rows
            }
            Panel::Remove(offset) => {
                let mut rows = self
                    .catalog
                    .packages
                    .iter()
                    .skip(*offset)
                    .take(PAGE)
                    .map(|p| (p.id.clone(), p.version.clone()))
                    .collect::<Vec<_>>();
                Self::pages(&mut rows, *offset, self.catalog.packages.len());
                rows.push(row(label::GO_BACK));
                rows
            }
            Panel::Review(e) => {
                let action = if e.file.is_none() {
                    label::PACK_REMOVE
                } else if self.packages.contains(&e.id) {
                    label::MOD_UPDATE
                } else {
                    label::MOD_ADD
                };
                vec![row(label::GO_BACK), (action.into(), e.id.clone())]
            }
        }
    }

    fn toggle(&mut self, row: usize) -> usize {
        if row == 0 {
            return 0;
        }
        let ids = self.ids();
        if let Some(id) = ids.get(self.offset + row - 1).filter(|_| row <= PAGE) {
            let id = (*id).to_owned();
            if self.edits.iter().any(|e| e.id == id && e.file.is_none()) {
                self.edits.retain(|e| e.id != id);
                self.restore_choice(&id);
            } else if !self.staged.disabled.remove(&id) {
                self.staged.disabled.insert(id);
            }
            return row;
        }
        if row == PAGE + 1 && self.offset + PAGE < ids.len() {
            self.offset += PAGE;
        } else {
            self.offset = self.offset.saturating_sub(PAGE);
        }
        1
    }

    fn restore_choice(&mut self, id: &str) {
        if self.original.disabled.contains(id) {
            self.staged.disabled.insert(id.into());
        } else {
            self.staged.disabled.remove(id);
        }
    }

    fn preview(&mut self, manifest: Manifest, file: Source) -> Result<PackageAction> {
        install::check_manifest(&manifest)?;
        if !self.managed
            || (self.packages.contains(&manifest.id)
                && !self.catalog.packages.iter().any(|p| p.id == manifest.id))
        {
            return Err(format!("{} is managed by profile.toml", manifest.id).into());
        }
        self.panel = Panel::Review(Edit {
            id: manifest.id,
            version: manifest.version,
            file: Some(file),
        });
        Ok(PackageAction::Focus(0))
    }

    // Keep the SDL loop live while inspecting large or remote archives. A
    // cancelled read owns no profile state and can never replace a later job.
    pub fn import_file(&mut self, data: &Path, path: PathBuf) -> Result<PackageAction> {
        let data = data.to_owned();
        let (sender, receiver) = mpsc::channel();
        let reader = Reader {
            name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            receiver: Arc::new(Mutex::new(receiver)),
            progress: Arc::new(AtomicU8::new(0)),
            shown: 0,
        };
        let weak = Arc::downgrade(&reader.progress);
        std::thread::Builder::new()
            .name("mod-reader".into())
            .spawn(move || {
                let result = Self::inspect(&data, path, &|percent| {
                    let Some(progress) = weak.upgrade() else {
                        return false;
                    };
                    progress.store(percent, Ordering::Relaxed);
                    true
                })
                .map_err(|e| e.to_string());
                let _ = sender.send(result);
            })?;
        self.panel = Panel::Reading(reader);
        Ok(PackageAction::Focus(0))
    }

    pub fn poll_file(&mut self) -> Option<Result<PackageAction>> {
        let Panel::Reading(job) = &mut self.panel else {
            return None;
        };
        let result = job.receiver.lock().unwrap().try_recv();
        if matches!(result, Err(mpsc::TryRecvError::Empty)) {
            let percent = job.progress.load(Ordering::Relaxed);
            if job.shown != percent {
                job.shown = percent;
                return Some(Ok(PackageAction::Focus(0)));
            }
            return None;
        }
        self.panel = Panel::Manage;
        Some(match result {
            Ok(Ok(Inspected::Package(manifest, file))) => self.preview(manifest, file),
            Ok(Ok(Inspected::Other(path))) => Ok(PackageAction::Other(path)),
            Ok(Ok(Inspected::Extra(extra))) => Ok(PackageAction::Extra(extra)),
            Ok(Err(reason)) => Err(reason.into()),
            Err(_) => Err("Mod reader stopped".into()),
        })
    }

    fn inspect(data: &Path, path: PathBuf, progress: &dyn Fn(u8) -> bool) -> Result<Inspected> {
        use std::io::Read;
        if path.is_dir() {
            return Ok(Inspected::Other(path));
        }
        let mut file = fs::File::open(&path)?;
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err("Choose a local file".into());
        }
        let other = |file| -> Result<Inspected> {
            Ok(match inspect_extra(data, &path, file, progress)? {
                Some(extra) => Inspected::Extra(extra),
                None => Inspected::Other(path.clone()),
            })
        };
        if !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("zip"))
        {
            return other(file);
        }
        let manifest = {
            let mut zip = zip::ZipArchive::new(&mut file)?;
            let mut indices = zip.file_names().enumerate().filter_map(|(index, n)| {
                (n.ok()?.rsplit('/').next() == Some("mod.toml")).then_some(index)
            });
            let Some(index) = indices.next() else {
                drop(indices);
                let translation = install::translation_layout(&zip);
                drop(zip);
                if translation {
                    if meta.len() > 512 << 20 {
                        return Err("Expected a mod ZIP up to 512 MiB".into());
                    }
                    let digest = mido::mods::browser::read_archive(
                        &mut file,
                        meta.len(),
                        std::io::sink(),
                        progress,
                    )?;
                    if let Some(t) = install::translation(&digest) {
                        let manifest = toml::from_str(&t.manifest())?;
                        return Ok(Inspected::Package(manifest, Source::Zip(path, digest)));
                    }
                    return Err(install::UNKNOWN_BUILD.into());
                }
                return other(file);
            };
            if indices.next().is_some() {
                return Err("Use one mod per ZIP".into());
            }
            drop(indices);
            let mut entry = zip.by_index(index)?;
            let mut text = String::new();
            (&mut entry)
                .take(1024 * 1024 + 1)
                .read_to_string(&mut text)?;
            if text.len() > 1024 * 1024 {
                return Err("Mod manifest exceeds 1 MiB".into());
            }
            toml::from_str::<Manifest>(&text)?
        };
        if meta.len() > 512 << 20 {
            return Err("Expected a mod ZIP up to 512 MiB".into());
        }
        let digest =
            mido::mods::browser::read_archive(&mut file, meta.len(), std::io::sink(), progress)?;
        Ok(Inspected::Package(manifest, Source::Zip(path, digest)))
    }

    fn stage_edit(&mut self, edit: Edit) {
        if let Some(old) = self.edits.iter_mut().find(|e| e.id == edit.id) {
            if old.file.is_none() || edit.file.is_none() {
                self.staged.disabled.remove(&edit.id);
            }
            *old = edit;
        } else {
            if edit.file.is_none() || !self.packages.contains(&edit.id) {
                self.staged.disabled.remove(&edit.id);
            }
            self.edits.push(edit);
        }
        self.offset = 0;
        self.panel = Panel::List;
    }

    pub fn command(
        &mut self,
        data: &Path,
        row: usize,
        back: bool,
        accept: bool,
    ) -> Result<PackageAction> {
        use PackageAction::*;
        if !back && !accept {
            return Ok(Focus(
                if self.in_list()
                    && row > 0
                    && row <= PAGE
                    && self.ids().get(self.offset + row - 1).is_some()
                {
                    self.toggle(row)
                } else {
                    row
                },
            ));
        }
        let rows = self.rows();
        if !back && row >= rows.len() {
            return Ok(Focus(0));
        }
        let label = if back {
            label::GO_BACK
        } else {
            rows[row].0.as_str()
        };
        let mut focus = 0;
        match &mut self.panel {
            Panel::List if back => return Ok(Back),
            Panel::List if self.managed && row + 1 == rows.len() => self.manage(),
            Panel::List if row == 0 => {
                if self.changed() || (self.editable() && self.failure.is_some()) {
                    return Ok(Apply);
                }
            }
            Panel::List => focus = self.toggle(row),
            Panel::Manage => match label {
                label::MOD_BROWSE => {
                    self.panel =
                        Panel::Files(Browser::open(data, false)?.with_extensions(EXTRA_EXTENSIONS))
                }
                label::PACK_ZIP => return Ok(Picker),
                label::MOD_EXAMPLES => self.panel = Panel::Included,
                label::MOD_DELETE => self.panel = Panel::Remove(0),
                label::MOD_ORDER => {
                    self.panel = Panel::Order {
                        offset: 0,
                        from: None,
                    }
                }
                label::MOD_ORDER_RESET => {
                    self.order.clear();
                    self.panel = Panel::List;
                    self.offset = 0;
                }
                label::MOD_UNDO => {
                    if let Some(edit) = self.edits.pop() {
                        self.restore_choice(&edit.id);
                        if !self.packages.contains(&edit.id) {
                            self.order.retain(|id| id != &edit.id);
                            self.normalize_order();
                        }
                    }
                    self.panel = Panel::List;
                    self.offset = 0;
                }
                _ => {
                    self.panel = Panel::List;
                    focus = self.rows().len() - 1;
                }
            },
            Panel::Files(browser) => {
                match if back {
                    browser.back()?
                } else {
                    browser.select(row)?
                } {
                    Pick::Stay(i) => focus = i,
                    Pick::Exit => self.panel = Panel::Manage,
                    Pick::Open(path) => return self.import_file(data, path),
                }
            }
            Panel::Included if label != label::GO_BACK => {
                let manifest = toml::from_str(example_manifest(label)?)?;
                return self.preview(manifest, Source::Included(label.into()));
            }
            Panel::Order { offset, from } => {
                let (offset, from) = (*offset, *from);
                focus = self.order_command(offset, from, row, back || row + 1 == rows.len());
            }
            Panel::Remove(offset) if !back && row + 1 < rows.len() => {
                if row < PAGE && *offset + row < self.catalog.packages.len() {
                    let p = &self.catalog.packages[*offset + row];
                    self.panel = Panel::Review(Edit {
                        id: p.id.clone(),
                        version: p.version.clone(),
                        file: None,
                    });
                } else if label == label::NEXT_PAGE {
                    *offset += PAGE;
                } else {
                    *offset = offset.saturating_sub(PAGE);
                }
            }
            Panel::Review(edit) if !back && row == 1 => {
                let edit = edit.clone();
                self.stage_edit(edit);
            }
            Panel::Included | Panel::Reading(_) | Panel::Remove(_) | Panel::Review(_) => {
                self.panel = Panel::Manage
            }
        }
        Ok(Focus(focus))
    }
}
