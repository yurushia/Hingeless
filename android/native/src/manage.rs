//! What the launcher asks about games, mods and texture packs, as JSON: {"op": ..} and what belongs to it.
//! The answer is {"value": ..} or {"error": "why"}.

use std::path::Path;

use player::mods::{Library, Progress};
use player::kit::{self, Kit};
use zakuro_fs::FsError;
use serde_json::{json, Value};

pub static PROGRESS: Progress = Progress::new();

pub fn ask(request: &str) -> String {
    match serde_json::from_str(request).map_err(|error| error.to_string()).and_then(|request: Value| run(&request)) {
        Ok(value) => json!({ "value": value }),
        Err(error) => json!({ "error": error }),
    }
    .to_string()
}

fn run(request: &Value) -> Result<Value, String> {
    let word = |key: &str| request[key].as_str().ok_or_else(|| format!("{key} is missing"));
    let on = || request["on"].as_bool().unwrap_or(false);
    let library = || {
        let id = u64::from_str_radix(word("title")?, 16).map_err(|_| "Choose your game first.".to_owned())?;
        Ok::<_, String>(Library::new(Path::new(word("data")?), id))
    };
    let done = |()| Value::Null;
    match word("op")? {
        "inspect" => inspect(Path::new(word("path")?)),
        "identify" => identify(Path::new(word("path")?), Path::new(word("data")?)),
        "kits" => Ok(kit::known(Path::new(word("data")?)).iter().map(describe).collect()),
        "check_kit" => Ok(describe(&kit::Known { file: None, kit: Ok(Kit::read(Path::new(word("path")?))?) })),
        "install_kit" => kit::install(Path::new(word("data")?), Path::new(word("path")?)).map(|kit| Value::from(kit.name)),
        "remove_kit" => kit::remove(Path::new(word("data")?), word("name")?).map(done),
        "list" => {
            let library = library()?;
            Ok(json!({ "mods": library.mods(), "packs": library.packs() }))
        }
        "install" => library()?.install(Path::new(word("path")?), &PROGRESS).map(Value::from),
        "turn_mod" => library()?.turn_mod(word("name")?, on()).map(done),
        "move_mod" => library()?.move_mod(word("name")?, request["earlier"].as_bool().unwrap_or(false)).map(done),
        "remove_mod" => library()?.remove_mod(word("name")?).map(done),
        "turn_pack" => library()?.turn_pack(word("name")?, on()).map(done),
        "remove_pack" => library()?.remove_pack(word("name")?).map(done),
        other => Err(format!("{other} is not known")),
    }
}

/// what the launcher shows of a kit, and which settings its games have.
fn describe(known: &kit::Known) -> Value {
    let file = known.file.as_ref().and_then(|file| file.file_name()).map(|name| name.to_string_lossy());
    match &known.kit {
        Ok(kit) => json!({
            "file": file,
            "name": kit.name,
            "author": kit.author,
            "version": kit.version,
            "titles": kit.title_ids.iter().map(|id| id.to_uppercase()).collect::<Vec<_>>(),
            "wide": kit.offers("16:9"),
            "glow": kit.offers("No glow"),
            "smooth": kit.smooth.is_some(),
        }),
        Err(error) => json!({ "file": file, "error": error }),
    }
}

/// what a file in a folder of games is: a game, or an update or DLC and the game it belongs to. Reads little of it.
fn identify(path: &Path, data: &Path) -> Result<Value, String> {
    // an update's and DLC's title ID ends like its game's
    let game = |id: u64| 0x0004_0000_0000_0000 | (id & 0xFFFF_FFFF);
    if let Ok(update) = zakuro_fs::Update::load(path) {
        let id = game(update.title_id);
        let fits = player::goes_with_update(data, id, &format!("update {}", update.title.exheader.remaster_version));
        return Ok(json!({ "kind": "update", "title": format!("{id:016X}"), "version": update.version, "fits": fits }));
    }
    if let Ok(dlc) = zakuro_fs::Dlc::load(path) {
        return Ok(json!({ "kind": "dlc", "title": format!("{:016X}", game(dlc.title_id)), "version": dlc.version, "fits": true }));
    }
    let title = zakuro_fs::Title::load(path).map_err(|error| match error {
        FsError::Encrypted(_) | FsError::EncryptedCia => "Encrypted. It has to be a decrypted copy".to_owned(),
        FsError::UnknownFormat => "Not a 3DS game, or damaged".to_owned(),
        error => error.to_string(),
    })?;
    let icon = title.exefs_file("icon").and_then(|icon| zakuro_fs::smdh::Smdh::parse(&icon));
    Ok(json!({
        "kind": "game",
        "title": format!("{:016X}", title.program_id()),
        "name": icon.map(|icon| icon.name.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default(),
    }))
}

/// which game a file is, and what it looks like.
fn inspect(path: &Path) -> Result<Value, String> {
    let title = zakuro_fs::Title::load(path).map_err(|error| format!("This file cannot be used: {error}. It has to be a decrypted .3ds, .cci, .cxi or .cia, or Azahar's compressed .zcci, .zcxi or .zcia."))?;
    let id = title.program_id();
    let icon = title.exefs_file("icon").and_then(|icon| zakuro_fs::smdh::Smdh::parse(&icon));
    let name = icon.as_ref().map(|icon| icon.name.split_whitespace().collect::<Vec<_>>().join(" "));
    // its pixels, as the eight digits of an Android colour each
    let pixels = icon.map(|icon| icon.icon.chunks_exact(4).map(|rgba| format!("{:02X}{:02X}{:02X}{:02X}", rgba[3], rgba[0], rgba[1], rgba[2])).collect::<String>());
    let logo = title.exefs_file("banner").and_then(|banner| player::logo::logo(&banner));
    // where its extra save data goes, from the storage information in its extended header
    let extra = title.exheader_bytes().get(0x230..0x238).map(|id| u64::from_le_bytes(id.try_into().unwrap_or_default()));
    Ok(json!({
        "title": format!("{id:016X}"),
        "name": name.unwrap_or_default(),
        "icon": pixels.unwrap_or_default(),
        "logo": logo.map(|logo| json!({
            "width": logo.width,
            "pixels": logo.rgba.iter().map(|[r, g, b, a]| format!("{a:02X}{r:02X}{g:02X}{b:02X}")).collect::<String>(),
        })),
        "extra": format!("{:016X}", extra.unwrap_or_default()),
    }))
}
