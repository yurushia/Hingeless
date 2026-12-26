//! Easy Setup accepts one local ZIP per selection. Publish an immutable
//! directory first, then switch its entry in the ordered catalog atomically.
//! Manual profiles and their package directories are never rewritten.
use super::*;
use serde::Serialize;
use std::io::{self, Read, Write};

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Catalog {
    #[serde(default)]
    pub packages: Vec<Package>,
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Package {
    pub id: String,
    pub version: String,
    pub directory: String,
}
impl Catalog {
    pub fn read(data: &Path) -> Result<Self> {
        let path = data.join("mods/installed.toml");
        let list: Self = match fs::read_to_string(path) {
            Ok(s) => toml::from_str(&s)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        let mut seen = BTreeSet::new();
        for p in &list.packages {
            identifier(&p.id)?;
            if !seen.insert(&p.id)
                || p.directory.len() != 64
                || !p.directory.bytes().all(|c| c.is_ascii_hexdigit())
            {
                return Err("Invalid package entry in mods/installed.toml".into());
            }
        }
        Ok(list)
    }

    pub fn directory(&self, data: &Path, id: &str) -> Option<PathBuf> {
        self.packages
            .iter()
            .find(|p| p.id == id)
            .map(|p| data.join("mods/packages").join(&p.directory))
    }
}

pub(super) fn identifier(id: &str) -> Result<()> {
    if id.is_empty()
        || id.len() > 128
        || id.starts_with('.')
        || id.ends_with('.')
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
    {
        return Err("Invalid package identifier".into());
    }
    Ok(())
}

// A title can recognize a specific translated build distributed as a
// LayeredFS ZIP. Never infer executable compatibility from a file name.
pub(crate) struct Translation {
    pub id: &'static str,
    pub version: &'static str,
    pub locale: &'static str,
    pub archive: &'static str,
    pub code: &'static str,
    pub resources: &'static str,
}
impl Translation {
    pub(super) fn manifest(&self) -> String {
        format!(
            "api = 1\nid = {:?}\nversion = {:?}\ncode_sha256 = {CODE_SHA:?}\ncode_patch = \"code.bin\"\n[language]\nlocale = {:?}\ndirectory = \"romfs\"\n",
            self.id, self.version, self.locale
        )
    }
}
pub(super) fn translation(digest: &str) -> Option<&'static Translation> {
    TRANSLATIONS.iter().find(|x| x.archive == digest)
}
// Route the game's LayeredFS layout to the package importer, even if
// this revision is unknown. A path is never sufficient for activation.
pub(crate) fn translation_layout<R: Read + io::Seek>(archive: &zip::ZipArchive<R>) -> bool {
    if TRANSLATIONS.is_empty() {
        return false;
    }
    let path = format!("{TITLE:016X}/code.bin");
    archive.file_names().flatten().any(|name| name == path)
}

pub(super) const UNKNOWN_BUILD: &str =
    "Unsupported translation build. Use the original ZIP for a supported version.";

fn unpack(file: fs::File, dest: &Path, digest: &str) -> Result<PathBuf> {
    let mut archive = zip::ZipArchive::new(file)?;
    if archive.len() > 8192 {
        return Err("Too many entries in mod ZIP".into());
    }
    if translation(digest).is_none()
        && translation_layout(&archive)
        && !archive
            .file_names()
            .flatten()
            .any(|n| n.rsplit('/').next() == Some("mod.toml"))
    {
        return Err(UNKNOWN_BUILD.into());
    }
    let mut remaining = 512u64 << 20;
    let mut manifest = None;
    let mut names = BTreeSet::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let name = entry.name()?.trim_end_matches('/').to_owned();
        safe_path(&name)?;
        if entry.is_symlink()
            || entry.enclosed_name().is_none()
            || !names.insert(name.to_ascii_lowercase())
            || name
                .split('/')
                .any(|c| c.starts_with('.') || c.chars().any(char::is_control))
        {
            return Err("Invalid or duplicate ZIP entry".into());
        }
        let out = dest.join(&name);
        if entry.is_dir() {
            continue;
        }
        if entry.size() > remaining {
            return Err("Mod ZIP exceeds 512 MiB uncompressed".into());
        }
        let parent = out.parent().ok_or("Missing mod directory")?;
        if out.file_name().is_some_and(|n| n == "mod.toml") {
            if manifest.replace(parent.to_owned()).is_some() {
                return Err("Use one mod per ZIP".into());
            }
        }
        fs::create_dir_all(parent)?;
        let mut target = fs::File::create_new(&out)?;
        let n = io::copy(&mut (&mut entry).take(remaining + 1), &mut target)?;
        if n != entry.size() {
            return Err("Mod ZIP entry size mismatch".into());
        }
        remaining -= n;
    }
    if let Some(t) = translation(digest) {
        let dir = dest.join(format!("{TITLE:016X}"));
        let code = fs::read(dir.join("code.bin"))?;
        if format!("{:x}", Sha256::digest(&code)) != t.code {
            return Err("Unexpected translation executable".into());
        }
        // Some distributions supply both emulator paths. Keep only
        // the verified root file in the managed installation.
        let duplicate = dir.join("exefs/code.bin");
        if duplicate.try_exists()? {
            if fs::read(&duplicate)? != code {
                return Err("Conflicting translation executables".into());
            }
            fs::remove_file(duplicate)?;
        }
        fs::write(dir.join("mod.toml"), t.manifest())?;
        return Ok(dir);
    }
    manifest.ok_or_else(|| "Expected a package containing mod.toml".into())
}

