//! Mods, texture packs and save backups for the Android screens, which replace
//! the drawn pause menu there. Java sends one JSON request and gets one answer.
use crate::{
    mods::{self, Addon},
    packages::{
        self,
        textures::{Category, Library},
        Listed, Selection,
    },
    saves::{self, Prepared, Session},
    settings::Settings,
    Options, Result,
};
use mido::mods::transaction::Batch;
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Mutex,
    },
};

#[derive(Deserialize)]
struct Request {
    /// The game's launch options. They name the folders and the game file.
    args: Vec<String>,
    /// The paused game in this process already owns both folders.
    running: bool,
    #[serde(flatten)]
    action: Action,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Action {
    /// Why the game started without its mods. Told once.
    Failure,
    List,
    Install {
        path: PathBuf,
    },
    Example {
        id: String,
    },
    Package {
        id: String,
        on: bool,
    },
    Move {
        id: String,
        earlier: bool,
    },
    RemovePackage {
        id: String,
    },
    RemoveAddon {
        id: String,
    },
    Pack {
        name: String,
        on: bool,
    },
    Categories {
        name: String,
        on: Vec<Category>,
    },
    Preload {
        name: String,
        on: bool,
    },
    RemovePack {
        name: String,
    },
    Backups,
    Backup,
    Restore {
        id: String,
    },
}

#[derive(Serialize)]
struct View {
    voices: bool,
    normal: bool,
    flipped: bool,
    textures: bool,
    addons: Vec<Named>,
    examples: Vec<&'static str>,
    packs: Vec<PackView>,
    packages: Vec<Listed>,
}
#[derive(Serialize)]
struct Named {
    id: &'static str,
    label: &'static str,
}
#[derive(Serialize)]
struct PackView {
    name: String,
    on: bool,
    preload: bool,
    bytes: u64,
    textures: usize,
    selected: usize,
    categories: Vec<CategoryView>,
}
#[derive(Serialize)]
struct CategoryView {
    id: Category,
    label: &'static str,
    textures: usize,
    on: bool,
}
#[derive(Serialize)]
struct BackupView {
    id: String,
    /// Null when the copy is damaged.
    slots: Option<[String; 2]>,
}

/// How many files the running import has read. Java polls it.
pub static PROGRESS: AtomicUsize = AtomicUsize::new(0);
pub static CANCELLED: AtomicBool = AtomicBool::new(false);
static FAILURE: Mutex<Option<String>> = Mutex::new(None);
static RESTORE: Mutex<Option<Prepared>> = Mutex::new(None);

#[cfg(target_os = "android")]
pub fn failed(reason: Option<&str>) {
    *FAILURE.lock().unwrap() = reason.map(str::to_owned);
}

/// The backup to put back once the running game has closed its files.
pub fn restoring() -> Option<Prepared> {
    RESTORE.lock().unwrap().take()
}

/// `{"value": …}` or `{"error": "…"}`. Never panics, as Java calls it.
pub fn answer(request: &[u8]) -> Vec<u8> {
    let result = std::panic::catch_unwind(|| perform(request).map_err(|e| e.to_string()))
        .unwrap_or_else(|_| Err("Hingeless could not finish this. Nothing was changed.".into()));
    let mut json = match result {
        Ok(value) => serde_json::json!({ "value": value }),
        Err(error) => {
            log::warn!("{error}");
            serde_json::json!({ "error": error })
        }
    };
    let english = crate::i18n::Catalog::new("en", Default::default());
    spell_out(&english, &mut json);
    json.to_string().into_bytes()
}

/// Replace message IDs with words. The Android screens are in English.
fn spell_out(words: &crate::i18n::Catalog, json: &mut serde_json::Value) {
    match json {
        serde_json::Value::String(s) => *s = words.get(s).into_owned(),
        serde_json::Value::Array(all) => all.iter_mut().for_each(|v| spell_out(words, v)),
        serde_json::Value::Object(all) => all.values_mut().for_each(|v| spell_out(words, v)),
        _ => (),
    }
}

fn perform(request: &[u8]) -> Result<serde_json::Value> {
    use Action::*;
    let Request {
        args,
        running,
        action,
    } = serde_json::from_slice(request)?;
    let folder = |key: &str| {
        let at = args.iter().position(|a| a == key)?;
        args.get(at + 1).map(PathBuf::from)
    };
    let data = folder("--data").ok_or("Missing --data")?;
    let saves = folder("--saves").ok_or("Missing --saves")?;
    let busy = |_| "Quit the game first. It is still open.";
    let looking = matches!(action, Failure | List | Backups);
    let keeping = matches!(action, Backups | Backup | Restore { .. });
    // Reading also finishes an interrupted change, if nothing else is running.
    let _lock = match (running, keeping) {
        (true, _) => None,
        _ if looking => Session::lock(&data).ok(),
        (_, true) => Some(Session::acquire(&saves).map_err(busy)?),
        _ => Some(Session::lock(&data).map_err(busy)?),
    };
    let options = || -> Result<Options> {
        if folder("--game").is_none() {
            return Err("Choose your game file first. Mods are checked against it.".into());
        }
        let args = args.iter().map(OsString::from);
        Options::parse_from(args, None)?.ok_or_else(|| "Missing launch options".into())
    };
    Ok(match action {
        Failure => FAILURE.lock().unwrap().take().into(),
        List => serde_json::to_value(view(&data)?)?,
        Install { path } => {
            PROGRESS.store(0, Ordering::Relaxed);
            CANCELLED.store(false, Ordering::Relaxed);
            install(&data, &options, &path, &mut |files| {
                PROGRESS.store(files, Ordering::Relaxed);
                !CANCELLED.load(Ordering::Relaxed)
            })?
            .into()
        }
        Example { id } => {
            let mut batch = Batch::new(&data);
            packages::install_into(&data, Some(&options()?), None, &[id], &mut batch)?;
            batch.finish()?;
            ().into()
        }
        Package { id, on } => edit(&data, &options()?, |s| s.set(&id, on))?,
        Move { id, earlier } => edit(&data, &options()?, |s| s.shift(&id, earlier))?,
        RemovePackage { id } => edit(&data, &options()?, |s| s.uninstall(&id))?,
        RemoveAddon { id } => {
            let addon = addons(&data)
                .find(|a| a.label() == id)
                .ok_or("It is no longer installed.")?;
            let prefs = Settings::load(&data)?;
            addon.uninstall(&data, prefs, prefs)?;
            ().into()
        }
        Pack { name, on } => library(&data, &name, |lib, i| {
            if on {
                lib.activate(i);
            } else {
                lib.packs[i].enabled = false;
            }
        })?,
        Categories { name, on } => library(&data, &name, |lib, i| {
            let pack = &mut lib.packs[i];
            pack.disabled = pack
                .counts
                .keys()
                .copied()
                .filter(|c| !on.contains(c))
                .collect();
        })?,
        Preload { name, on } => library(&data, &name, |lib, i| lib.packs[i].prewarm = on)?,
        RemovePack { name } => library(&data, &name, |lib, i| drop(lib.packs.remove(i)))?,
        Backups => {
            let mut ids = saves::list(&saves)?;
            ids.reverse();
            let view = |id: String| BackupView {
                slots: saves::preview(&saves, &id).ok(),
                id,
            };
            serde_json::to_value(ids.into_iter().map(view).collect::<Vec<_>>())?
        }
        Backup => saves::backup(&saves)?
            .ok_or("There are no saves yet. Save in the game first.")?
            .into(),
        Restore { id } => {
            let prepared = Prepared::stage(&saves, &id)?;
            saves::backup(&saves)?;
            if running {
                *RESTORE.lock().unwrap() = Some(prepared);
            } else {
                prepared.commit(&saves)?;
            }
            ().into()
        }
    })
}

fn addons(data: &Path) -> impl Iterator<Item = Addon> + '_ {
    use Addon::*;
    [Japanese, Normal, Flipped, Hd]
        .into_iter()
        .filter(|a| a.installed(data))
}

