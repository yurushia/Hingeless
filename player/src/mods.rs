//! Mods and texture packs: installs them from the ZIP, 7z or folder they come in, and turns them on and off.
//!
//! The engine reads one folder a game, mods/<title id>. What is installed is kept beside it in library/<title id>,
//! and that folder is made again from the mods that are on.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use serde::{Deserialize, Serialize};

/// what a mod's folder holds, as Luma3DS and Citra lay it out.
const PARTS: [&str; 8] = ["romfs", "romfs_ext", "exefs", "ips", "code.bin", "code.ips", "code.bps", "exheader.bin"];
/// the parts of it that change the game's code.
const CODE: [&str; 4] = ["code.bin", "code.ips", "code.bps", "ips"];

/// the longest name of a mod or texture pack.
const LONGEST: usize = 80;

fn changes_code(part: &str) -> bool {
    CODE.contains(&part) || part == "exefs"
}

/// how far an install is, and whether it should stop.
#[derive(Default)]
pub struct Progress {
    pub files: AtomicU32,
    pub cancel: AtomicBool,
}

impl Progress {
    pub const fn new() -> Progress {
        Progress { files: AtomicU32::new(0), cancel: AtomicBool::new(false) }
    }

    pub fn start(&self) {
        self.files.store(0, Ordering::Relaxed);
        self.cancel.store(false, Ordering::Relaxed);
    }