const MARKER: &str = ".mido-install";

pub(super) fn check_manifest(m: &Manifest) -> Result<()> {
    identifier(&m.id)?;
    if m.api != 1
        || m.code_sha256 != CODE_SHA
        || m.version.trim().is_empty()
        || m.version.len() > 128
        || m.version.chars().any(char::is_control)
    {
        return Err(format!("Choose an API 1 mod for {TITLE_NAME}").into());
    }
    for id in m.requires.iter().chain(&m.conflicts).chain(&m.overrides) {
        identifier(id)?;
        if id == &m.id {
            return Err(format!("{} cannot reference itself", m.id).into());
        }
    }
    Ok(())
}

/// Check the unpacked package even when it is currently disabled, its locale
/// is not selected or a standalone import has no cartridge available.
fn check_files(root: &Path, m: &Manifest) -> Result<()> {
    if !ARCHIVE && !m.archive.is_empty() {
        return Err("This title has no SDDS4G archive. Use [files] instead.".into());
    }
    for path in m
        .files
        .keys()
        .chain(m.archive.keys())
        .chain(m.models.keys())
        .chain(m.models.values())
    {
        safe_path(path)?;
    }
    for path in m
        .files
        .values()
        .chain(m.archive.values())
        .chain(m.code_patch.iter())
    {
        safe_path(path)?;
        if !root.join(path).is_file() {
            return Err(format!("{} is missing {path}", m.id).into());
        }
    }
    for path in [&m.battle_reward, &m.battle_experience, &m.skill_cost]
        .into_iter()
        .flatten()
    {
        let bytes = local(root, path)?;
        logic::Rule::new(std::str::from_utf8(&bytes)?)?;
    }
    if let Some(spec) = &m.language {
        language::collect(root, spec)?;
    }
    if let Some(font) = &m.font {
        charset::Codec::new(&font.alphabet)?;
        ab_glyph::FontArc::try_from_vec(local(root, &font.file)?)
            .map_err(|_| "Cannot decode package font")?;
    }
    Ok(())
}

pub(super) struct Update<'a> {
    data: &'a Path,
    batch: &'a mut Batch,
    _lock: fs::File,
    before: Catalog,
    pub next: Catalog,
    manual: Vec<String>,
}

impl<'a> Update<'a> {
    pub fn begin(data: &'a Path, batch: &'a mut Batch) -> Result<Self> {
        let mods = data.join("mods");
        fs::create_dir_all(&mods)?;
        let lock = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(mods.join(".install.lock"))?;
        ::mido::try_lock(&lock)
            .map_err(|_| "Another mod installation is in progress")?;
        let before = Catalog::read(data)?;
        let profile = data.join("profile.toml");
        let manual = if profile.try_exists()? {
            toml::from_str::<Profile>(&fs::read_to_string(profile)?)?.packages
        } else {
            vec![]
        };
        Ok(Self {
            data,
            batch,
            _lock: lock,
            next: before.clone(),
            before,
            manual,
        })
    }