fn view(data: &Path) -> Result<View> {
    let selection = Selection::reload(data, &data.join("profile.toml"))?;
    let packages = selection.listed();
    let packs = Library::read(data)?.packs.into_iter().map(|p| PackView {
        on: p.enabled,
        preload: p.prewarm,
        bytes: p.bytes,
        textures: p.counts.values().sum(),
        selected: p.selected(),
        categories: p
            .counts
            .iter()
            .map(|(&id, &textures)| CategoryView {
                id,
                label: id.label(),
                textures,
                on: !p.disabled.contains(&id),
            })
            .collect(),
        name: p.name,
    });
    Ok(View {
        voices: Addon::Japanese.installed(data),
        normal: Addon::Normal.installed(data),
        flipped: Addon::Flipped.installed(data),
        textures: mods::Selection::has_hd(data),
        addons: addons(data)
            .map(|a| Named {
                id: a.label(),
                label: a.label(),
            })
            .collect(),
        examples: ["training", "payout"]
            .into_iter()
            .filter(|id| !packages.iter().any(|p| p.id == *id))
            .collect(),
        packs: packs.collect(),
        packages,
    })
}

fn edit(
    data: &Path,
    options: &Options,
    change: impl FnOnce(&mut Selection) -> Result<()>,
) -> Result<serde_json::Value> {
    let mut selection = Selection::reload(data, &data.join("profile.toml"))?;
    change(&mut selection)?;
    if selection.changed() {
        selection.apply(options)?.finish()?;
    }
    Ok(().into())
}