    fn file(&self) -> Result<(), String> {
        self.files.fetch_add(1, Ordering::Relaxed);
        if self.cancel.load(Ordering::Relaxed) { Err("Stopped. Nothing was changed.".into()) } else { Ok(()) }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mod {
    pub name: String,
    pub on: bool,
    /// it changes the game's code, not only its files.
    #[serde(default)]
    pub code: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TexturePack {
    pub name: String,
    pub on: bool,
    pub textures: usize,
    pub bytes: u64,
}

pub struct Library {
    program_id: u64,
    /// what the engine reads.
    active: PathBuf,
    /// what is installed.
    kept: PathBuf,
}

impl Library {
    pub fn new(data: &Path, program_id: u64) -> Library {
        let id = format!("{program_id:016X}");
        Library { program_id, active: data.join("mods").join(&id), kept: data.join("library").join(&id) }
    }

    /// the mods in the order they go on, a later one winning where two change the same file.
    pub fn mods(&self) -> Vec<Mod> {
        let listed = fs::read(self.kept.join("mods.json")).ok().and_then(|text| serde_json::from_slice::<Vec<Mod>>(&text).ok());
        match listed {
            Some(mods) => mods.into_iter().filter(|m| self.mod_dir(&m.name).is_dir()).collect(),
            None => self.find_mods(),
        }
    }

    /// what is installed when the list is damaged or gone. which were on is lost with it, so all go off.
    fn find_mods(&self) -> Vec<Mod> {
        let folders = entries(&self.kept.join("mods")).into_iter().filter(|entry| entry.path().is_dir());
        let mut mods: Vec<Mod> = folders
            .filter_map(|entry| Some((entry.file_name().into_string().ok()?, entry.path())))
            .map(|(name, dir)| Mod { name, on: false, code: PARTS.iter().any(|part| changes_code(part) && child(&dir, part).is_some()) })
            .collect();
        mods.sort_by_key(|m| m.name.to_lowercase());
        if !mods.is_empty() {
            if let Err(error) = self.save(&mods) {
                log::warn!("the list of mods was not made again, {error}");
            }
        }
        mods
    }

    pub fn packs(&self) -> Vec<TexturePack> {
        let mut packs = Vec::new();
        for (dir, on) in [(self.active.join("textures"), true), (self.kept.join("textures"), false)] {
            for entry in entries(&dir) {
                let path = entry.path();
                let Some(name) = entry.file_name().to_str().filter(|name| path.is_dir() && !name.starts_with('.')).map(str::to_owned) else { continue };
                let (mut textures, mut bytes) = (0, 0);
                let _ = walk(&path, &mut |file| {
                    textures += usize::from(is_texture(file));
                    bytes += fs::metadata(file).map_or(0, |data| data.len());
                    Ok(())
                });
                packs.push(TexturePack { name, on, textures, bytes });
            }
        }
        packs.sort_by_key(|pack| pack.name.to_lowercase());
        packs
    }

    /// installs what the archive or folder at path holds, and says what that was.
    pub fn install(&self, path: &Path, progress: &Progress) -> Result<String, String> {
        progress.start();
        let staging = self.kept.join(".installing");
        remove(&staging)?;
        let result = unpack(path, &staging, progress).and_then(|()| self.take_in(path, &staging));
        let _ = fs::remove_dir_all(&staging);
        result
    }

    fn take_in(&self, from: &Path, staging: &Path) -> Result<String, String> {
        let name = name_of(from);
        let mut files = Vec::new();
        walk(staging, &mut |file| {
            files.push(file.strip_prefix(staging).expect("it is inside").to_path_buf());
            Ok(())
        })?;
        let mut done = Vec::new();

        let ours = format!("{:016X}", self.program_id);
        let mut roots: Vec<PathBuf> = files.iter().filter_map(|file| mod_root(file)).collect();
        roots.sort();
        roots.dedup();
        let others: Vec<String> = roots.iter().filter_map(|root| title_id(root)).filter(|id| *id != ours).collect();
        let found = !roots.is_empty();
        roots.retain(|root| title_id(root).is_none_or(|id| id == ours));
        if found && roots.is_empty() {
            return Err(format!("This mod is for another game or another region ({}). Yours is {ours}.", others[0]));
        }

        // the textures go first, which leaves their folder out of a mod they came with
        if files.iter().any(|file| is_texture(file)) {
            let name = self.install_pack(staging, &files, &name)?;
            done.push(format!("the texture pack {name}"));
        }

        let several = roots.len() > 1;
        let mut mods = self.mods();
        for root in &roots {
            let part = root.iter().rev().filter_map(|part| part.to_str()).find(|part| title_id(Path::new(part)).is_none()).filter(|_| several);
            let name = part.map_or(name.clone(), |part| joined(&name, part));
            let target = self.mod_dir(&name);
            remove(&target)?;
            let mut code = false;
            for part in PARTS {
                if let Some(source) = child(&staging.join(root), part) {
                    let to = target.join(part);
                    make(&target)?;
                    fs::rename(&source, &to).map_err(|error| cannot("install", &to, error))?;
                    code |= changes_code(part);
                }
            }
            // one of several is most often a choice between them
            let installed = Mod { name: name.clone(), on: !several, code };
            match mods.iter_mut().find(|m| m.name == name) {
                Some(old) => *old = installed,
                None => mods.push(installed),
            }
        }
        if !roots.is_empty() {
            self.save(&mods)?;
            done.push(if several { format!("{} mods, which are off. Turn on the one you want", roots.len()) } else { format!("the mod {name}") });
        }
        if done.is_empty() {
            return Err("There is no mod or texture pack in this file. A mod has a romfs folder or a code patch, and a texture pack has PNG files whose names start with tex1_.".into());
        }
        Ok(format!("Installed {}.", done.join(" and ")))
    }

    /// takes the textures out of what was unpacked, and turns them on in place of the pack that was.
    fn install_pack(&self, staging: &Path, files: &[PathBuf], name: &str) -> Result<String, String> {
        let wanted = |file: &&PathBuf| is_texture(file) || file.file_name().is_some_and(|name| name == "pack.json");
        let made = staging.join(".pack");
        for file in files.iter().filter(wanted) {
            let to = made.join(file);
            make(to.parent().expect("it is in a folder"))?;
            fs::rename(staging.join(file), &to).map_err(|error| cannot("install", &to, error))?;
        }
        remove(&self.active.join("textures").join(name))?;
        let kept = self.kept.join("textures");
        make(&kept)?;
        remove(&kept.join(name))?;
        fs::rename(&made, kept.join(name)).map_err(|error| cannot("install", &kept, error))?;
        self.turn_pack(name, true)?;
        Ok(name.to_owned())
    }

    /// turns a texture pack on, and any other off: the engine tells the pictures of two apart by nothing.
    pub fn turn_pack(&self, name: &str, on: bool) -> Result<(), String> {
        let (active, kept) = (self.active.join("textures"), self.kept.join("textures"));
        // before anything goes off
        if on && !active.join(checked(name)?).is_dir() && !kept.join(name).is_dir() {
            return Err("This texture pack is not installed.".into());
        }
        make(&active)?;
        make(&kept)?;
        for entry in entries(&active) {
            if on || entry.file_name().to_str() == Some(name) {
                fs::rename(entry.path(), kept.join(entry.file_name())).map_err(|error| cannot("turn off", &entry.path(), error))?;
            }
        }
        if on {
            fs::rename(kept.join(name), active.join(name)).map_err(|error| cannot("turn on", &kept.join(name), error))?;
        }
        Ok(())
    }

    pub fn remove_pack(&self, name: &str) -> Result<(), String> {
        let name = checked(name)?;
        remove(&self.active.join("textures").join(name))?;
        remove(&self.kept.join("textures").join(name))
    }

    pub fn turn_mod(&self, name: &str, on: bool) -> Result<(), String> {
        let mut mods = self.mods();
        mods.iter_mut().find(|m| m.name == name).ok_or("This mod is not installed.")?.on = on;
        self.save(&mods)
    }

    /// moves a mod one place earlier or later in the order they go on.
    pub fn move_mod(&self, name: &str, earlier: bool) -> Result<(), String> {
        let mut mods = self.mods();
        let at = mods.iter().position(|m| m.name == name).ok_or("This mod is not installed.")?;
        let to = if earlier { at.checked_sub(1) } else { Some(at + 1).filter(|to| *to < mods.len()) };
        if let Some(to) = to {
            mods.swap(at, to);
            self.save(&mods)?;
        }
        Ok(())
    }

    pub fn remove_mod(&self, name: &str) -> Result<(), String> {
        let name = checked(name)?;
        let mods: Vec<Mod> = self.mods().into_iter().filter(|m| m.name != name).collect();
        self.save(&mods)?;
        remove(&self.mod_dir(name))
    }

    fn mod_dir(&self, name: &str) -> PathBuf {
        self.kept.join("mods").join(name)
    }

    /// makes the folder the engine reads from the mods that are on, and only then writes down which are.
    fn save(&self, mods: &[Mod]) -> Result<(), String> {
        let staging = self.kept.join(".active");
        remove(&staging)?;
        make(&staging)?;
        for (order, m) in mods.iter().filter(|m| m.on).enumerate() {
            let dir = self.mod_dir(&m.name);
            walk(&dir, &mut |file| {
                let inside = file.strip_prefix(&dir).expect("it is inside");
                let to = staging.join(placed(inside, order));
                make(to.parent().expect("it is in a folder"))?;
                if to.exists() {
                    fs::remove_file(&to).map_err(|error| cannot("replace", &to, error))?;
                }
                // a link takes no space, which memory cards' file systems have none of
                fs::hard_link(file, &to).or_else(|_| fs::copy(file, &to).map(drop)).map_err(|error| cannot("use", file, error))
            })?;
        }
        make(&self.active)?;
        for part in PARTS {
            remove(&self.active.join(part))?;
            let made = staging.join(part);
            if made.exists() {
                fs::rename(&made, self.active.join(part)).map_err(|error| cannot("use", &made, error))?;
            }
        }
        remove(&staging)?;
        let list = self.kept.join("mods.json");
        let text = serde_json::to_vec_pretty(mods).expect("a list of names");
        crate::replace(&list, &text).map_err(|error| cannot("write", &list, error))
    }
}

/// where a mod's file goes among the others'. every mod's code patch applies, in the order of the mods.
fn placed(file: &Path, order: usize) -> PathBuf {
    let parts: Vec<&str> = file.iter().filter_map(|part| part.to_str()).collect();
    match parts[..] {
        ["code.ips"] | ["exefs", "code.ips"] => PathBuf::from(format!("ips/{order:03}-0-code.ips")),
        ["ips", name] => PathBuf::from(format!("ips/{order:03}-1-{name}")),
        ["exefs", name] => PathBuf::from(name),
        _ => file.to_path_buf(),
    }
}

/// the folder a mod starts in, for one of its files.
fn mod_root(file: &Path) -> Option<PathBuf> {
    let parts: Vec<_> = file.iter().collect();
    let at = parts.iter().enumerate().position(|(at, part)| {
        let last = at + 1 == parts.len();
        PARTS.iter().any(|name| part.eq_ignore_ascii_case(name) && last == name.contains('.'))
    })?;
    Some(parts[..at].iter().collect())
}

/// the title id a path goes through, when it does.
fn title_id(path: &Path) -> Option<String> {
    let id = |part: &&str| part.len() == 16 && part.starts_with("000400") && part.bytes().all(|b| b.is_ascii_hexdigit());
    path.iter().filter_map(|part| part.to_str()).find(id).map(str::to_uppercase)
}

fn is_texture(file: &Path) -> bool {
    let name = file.file_name().and_then(|name| name.to_str()).unwrap_or_default().to_ascii_lowercase();
    name.starts_with("tex1_") && name.ends_with(".png")
}

/// a name for what a file holds, one a folder can have.
fn name_of(path: &Path) -> String {
    let name = if path.is_dir() { path.file_name() } else { path.file_stem() };
    clean(name.and_then(|name| name.to_str()).unwrap_or("mod"))
}

fn clean(name: &str) -> String {
    let name: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let edge = |c: char| c == '.' || c.is_whitespace();
    let name: String = name.trim_matches(edge).chars().take(LONGEST).collect();
    let name = name.trim_end_matches(edge);
    if name.is_empty() { "mod".into() } else { name.into() }
}

/// the name of one of several mods in a file. a long file name gives way, as the part tells them apart.
fn joined(name: &str, part: &str) -> String {
    let part = clean(part);
    let room = LONGEST.saturating_sub(part.chars().count() + 3);
    let name: String = name.chars().take(room).collect();
    clean(&format!("{} - {part}", name.trim_end()))
}

/// a name from outside, which must not lead out of its folder.
fn checked(name: &str) -> Result<&str, String> {
    if name.is_empty() || name.starts_with('.') || name.contains(['/', '\\']) { Err(format!("{name} is not the name of a mod.")) } else { Ok(name) }
}

fn unpack(from: &Path, to: &Path, progress: &Progress) -> Result<(), String> {
    make(to)?;
    if from.is_dir() {
        if to.starts_with(from) {
            return Err("Choose the folder of the mod or texture pack itself.".into());
        }
        return walk(from, &mut |file| {
            let inside = file.strip_prefix(from).expect("it is inside");
            let mut data = fs::File::open(file).map_err(|error| cannot("read", file, error))?;
            write(to, inside, &mut data, progress)
        });
    }
    let mut start = [0; 6];
    let mut file = fs::File::open(from).map_err(|error| cannot("read", from, error))?;
    let _ = file.read(&mut start);
    let bad = |error: String| format!("{} could not be unpacked: {error}", from.display());
    if start == *b"7z\xBC\xAF\x27\x1C" {
        let mut problem = None;
        let unpacked = sevenz_rust2::decompress_file_with_extract_fn(from, to, |entry, data, _| {
            if entry.is_directory() {
                return Ok(true);
            }
            let name = entry.name().replace('\\', "/");
            match inside(&name).ok_or_else(|| format!("it has an invalid path, {name}")).and_then(|path| write(to, &path, data, progress)) {
                Ok(()) => Ok(true),
                Err(error) => {
                    problem = Some(error);
                    Ok(false)
                }
            }
        });
        return match problem {
            Some(error) => Err(error),
            None => unpacked.map_err(|error| bad(error.to_string())),
        };
    }
    let archive = fs::File::open(from).map_err(|error| cannot("read", from, error))?;
    let mut zip = zip::ZipArchive::new(io::BufReader::new(archive)).map_err(|_| "This is not a ZIP or 7z file. Unpack a RAR on a computer and make a ZIP of it.".to_owned())?;
    for at in 0..zip.len() {
        let mut entry = zip.by_index(at).map_err(|error| bad(error.to_string()))?;
        if entry.is_dir() || entry.is_symlink() {
            continue;
        }
        let name = entry.name().replace('\\', "/");
        let path = inside(&name).ok_or_else(|| bad(format!("it has an invalid path, {name}")))?;
        write(to, &path, &mut entry, progress)?;
    }
    Ok(())
}

/// a path in an archive, unless it leads out of it.
fn inside(name: &str) -> Option<PathBuf> {
    let mut path = PathBuf::new();
    for part in Path::new(name).components() {
        match part {
            Component::Normal(part) => path.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }
    path.file_name().is_some().then_some(path)
}

fn write(folder: &Path, inside: &Path, data: &mut dyn Read, progress: &Progress) -> Result<(), String> {
    progress.file()?;
    let to = folder.join(inside);
    make(to.parent().expect("it is in a folder"))?;
    let mut file = fs::File::create(&to).map_err(|error| cannot("write", &to, error))?;
    let mut buffer = vec![0; 1 << 17];
    loop {
        let read = data.read(&mut buffer).map_err(|error| cannot("unpack", inside, error))?;
        if read == 0 {
            return Ok(());
        }
        if progress.cancel.load(Ordering::Relaxed) {
            return Err("Stopped. Nothing was changed.".into());
        }
        file.write_all(&buffer[..read]).map_err(|error| cannot("write", &to, error))?;
    }
}

fn entries(dir: &Path) -> Vec<fs::DirEntry> {
    fs::read_dir(dir).map(|entries| entries.flatten().collect()).unwrap_or_default()
}

/// a file or folder in dir by its name, however it is capitalized.
fn child(dir: &Path, name: &str) -> Option<PathBuf> {
    entries(dir).into_iter().find(|entry| entry.file_name().eq_ignore_ascii_case(name)).map(|entry| entry.path())
}

/// every file below dir, links left out.
fn walk(dir: &Path, each: &mut dyn FnMut(&Path) -> Result<(), String>) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(|error| cannot("read", dir, error))? {
        let entry = entry.map_err(|error| cannot("read", dir, error))?;
        let kind = entry.file_type().map_err(|error| cannot("read", dir, error))?;
        if kind.is_dir() {
            walk(&entry.path(), each)?;
        } else if kind.is_file() {
            each(&entry.path())?;
        }
    }
    Ok(())
}

fn make(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|error| cannot("create", dir, error))
}

fn remove(path: &Path) -> Result<(), String> {
    let gone = match fs::symlink_metadata(path) {
        Ok(data) if data.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(_) => return Ok(()),
    };
    gone.map_err(|error| cannot("remove", path, error))
}

fn cannot(what: &str, path: &Path, error: io::Error) -> String {
    format!("Could not {what} {}: {error}", path.display())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAME: u64 = 0x0004_0000_000A_0500;

    struct Folder(PathBuf);

    impl Folder {
        fn new(test: &str) -> Folder {
            let path = std::env::temp_dir().join(format!("hingeless-mods-{}-{test}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Folder(path)
        }

        fn zip(&self, name: &str, files: &[(&str, &str)]) -> PathBuf {
            let path = self.0.join(name);
            let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
            for (name, text) in files {
                zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
                zip.write_all(text.as_bytes()).unwrap();
            }
            zip.finish().unwrap();
            path
        }

        fn library(&self) -> Library {
            Library::new(&self.0.join("data"), GAME)
        }

        /// what the engine would read of a file.
        fn active(&self, file: &str) -> Option<String> {
            fs::read_to_string(self.0.join("data/mods/00040000000A0500").join(file)).ok()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn mods_go_on_in_order_and_come_off_again() {
        let folder = Folder::new("order");
        let library = folder.library();
        let progress = Progress::new();
        library.install(&folder.zip("One.zip", &[("luma/titles/00040000000A0500/romfs/a.bin", "one"), ("luma/titles/00040000000A0500/romfs/b.bin", "one"), ("luma/titles/00040000000A0500/code.ips", "1")]), &progress).unwrap();
        library.install(&folder.zip("Two.zip", &[("RomFS/a.bin", "two"), ("exefs/code.ips", "2"), ("readme.txt", "hi")]), &progress).unwrap();
        assert_eq!(folder.active("romfs/a.bin").as_deref(), Some("two"));
        assert_eq!(folder.active("romfs/b.bin").as_deref(), Some("one"));
        assert_eq!((folder.active("ips/000-0-code.ips").as_deref(), folder.active("ips/001-0-code.ips").as_deref()), (Some("1"), Some("2")));
        library.move_mod("Two", true).unwrap();
        assert_eq!(folder.active("romfs/a.bin").as_deref(), Some("one"));
        library.turn_mod("One", false).unwrap();
        assert_eq!((folder.active("romfs/a.bin").as_deref(), folder.active("romfs/b.bin")), (Some("two"), None));
        library.remove_mod("Two").unwrap();
        assert_eq!((folder.active("romfs/a.bin"), library.mods()), (None, vec![Mod { name: "One".into(), on: false, code: true }]));
    }

    #[test]
    fn one_texture_pack_is_on_at_a_time_and_mods_leave_it_alone() {
        let folder = Folder::new("textures");
        let library = folder.library();
        let progress = Progress::new();
        let texture = "load/textures/00040000000A0500/ui/tex1_64x64_0123456789ABCDEF_13.png";
        library.install(&folder.zip("HD.zip", &[(texture, "png"), ("load/textures/00040000000A0500/pack.json", "{}")]), &progress).unwrap();
        library.install(&folder.zip("Other.zip", &[("tex1_8x8_0000000000000001_13.png", "png")]), &progress).unwrap();
        let on = |library: &Library| library.packs().into_iter().filter(|pack| pack.on).map(|pack| (pack.name, pack.textures)).collect::<Vec<_>>();
        assert_eq!(on(&library), [("Other".to_owned(), 1)]);
        library.turn_pack("HD", true).unwrap();
        library.install(&folder.zip("Mod.zip", &[("romfs/a", "a")]), &progress).unwrap();
        assert_eq!(on(&library), [("HD".to_owned(), 1)]);
        assert_eq!(folder.active(&format!("textures/HD/{texture}")).as_deref(), Some("png"));
        library.turn_pack("HD", false).unwrap();
        assert!(on(&library).is_empty());
        library.remove_pack("HD").unwrap();
        assert_eq!(library.packs().len(), 1);
    }

    #[test]
    fn what_does_not_fit_changes_nothing() {
        let folder = Folder::new("refused");
        let library = folder.library();
        let progress = Progress::new();
        let refused = [
            folder.zip("Europe.zip", &[("00040000000A0600/romfs/a", "x")]),
            folder.zip("Nothing.zip", &[("readme.txt", "x")]),
            folder.zip("Escape.zip", &[("romfs/../../../../escaped", "x")]),
        ];
        for path in refused {
            library.install(&path, &progress).unwrap_err();
        }
        fs::write(folder.0.join("not.zip"), "text").unwrap();
        library.install(&folder.0.join("not.zip"), &progress).unwrap_err();
        assert!(library.mods().is_empty() && library.packs().is_empty() && !folder.0.join("escaped").exists());
        assert!(!folder.0.join("data/library/00040000000A0500/.installing").exists());
        library.remove_mod("../..").unwrap_err();
    }

    #[test]
    fn one_of_several_mods_in_a_file_is_the_players_choice() {
        let folder = Folder::new("several");
        let library = folder.library();
        library.install(&folder.zip("Pick.zip", &[("Easy/romfs/a", "easy"), ("Hard/romfs/a", "hard")]), &Progress::new()).unwrap();
        assert_eq!(folder.active("romfs/a"), None);
        library.turn_mod("Pick - Hard", true).unwrap();
        assert_eq!(folder.active("romfs/a").as_deref(), Some("hard"));
    }

    #[test]
    fn several_mods_keep_apart_however_they_are_packed() {
        let folder = Folder::new("apart");
        let library = folder.library();
        let names = |library: &Library| library.mods().into_iter().map(|m| m.name).collect::<Vec<_>>();
        let (easy, hard) = ("Easy/00040000000A0500/romfs/a", "Hard/00040000000A0500/romfs/a");
        library.install(&folder.zip("Pick.zip", &[(easy, "easy"), (hard, "hard")]), &Progress::new()).unwrap();
        assert_eq!(names(&library), ["Pick - Easy", "Pick - Hard"]);
        library.install(&folder.zip(&format!("{}.zip", "x".repeat(90)), &[(easy, "easy"), (hard, "hard")]), &Progress::new()).unwrap();
        let long = names(&library).split_off(2);
        assert!(long[0].ends_with("x - Easy") && long[1].ends_with("x - Hard") && long.iter().all(|name| name.len() == LONGEST));
    }

    #[test]
    fn a_long_name_installs_and_comes_off_again() {
        let folder = Folder::new("long");
        let library = folder.library();
        let progress = Progress::new();
        let texture = "tex1_8x8_0000000000000001_13.png";
        // the 80th character is a space
        let long = format!("{} and more.zip", "a".repeat(LONGEST - 1));
        library.install(&folder.zip(&long, &[(texture, "png"), ("romfs/a", "a")]), &progress).unwrap();
        let name = "a".repeat(LONGEST - 1);
        assert_eq!((library.packs()[0].name.as_str(), library.packs()[0].on, library.mods()[0].name.as_str()), (name.as_str(), true, name.as_str()));
        library.remove_pack(&name).unwrap();
        library.remove_mod(&name).unwrap();
        // version 0.7.0 and before could leave a name that ends in a space
        let old = format!("{name} ");
        make(&folder.0.join("data/library/00040000000A0500/textures").join(&old)).unwrap();
        library.remove_pack(&old).unwrap();
        assert!(library.packs().is_empty() && library.mods().is_empty());
    }

    #[test]
    fn a_pack_that_cannot_go_on_leaves_the_other_on() {
        let folder = Folder::new("stays");
        let library = folder.library();
        library.install(&folder.zip("HD.zip", &[("tex1_8x8_0000000000000001_13.png", "png")]), &Progress::new()).unwrap();
        library.turn_pack("Gone", true).unwrap_err();
        library.turn_pack("../HD", true).unwrap_err();
        assert!(library.packs()[0].on);
    }

    #[test]
    fn a_damaged_list_is_made_again_from_the_mods() {
        let folder = Folder::new("damaged");
        let library = folder.library();
        library.install(&folder.zip("One.zip", &[("romfs/a", "one")]), &Progress::new()).unwrap();
        library.install(&folder.zip("Two.zip", &[("code.ips", "2")]), &Progress::new()).unwrap();
        fs::write(folder.0.join("data/library/00040000000A0500/mods.json"), "").unwrap();
        let found = [Mod { name: "One".into(), on: false, code: false }, Mod { name: "Two".into(), on: false, code: true }];
        assert_eq!(library.mods(), found);
        // the game plays without them too, as the list says
        assert_eq!((folder.active("romfs/a"), folder.active("ips/001-0-code.ips")), (None, None));
        library.turn_mod("One", true).unwrap();
        assert_eq!(folder.active("romfs/a").as_deref(), Some("one"));
        assert_eq!(library.mods().len(), 2);
    }

    #[test]
    fn a_7z_and_a_folder_install_too() {
        let folder = Folder::new("others");
        let library = folder.library();
        let source = folder.0.join("Folder mod");
        fs::create_dir_all(source.join("romfs")).unwrap();
        fs::write(source.join("romfs/a"), "a").unwrap();
        library.install(&source, &Progress::new()).unwrap();
        sevenz_rust2::compress_to_path(&source, folder.0.join("Seven.7z")).unwrap();
        library.install(&folder.0.join("Seven.7z"), &Progress::new()).unwrap();
        assert_eq!(library.mods().iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Folder mod", "Seven"]);
        assert_eq!(folder.active("romfs/a").as_deref(), Some("a"));
    }
}