    pub fn stage(&mut self, mut file: fs::File) -> Result<Package> {
        use std::io::Seek;
        let packages = self.data.join("mods/packages");
        fs::create_dir_all(&packages)?;
        if !file.metadata()?.is_file() || file.metadata()?.len() > 512 << 20 {
            return Err("Expected a mod ZIP up to 512 MiB".into());
        }
        file.rewind()?;
        let mut hash = Sha256::new();
        io::copy(&mut file, &mut hash)?;
        let directory = format!("{:x}", hash.finalize());
        let target = packages.join(&directory);
        file.rewind()?;
        let tmp = mido::mods::transaction::Staging::new(&packages)?;
        let content = unpack(file, tmp.path(), &directory)?;
        let manifest: Manifest = toml::from_str(&fs::read_to_string(content.join("mod.toml"))?)?;
        check_manifest(&manifest)?;
        if self.manual.contains(&manifest.id) {
            return Err(format!("{} is already in profile.toml", manifest.id).into());
        }
        check_files(&content.canonicalize()?, &manifest)
            .map_err(|e| format!("{}: {e}", manifest.id))?;
        if !target.try_exists()? {
            fs::write(content.join(MARKER), &directory)?;
            self.batch.promote(&content, &target, directory.clone())?;
        } else if !target.symlink_metadata()?.is_dir()
            || fs::read(target.join("mod.toml"))? != fs::read(content.join("mod.toml"))?
        {
            return Err("The installed package folder needs repair".into());
        }
        self.batch.retain(&target);
        let item = Package {
            id: manifest.id,
            version: manifest.version,
            directory,
        };
        if let Some(old) = self.next.packages.iter_mut().find(|p| p.id == item.id) {
            *old = item.clone();
        } else {
            self.next.packages.push(item.clone());
        }
        Ok(item)
    }

    pub fn publish(self, options: Option<&Options>, selection: Option<&Selection>) -> Result<()> {
        if let Some(o) = options {
            Active::verify_plan(o, &self.next, selection)?;
        }
        if self.before == self.next {
            return Ok(());
        }
        if self.before != Catalog::read(self.data)? {
            return Err("Mod packages changed on disk. Reopen the game first.".into());
        }
        let mods = self.data.join("mods");
        let path = mods.join("installed.toml");
        let mut stage = tempfile::NamedTempFile::new_in(&mods)?;
        stage.write_all(toml::to_string_pretty(&self.next)?.as_bytes())?;
        stage.as_file().sync_all()?;
        self.batch.publish(&path, stage)?;
        for old in &self.before.packages {
            if !self
                .next
                .packages
                .iter()
                .any(|p| p.directory == old.directory)
            {
                self.batch.retire(
                    mods.join("packages").join(&old.directory),
                    old.directory.clone(),
                )?;
            }
        }
        Ok(())
    }
}

pub fn install_into(
    data: &Path,
    options: Option<&Options>,
    archive: Option<&Path>,
    extras: &[String],
    batch: &mut Batch,
) -> Result<()> {
    let mut edit = Update::begin(data, batch)?;
    if let Some(path) = archive {
        edit.stage(fs::File::open(path)?)?;
    }
    for name in extras {
        // A repeat setup or upgrade must not replace a user's package.
        if !edit.manual.contains(name) && !edit.next.packages.iter().any(|p| p.id == *name) {
            edit.stage(super::bundled::bundled(name)?)?;
        }
    }
    edit.publish(options, None)
}

#[cfg(test)]
pub fn install(data: &Path, archive: Option<&Path>, extras: &[String]) -> Result<()> {
    let mut batch = Batch::new(data);
    install_into(data, None, archive, extras, &mut batch)?;
    batch.finish()?;
    Ok(())
}