fn library(
    data: &Path,
    name: &str,
    change: impl FnOnce(&mut Library, usize),
) -> Result<serde_json::Value> {
    let old = Library::read(data)?;
    let mut new = old.clone();
    let index = new
        .packs
        .iter()
        .position(|p| p.name == name)
        .ok_or("It is no longer installed.")?;
    change(&mut new, index);
    if new != old {
        let mut batch = Batch::new(data);
        new.publish(data, &old, None, &mut batch)?;
        batch.finish()?;
    }
    Ok(().into())
}

/// Installs whatever the file is and turns it on. Returns what to tell the player.
fn install(
    data: &Path,
    options: &dyn Fn() -> Result<Options>,
    source: &Path,
    progress: &mut dyn FnMut(usize) -> bool,
) -> Result<String> {
    let old = Settings::load(data)?;
    let mut next = old;
    let listed =
        || -> Result<_> { Ok(Selection::reload(data, &data.join("profile.toml"))?.listed()) };
    let before = listed()?;
    let packs = Library::read(data)?;
    let mut batch = Batch::new(data);
    let known = mods::install_into(
        data,
        &|| options().map(Some),
        source,
        &mut batch,
        Some(progress),
    )?;
    match known {
        Some(Addon::Hd) => next.mods.hd = true,
        Some(addon) => addon.enable(&mut next.mods),
        None => (),
    }
    next.save_in(old, data, Some(&mut batch))?;
    batch.finish()?;
    Ok(match known {
        Some(Addon::Hd) if Library::read(data)? == packs => {
            "This texture pack is already installed. You can turn it on or off in the list.".into()
        }
        Some(Addon::Hd) => "The texture pack is installed.".into(),
        Some(addon) => format!("{} is installed and turned on.", addon.label()),
        None => listed()?
            .into_iter()
            .find(|p| !before.contains(p))
            .map_or("This mod is already installed.".into(), |p| {
                format!("{} {} is installed.", p.id, p.version)
            }),
    })
}

/// Smt4.java in the launcher. The request and the answer are UTF-8 bytes.
#[cfg(target_os = "android")]
mod bridge {
    use jni_sys::{jbyteArray, jclass, jint, JNIEnv};
    use std::sync::atomic::Ordering;

