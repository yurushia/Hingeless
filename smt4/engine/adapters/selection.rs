//! Persistent player choices live in the save profile, never beside
//! third-party manifests. A different ordered package list gets a fresh key.
use super::*;
use std::io::Write;
const PAGE: usize = 7;
include!("package_menu.rs");

#[derive(serde::Serialize, Deserialize, Clone, Default)]
#[serde(deny_unknown_fields)]
struct Choices {
    disabled: BTreeSet<String>,
}
#[derive(serde::Serialize, Clone, Debug, PartialEq)]
pub struct Listed {
    pub id: String,
    pub version: String,
    pub on: bool,
    /// False for packages the player keeps in profile.toml by hand.
    pub installed: bool,
}
#[derive(Clone, Default)]
pub struct Selection {
    file: PathBuf,
    packages: Vec<String>,
    catalog: install::Catalog,
    managed: bool,
    panel: Panel,
    edits: Vec<Edit>,
    order: Vec<String>,
    loaded: Option<BTreeSet<String>>,
    versions: BTreeMap<String, String>,
    original: Choices,
    staged: Choices,
    offset: usize,
    failure: Option<String>,
}
impl Selection {
    pub(super) fn read(
        data: &Path,
        source: &Path,
        ids: &[String],
        catalog: &install::Catalog,
    ) -> Result<Self> {
        let mut hash = Sha256::new();
        if source.exists() {
            hash.update(source.canonicalize()?.as_os_str().as_encoded_bytes());
        } else {
            // Preserve the identity of mods installed before the shared core.
            hash.update(b"dagda-installed-v1");
        }
        hash.update([0]);
        hash.update(serde_json::to_vec(ids)?);
        let file = data
            .join("mod-profiles")
            .join(format!("{:x}.toml", hash.finalize()));
        let original: Choices = match fs::read_to_string(&file) {
            Ok(text) => toml::from_str(&text)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Choices::default(),
            Err(e) => return Err(e.into()),
        };
        Ok(Self {
            file,
            packages: ids
                .iter()
                .cloned()
                .chain(catalog.packages.iter().map(|p| p.id.clone()))
                .collect(),
            managed: source == data.join("profile.toml"),
            catalog: catalog.clone(),
            panel: Panel::default(),
            edits: vec![],
            order: vec![],
            loaded: None,
            versions: catalog
                .packages
                .iter()
                .map(|p| (p.id.clone(), p.version.clone()))
                .collect(),
            staged: original.clone(),
            original,
            offset: 0,
            failure: None,
        })
    }
    pub fn reload(data: &Path, source: &Path) -> Result<Self> {
        let packages = if source.exists() {
            toml::from_str::<Profile>(&fs::read_to_string(source)?)?.packages
        } else {
            vec![]
        };
        let installed = if source == data.join("profile.toml") {
            install::Catalog::read(data)?
        } else {
            Default::default()
        };
        Self::read(data, source, &packages, &installed)
    }
    pub(super) fn recover(data: &Path, source: &Path, error: String) -> Self {
        let mut result = Self::reload(data, source).unwrap_or_default();
        result.failure = Some(error);
        result
    }
    pub(super) fn external(&mut self) {
        self.managed = false;
    }
    pub(super) fn version(&mut self, id: &str, value: &str) {
        self.versions.insert(id.to_owned(), value.to_owned());
    }
    pub(super) fn set_loaded(&mut self, active: &BTreeSet<String>) {
        self.loaded = Some(active.clone());
    }
    pub(super) fn loaded_versions(&self) -> BTreeMap<&str, &str> {
        self.loaded
            .iter()
            .flatten()
            .filter_map(|id| {
                self.versions
                    .get(id)
                    .map(|version| (id.as_str(), version.as_str()))
            })
            .collect()
    }
    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }
    pub fn editable(&self) -> bool {
        !self.packages.is_empty() || !self.edits.is_empty()
    }
    pub fn changed(&self) -> bool {
        !self.order.is_empty()
            || !self.edits.is_empty()
            || self.original.disabled != self.staged.disabled
    }
    pub fn summary(&self) -> String {
        if self.failure.is_some() {
            return crate::i18n::SKIPPED.into();
        }
        let count = self.packages.len();
        if count == 0 {
            return crate::i18n::NO_PACKAGES.into();
        }
        let enabled = self
            .packages
            .iter()
            .filter(|id| {
                self.loaded.as_ref().map_or_else(
                    || !self.original.disabled.contains(*id),
                    |active| active.contains(*id),
                )
            })
            .count();
        format!("{enabled} / {count}")
    }
    pub fn reset(&mut self) {
        self.offset = 0;
        self.staged = self.original.clone();
        self.edits.clear();
        self.order.clear();
        self.panel = Panel::List;
    }
    /// The next four serve hosts with a menu of their own, such as Android.
    #[allow(dead_code)]
    pub fn listed(&self) -> Vec<Listed> {
        self.ids()
            .into_iter()
            .map(|id| Listed {
                id: id.to_owned(),
                version: self.versions.get(id).cloned().unwrap_or_default(),
                on: !self.staged.disabled.contains(id),
                installed: self.catalog.packages.iter().any(|p| p.id == id),
            })
            .collect()
    }
    #[allow(dead_code)]
    pub fn set(&mut self, id: &str, on: bool) -> Result<()> {
        if !self.contains(id) {
            return Err(format!("{id} is no longer installed").into());
        }
        if on {
            self.staged.disabled.remove(id);
        } else {
            self.staged.disabled.insert(id.to_owned());
        }
        Ok(())
    }
    #[allow(dead_code)]
    pub fn uninstall(&mut self, id: &str) -> Result<()> {
        let package = self.catalog.packages.iter().find(|p| p.id == id);
        let package = package.ok_or_else(|| format!("{id} is no longer installed"))?;
        self.stage_edit(Edit {
            id: package.id.clone(),
            version: package.version.clone(),
            file: None,
        });
        Ok(())
    }
    /// Move an installed package one place. At either end nothing changes.
    #[allow(dead_code)]
    pub fn shift(&mut self, id: &str, earlier: bool) -> Result<()> {
        let mut ids: Vec<_> = self.movable().into_iter().map(str::to_owned).collect();
        let at = ids.iter().position(|i| i == id);
        let at = at.ok_or_else(|| format!("{id} is no longer installed"))?;
        let to = if earlier { at.wrapping_sub(1) } else { at + 1 };
        if to < ids.len() {
            ids.swap(at, to);
            self.order = ids;
            self.normalize_order();
        }
        Ok(())
    }
    pub(super) fn contains(&self, id: &str) -> bool {
        self.packages.iter().any(|name| name == id)
    }
    pub(super) fn filter(&self, plan: &mut Profile) {
        plan.packages.retain(|p| !self.staged.disabled.contains(p));
    }
    /// Keep the previous generation until the host saves any pending settings.
    pub fn apply(&self, options: &Options) -> Result<Batch> {
        let source = options.data.join("profile.toml");
        let source = options.profile.as_deref().unwrap_or(&source);
        self.check(&Self::reload(&options.data, source)?)?;
        let mut batch = Batch::new(&options.data);
        if self.edits.is_empty() && self.order.is_empty() {
            Active::verify_plan(options, &self.catalog, Some(self))?;
        } else {
            if !self.managed || options.safe_mode || options.profile.is_some() {
                return Err("Open the default profile to manage installed packages.".into());
            }
            let mut update = install::Update::begin(&options.data, &mut batch)?;
            if self.catalog != update.next {
                return Err("Packages changed on disk. Reopen the game first.".into());
            }
            for edit in &self.edits {
                if let Some(file) = &edit.file {
                    let p = update.stage(file.open()?)?;
                    if p.id != edit.id || p.version != edit.version || !file.matches(&p.directory) {
                        return Err(format!(
                            "{} changed after selection. Choose the file again.",
                            edit.id
                        )
                        .into());
                    }
                } else {
                    update.next.packages.retain(|p| p.id != edit.id);
                }
            }
            self.sort_managed(&mut update.next.packages, |p| &p.id);
            update.publish(Some(options), Some(self))?;
        }
        self.save(&mut batch)?;
        Ok(batch)
    }

    fn save(&self, batch: &mut Batch) -> Result<()> {
        if self.original.disabled == self.staged.disabled {
            return Ok(());
        }
        let dir = self.file.parent().ok_or("Invalid mod settings path")?;
        fs::create_dir_all(dir)?;
        let mut stage = tempfile::NamedTempFile::new_in(dir)?;
        stage.write_all(toml::to_string(&self.staged)?.as_bytes())?;
        stage.as_file().sync_all()?;
        batch.publish(&self.file, stage)?;
        Ok(())
    }
    pub(super) fn check(&self, current: &Self) -> Result<()> {
        if current.file != self.file
            || current.catalog != self.catalog
            || current.packages != self.packages
            || current.original.disabled != self.original.disabled
        {
            return Err("Profile changed on disk. Reopen the game first.".into());
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_pending_package_can_be_applied_before_it_is_live() {
        let mut selection = Selection {
            managed: true,
            ..Default::default()
        };
        assert!(!selection.editable());
        selection.stage_edit(Edit {
            id: "first".into(),
            version: "1".into(),
            file: Some(Source::Included("first".into())),
        });
        assert!(selection.editable());
        assert_eq!(selection.rows().len(), 3);
        assert!(matches!(
            selection.command(Path::new("."), 0, false, true),
            Ok(PackageAction::Apply)
        ));
        assert_eq!(selection.summary(), crate::i18n::NO_PACKAGES);
        selection.reset();
        assert!(!selection.editable());
    }

    #[test]
    fn pages_do_not_reorder_the_profile() {
        let mut selection = Selection {
            packages: (0..17).map(|n| n.to_string()).collect(),
            ..Default::default()
        };
        assert_eq!(selection.toggle(8), 1);
        selection.toggle(7);
        selection.toggle(8);
        selection.toggle(1);
        selection.toggle(2);
        selection.toggle(4); // Previous page after the final three rows.
        assert_eq!(
            selection.rows()[7],
            (
                "13".into(),
                format!("{} > {}", crate::i18n::ON, crate::i18n::OFF)
            )
        );
        let mut plan = Profile {
            packages: selection.packages.clone(),
            textures: None,
        };
        selection.filter(&mut plan);
        assert_eq!(
            plan.packages,
            (0..13)
                .chain([16])
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
        );
        selection.reset();
        assert!(!selection.changed());
        assert_eq!(selection.summary(), "17 / 17");
    }

    fn press(s: &mut Selection, row: usize) -> usize {
        let PackageAction::Focus(i) = s.command(Path::new("."), row, false, true).unwrap() else {
            panic!("unexpected action")
        };
        i
    }

    fn manage(s: &mut Selection, label: &str) {
        s.manage();
        let row = s.rows().iter().position(|r| r.0 == label).unwrap();
        press(s, row);
    }

    fn sample() -> Selection {
        let mut s = Selection {
            managed: true,
            packages: vec!["manual".into()],
            ..Default::default()
        };
        for i in 0..9 {
            let id = i.to_string();
            s.catalog.packages.push(install::Package {
                id: id.clone(),
                version: "1".into(),
                directory: id.clone(),
            });
            s.packages.push(id);
        }
        s
    }

    #[test]
    fn controller_moves_across_pages_keep_manual_profile_and_flags() {
        let mut s = sample();
        let original = s.clone();
        manage(&mut s, label::MOD_ORDER);
        assert_eq!(s.rows()[0].0, "1.  0");
        press(&mut s, 0);
        assert_eq!(s.rows()[0].1, label::MOVE);
        press(&mut s, PAGE);
        assert_eq!(s.rows()[1].0, "9.  8");
        assert!(matches!(
            s.command(Path::new("."), 1, true, false),
            Ok(PackageAction::Focus(0))
        ));
        assert_eq!(s.rows()[0].1, "");
        assert!(!s.changed());
        press(&mut s, 0);
        press(&mut s, PAGE);
        assert_eq!(press(&mut s, 1), 3);
        assert_eq!(
            s.ids(),
            ["manual", "1", "2", "3", "4", "5", "6", "7", "8", "0"]
        );
        assert!(s.changed());
        assert!(s.check(&original).is_ok());
        let mut published = s.catalog.packages.clone();
        s.sort_managed(&mut published, |p| &p.id);
        assert!(published
            .iter()
            .map(|p| p.id.as_str())
            .eq(s.ids().into_iter().skip(1)));
        press(&mut s, 3);
        manage(&mut s, label::MOD_ORDER_RESET);
        assert_eq!(s.ids(), original.ids());
        assert!(s.staged.disabled.contains("0"));
        s.reset();
        assert!(!s.changed());
    }

    #[test]
    fn a_host_menu_moves_switches_and_removes_packages() {
        let mut s = sample();
        let first = |s: &Selection| s.listed()[1].id.clone();
        s.shift("0", true).unwrap();
        assert!(!s.changed());
        s.shift("0", false).unwrap();
        assert_eq!(first(&s), "1");
        s.shift("0", true).unwrap();
        assert!(!s.changed());
        s.shift("8", false).unwrap();
        assert!(!s.changed());
        s.set("0", false).unwrap();
        assert!(s.changed() && !s.listed()[1].on);
        s.set("0", true).unwrap();
        assert!(!s.changed());
        // The hand-made profile's package can be switched, not moved or removed.
        assert!(!s.listed()[0].installed);
        assert!(s.shift("manual", false).is_err() && s.uninstall("manual").is_err());
        assert!(s.set("gone", true).is_err());
        s.uninstall("3").unwrap();
        assert!(s.changed() && s.removing("3"));
    }

    #[test]
    fn undo_install_does_not_reorder_other_packages() {
        let mut s = sample();
        s.stage_edit(Edit {
            id: "0".into(),
            file: None,
            version: "1".into(),
        });
        s.stage_edit(Edit {
            id: "new".into(),
            file: Some(Source::Included("new".into())),
            version: "1".into(),
        });
        manage(&mut s, label::MOD_ORDER);
        assert_eq!(s.rows()[0].0, "1.  1");
        press(&mut s, PAGE);
        press(&mut s, 1);
        press(&mut s, 2); // previous page
        assert_eq!(press(&mut s, 0), 3);
        assert_eq!(&s.ids()[..4], ["manual", "0", "new", "1"]);
        manage(&mut s, label::MOD_UNDO);
        assert_eq!(s.ids(), sample().ids());
        assert!(s.order.is_empty() && s.changed());
        press(&mut s, 2);
        assert!(!s.changed());
    }
}