    #[no_mangle]
    pub unsafe extern "system" fn Java_app_onescreen_Smt4_call(
        env: *mut JNIEnv,
        _: jclass,
        request: jbyteArray,
    ) -> jbyteArray {
        // SAFETY: Java passes its own environment and an array that is not null.
        let jni = &(**env).v1_1;
        let length = (jni.GetArrayLength)(env, request);
        let mut bytes = vec![0u8; length as usize];
        (jni.GetByteArrayRegion)(env, request, 0, length, bytes.as_mut_ptr().cast());
        let answer = super::answer(&bytes);
        let array = (jni.NewByteArray)(env, answer.len() as jint);
        if !array.is_null() {
            (jni.SetByteArrayRegion)(env, array, 0, answer.len() as jint, answer.as_ptr().cast());
        }
        array
    }

    /// NAME=value lines. Setting them from Java would do too, except where ARM code is
    /// translated, as in the emulator. There it has a C library and an environment of its own.
    #[no_mangle]
    pub unsafe extern "system" fn Java_app_onescreen_Smt4_environment(
        env: *mut JNIEnv,
        _: jclass,
        lines: jbyteArray,
    ) {
        // SAFETY: as in call. Java does this before it starts any of our threads.
        let jni = &(**env).v1_1;
        let mut bytes = vec![0u8; (jni.GetArrayLength)(env, lines) as usize];
        (jni.GetByteArrayRegion)(env, lines, 0, bytes.len() as jint, bytes.as_mut_ptr().cast());
        for (name, value) in String::from_utf8_lossy(&bytes)
            .lines()
            .filter_map(|line| line.split_once('='))
        {
            std::env::set_var(name, value);
        }
    }

    #[no_mangle]
    pub extern "system" fn Java_app_onescreen_Smt4_progress(
        _: *mut JNIEnv,
        _: jclass,
    ) -> jint {
        super::PROGRESS.load(Ordering::Relaxed) as jint
    }

    #[no_mangle]
    pub extern "system" fn Java_app_onescreen_Smt4_cancel(_: *mut JNIEnv, _: jclass) {
        super::CANCELLED.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::{fs, io::Write};

    struct Profile(tempfile::TempDir);
    impl Profile {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            fs::create_dir(dir.path().join("profile")).unwrap();
            Self(dir)
        }
        fn path(&self, name: &str) -> PathBuf {
            self.0.path().join(name)
        }
        fn call(&self, running: bool, mut request: Value) -> std::result::Result<Value, String> {
            request["running"] = running.into();
            request["args"] = json!([
                "--data",
                self.path("profile"),
                "--saves",
                self.path("saves")
            ]);
            let mut answer: Value =
                serde_json::from_slice(&answer(request.to_string().as_bytes())).unwrap();
            match answer["error"].take() {
                Value::Null => Ok(answer["value"].take()),
                error => Err(error.as_str().unwrap().into()),
            }
        }
        fn ok(&self, request: Value) -> Value {
            self.call(false, request).unwrap()
        }
        fn textures(&self, name: &str) -> PathBuf {
            let path = self.path(&format!("{name}.zip"));
            let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
            for (i, folder) in ["Portraits", "Fonts"].into_iter().enumerate() {
                let file = format!("{name}/{folder}/tex1_8x8_{:016X}_0.png", i + 1);
                zip.start_file(file, zip::write::SimpleFileOptions::default())
                    .unwrap();
                let mut png = Vec::new();
                let mut encoder = png::Encoder::new(&mut png, 8, 8);
                encoder.set_color(png::ColorType::Rgba);
                encoder
                    .write_header()
                    .unwrap()
                    .write_image_data(&[i as u8; 256])
                    .unwrap();
                zip.write_all(&png).unwrap();
            }
            zip.finish().unwrap();
            path
        }
    }

    #[test]
    fn a_texture_zip_is_installed_changed_and_removed() {
        let p = Profile::new();
        let zip = p.textures("Sharp");
        let hd = || Settings::load(&p.path("profile")).unwrap().mods.hd;
        assert!(!hd());
        p.ok(json!({"op": "install", "path": zip}));
        assert!(hd());
        let pack = || p.ok(json!({"op": "list"}))["packs"][0].take();
        assert_eq!(
            (pack()["name"].clone(), pack()["on"].clone()),
            (json!("Sharp"), json!(true))
        );
        assert_eq!(
            (pack()["textures"].clone(), pack()["selected"].clone()),
            (json!(2), json!(2))
        );

        let named = |id| {
            let all = pack()["categories"].as_array().unwrap().clone();
            all.into_iter().find(|c| c["id"] == id).unwrap()["label"].clone()
        };
        assert_eq!(
            (named("portraits"), named("fonts")),
            (json!("Character Portraits"), json!("Fonts"))
        );

        p.ok(json!({"op": "categories", "name": "Sharp", "on": ["fonts"]}));
        assert_eq!(pack()["selected"], 1);
        p.ok(json!({"op": "pack", "name": "Sharp", "on": false}));
        assert_eq!(pack()["on"], false);
        let again = p.ok(json!({"op": "install", "path": zip}));
        assert!(again.as_str().unwrap().contains("already installed"));
        assert_eq!(pack()["on"], false);

        // A second pack takes over. Only one is used at a time.
        let other = p.textures("Other");
        p.ok(json!({"op": "pack", "name": "Sharp", "on": true}));
        p.ok(json!({"op": "install", "path": other}));
        let list = p.ok(json!({"op": "list"}));
        assert_eq!(
            (&list["packs"][0]["on"], &list["packs"][1]["on"]),
            (&json!(false), &json!(true))
        );

        p.ok(json!({"op": "remove_pack", "name": "Sharp"}));
        assert_eq!(pack()["name"], "Other");
        assert!(p
            .call(false, json!({"op": "remove_pack", "name": "Sharp"}))
            .is_err());
        assert!(zip.is_file());
    }

    #[test]
    fn a_failed_install_changes_nothing() {
        let p = Profile::new();
        let bad = p.path("bad.zip");
        fs::write(&bad, "not a zip").unwrap();
        assert!(p
            .call(false, json!({"op": "install", "path": bad}))
            .is_err());
        assert!(p.ok(json!({"op": "list"}))["packs"]
            .as_array()
            .unwrap()
            .is_empty());
        assert!(!p.path("profile/settings.toml").exists());
        // Mods change the game's code, so they need the game to check them.
        let error = p
            .call(false, json!({"op": "example", "id": "payout"}))
            .unwrap_err();
        assert!(error.contains("game file first"), "{error}");
    }

    #[test]
    fn the_launcher_leaves_a_running_game_alone() {
        let p = Profile::new();
        let zip = p.textures("Sharp");
        let _game = Session::lock(&p.path("profile")).unwrap();
        let error = p
            .call(false, json!({"op": "install", "path": zip}))
            .unwrap_err();
        assert!(error.contains("Quit the game"), "{error}");
        // The menu over the game holds the lock already. Looking is always fine.
        p.call(true, json!({"op": "install", "path": zip})).unwrap();
        assert_eq!(p.ok(json!({"op": "list"}))["packs"][0]["name"], "Sharp");
    }

    #[test]
    fn a_running_game_gets_its_backup_after_it_closed() {
        let p = Profile::new();
        let save = p.path("saves/user/savedata/slot");
        fs::create_dir_all(save.parent().unwrap()).unwrap();
        assert!(p
            .call(false, json!({"op": "backup"}))
            .unwrap_err()
            .contains("no saves"));
        fs::write(&save, "old").unwrap();
        let id = p.ok(json!({"op": "backup"}));
        assert_eq!(
            p.ok(json!({"op": "backups"}))[0]["slots"],
            json!(["empty", "empty"])
        );
        fs::write(&save, "new").unwrap();
        p.call(true, json!({"op": "restore", "id": id})).unwrap();
        assert_eq!(fs::read_to_string(&save).unwrap(), "new");
        restoring().unwrap().commit(&p.path("saves")).unwrap();
        assert_eq!(fs::read_to_string(&save).unwrap(), "old");
        assert!(restoring().is_none());
        // The replaced save became a backup of its own.
        let list = p.ok(json!({"op": "backups"}));
        assert_eq!(list.as_array().unwrap().len(), 2);
        p.ok(json!({"op": "restore", "id": list[0]["id"]}));
        assert_eq!(fs::read_to_string(&save).unwrap(), "new");
    }
}
