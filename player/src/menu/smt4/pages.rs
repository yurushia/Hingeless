//! The game's pages outside of fights: the main menu with all that it opens, questions, and what comes after a fight.

use super::*;
use crate::menu::{About, Cell, Grid, Save};

const GRID: u32 = 0x43_DCF0;
const SORT: u32 = 0x43_DD24;
const SHEET: u32 = 0x44_E190;
const QUESTS: u32 = 0x43_DD50;
const APPS: u32 = 0x43_DC88;
const LOG: u32 = 0x43_DD08;
const RESULT: u32 = 0x44_DC20;
const SHOP: u32 = 0x44_E050;
const TOWN: u32 = 0x44_CFD4;
const TITLE: u32 = 0x44_E300;

pub(super) fn read(guest: &Guest) -> Option<Found> {
    let mut found = page(guest)?;
    // the game's own window with what it says is left out along with its other boxes
    if let Found::Menu(menu) = &mut found {
        if let Some(text) = message(guest).filter(|_| menu.whole) {
            match &mut menu.popup {
                Some(popup) if popup.title.is_empty() => popup.title = text.replace('\n', " "),
                _ => menu.help = text,
            }
        }
    }
    Some(found)
}

fn page(guest: &Guest) -> Option<Found> {
    // each of these lies over the ones after it
    let page = title(guest)
        .or_else(|| files(guest))
        .or_else(|| growth(guest))
        .or_else(|| lesson(guest))
        .or_else(|| apps(guest))
        .or_else(|| quests(guest))
        .or_else(|| shop(guest));
    if let Some(menu) = page {
        return Some(Found::Menu(menu));
    }
    // as a page of saves goes away, nothing is left to show
    if guest.at(FILES).is_some() {
        return Some(Found::Menu(Menu { over: Over::Scene, whole: true, ..Menu::default() }));
    }
    if guest.at(CAMP).is_some() {
        return camp(guest);
    }
    town(guest).or_else(|| question(guest)).map(Found::Menu)
}

/// the two lines of help at the foot of the bottom screen.
fn hint(guest: &Guest) -> String {
    let read = || {
        let root = guest.at(HINTS)?;
        Some(format!("{}\n{}", guest.text(root + 0x4D0, 64)?, guest.text(root + 0x510, 64)?))
    };
    read().unwrap_or_default()
}

/// the macca there is.
fn macca(guest: &Guest, state: u32) -> Option<(u32, &'static str)> {
    Some((guest.word(state + 0x8C)?, "Macca"))
}

fn everybody(guest: &Guest, state: u32) -> Option<Vec<Member>> {
    Some(party(guest, state)?.into_iter().map(|(_, member)| member).collect())
}

// ---- what is said and asked ----

/// text on its way to the screen, a letter each 32 bytes, with whether the game marks it.
fn said(guest: &Guest, at: u32) -> Option<Vec<Vec<(String, bool)>>> {
    let text = guest.at(at)?;
    let (letters_at, count) = (guest.at(text)?, guest.word(text + 8)?);
    if !(1..=2048).contains(&count) {
        return None;
    }
    let codes = (0..count).map(|index| guest.half(letters_at + 32 * index)).collect::<Option<Vec<_>>>()?;
    Some(lines(&codes))
}

fn lines(codes: &[u32]) -> Vec<Vec<(String, bool)>> {
    let mut lines = vec![Vec::new()];
    let mut bytes = Vec::new();
    let mut marked = false;
    let flush = |line: &mut Vec<(String, bool)>, bytes: &mut Vec<u8>, marked| {
        if !bytes.is_empty() {
            line.push((letters(&std::mem::take(bytes)), marked));
        }
    };
    let mut codes = codes.iter().copied();
    while let Some(code) = codes.next() {
        match code {
            0xF801 | 0xF804 => {
                flush(lines.last_mut().expect("there is one"), &mut bytes, marked);
                if code == 0xF801 {
                    lines.push(Vec::new());
                } else {
                    marked = codes.next() == Some(5);
                }
            }
            // the name of who speaks comes before the first answer
            0xF812 => while codes.next().is_some_and(|code| code != 0) {},
            0xF802 | 0xFFFF => break,
            0x20..=0x7E => bytes.push(code as u8),
            0x8100..=0xF7FF => bytes.extend((code as u16).to_be_bytes()),
            _ => {}
        }
    }
    flush(lines.last_mut().expect("there is one"), &mut bytes, marked);
    while lines.last().is_some_and(Vec::is_empty) {
        lines.pop();
    }
    lines
}

fn plain(lines: Vec<Vec<(String, bool)>>) -> Vec<String> {
    lines.into_iter().map(|line| line.into_iter().map(|(text, _)| text).collect::<String>().trim().to_owned()).collect()
}

/// what somebody says on the top screen now.
pub(super) fn message(guest: &Guest) -> Option<String> {
    let window = guest.at(0x43_E18C)?;
    // 0 is a window that is not there, 1 one with text, and 4 one with a question
    (guest.byte(window + 8)? != 0).then_some(())?;
    Some(plain(said(guest, window + 4)?).join("\n")).filter(|text| !text.is_empty())
}

/// the answers there are, once one can be chosen, and what is at stake.
pub(super) fn answers(guest: &Guest) -> Option<List> {
    let window = guest.at(0x43_E190)?;
    if guest.half(window + 8)? != 0x0B01 {
        return None;
    }
    let (row, count) = (guest.word(window + 0x18)?, guest.word(window + 0x20)?);
    let rows = plain(said(guest, window + 4)?);
    let sound = (1..=12).contains(&count) && row < count && rows.len() >= count as usize && !rows.iter().any(String::is_empty);
    sound.then(|| List::of(&stake(guest, window).unwrap_or_default(), rows.into_iter().take(count as usize), row as usize))
}

/// what is asked for: how much money there is, or how many of a thing.
fn stake(guest: &Guest, window: u32) -> Option<String> {
    let [phase, money, thing] = [0x7C, 0x7D, 0x7E].map(|at| guest.byte(window + at).unwrap_or(0));
    let count = guest.word(window + 0x6C)?;
    match (phase, money, thing) {
        // some places have the money on the top screen
        (1 | 2, 1, 0) if guest.byte(window + 0x2F)? != 1 => Some(format!("{count} Macca")),
        (1 | 2, 0, 1) => Some(format!("{}   ×{count}", thing_name(guest, guest.word(window + 0x68)?)?)),
        _ => None,
    }
}

pub(super) fn question(guest: &Guest) -> Option<Menu> {
    Some(Menu { over: Over::Scene, popup: Some(answers(guest)?), ..Menu::default() })
}

// ---- the main menu ----

/// the names of the commands, which the game has as pictures. list is which of its lists is open, and count how many
/// commands that has so far in the story.
fn commands(list: u32, count: u32) -> Option<(&'static str, &'static [&'static str])> {
    Some(match (list, count) {
        (1, 8) => ("", &["Skill", "Item", "Stock", "Equip", "Status", "Quest", "Mido", "Burroughs"]),
        (1, 7) => ("", &["Skill", "Item", "Stock", "Equip", "Status", "Quest", "Burroughs"]),
        (1, 5) => ("", &["Skill", "Item", "Equip", "Status", "Burroughs"]),
        (3, 3) => ("Item", &["Expendable", "Relic", "Valuable"]),
        (4, 2) => ("Stock", &["Summon", "Delete"]),
        (5, 5) => ("Equip", &["Sword", "Head", "Upper Body", "Lower Body", "Accessory"]),
        (5, 7) => ("Equip", &["Sword", "Gun", "Bullet", "Head", "Upper Body", "Lower Body", "Accessory"]),
        (7, 2) => ("Quest", &["Main", "Challenge"]),
        (9, 5) => ("Burroughs", &["Save", "Load", "App", "StreetPass", "Play Log"]),
        (9, 4) => ("Burroughs", &["Save", "Load", "App", "Play Log"]),
        (9, 3) => ("Burroughs", &["Save", "Load", "Play Log"]),
        _ => return None,
    })
}

fn camp(guest: &Guest) -> Option<Found> {
    let camp = guest.at(CAMP)?;
    let (mode, section) = (guest.word(camp + 0x18)?, guest.word(camp + 0x24)?);
    let root = guest.at(HINTS)?;
    let state = guest.at(STATE)?;
    let below = if mode == 41 { section } else { mode };
    let page = match below {
        // commands with the party's cards. another page may still lie over them
        6 if section != 42 || guest.byte(root + 0x10)? == 2 => rail(guest, camp),
        42 => rail(guest, camp),
        10 | 12 | 13 => items(guest, camp, state, below),
        14 => skills(guest, camp, state),
        21 => sheet_page(guest, state, None),
        11 | 15 | 20 | 24 | 25 => people(guest, state, mode, false),
        26 => gear(guest, camp, state),
        44 => play_log(guest),
        _ if known(below) => None,
        // shortcut: fusing demons and the book of them have no page here, and show the bottom screen's pieces
        _ => return Some(Found::Unread),
    };
    let Some(mut menu) = page else { return Some(Found::Between) };
    if matches!(mode, 41 | 42) && menu.popup.is_none() {
        menu.popup = Some(List::of("Sort by", sorts(below, &menu.title)?.iter().copied(), sort_row(guest)?));
    }
    menu.popup = menu.popup.or_else(|| answers(guest));
    if !menu.aside && menu.text.is_empty() && menu.popup.is_none() {
        menu.party = everybody(guest, state)?;
    }
    Some(Found::Menu(Menu { whole: true, keys: keys(guest), money: macca(guest, state), ..menu }))
}

/// on the way between two pages, which takes a few pictures.
fn known(mode: u32) -> bool {
    matches!(mode, 1..=6 | 16..=23 | 34..=52)
}

fn sort_row(guest: &Guest) -> Option<usize> {
    Some(guest.word(guest.at(SORT)? + 0x7A8)? as usize)
}

/// what the lists can be sorted by. the game has these as pictures.
fn sorts(page: u32, title: &str) -> Option<&'static [&'static str]> {
    Some(match page {
        10 => &["Item Type", "On Hand", "Alphabetic"],
        12 | 13 => &["Obtained", "On Hand", "Alphabetic"],
        14 => &["Skill Type", "Owner", "MP Cost", "Effect", "Range", "Alphabetic"],
        26 => match title {
            "Sword" | "Gun" => &["ATK", "Range", "Attacks", "Alphabetic"],
            "Bullet" => &["ATK", "Type", "Effect", "Alphabetic"],
            "Upper Body" => &["HP", "Element Type", "Alphabetic"],
            "Accessory" => &["Function", "Alphabetic"],
            _ => &["HP", "Strength", "Dexterity", "Magic", "Agility", "Luck", "Alphabetic"],
        },
        _ => PEOPLE,
    })
}

const PEOPLE: &[&str] = &["Level", "Race", "HP", "MP", "Type", "Alphabetic"];

fn rail(guest: &Guest, camp: u32) -> Option<Menu> {
    let (title, names) = commands(guest.byte(camp + 0x98)?, guest.word(camp + 0x6C)?)?;
    let row = guest.word(camp + 0x7C)? as usize;
    let rows: Vec<_> = names.iter().map(|name| Row::named(*name)).collect();
    (row < rows.len()).then(|| Menu { title: title.into(), total: rows.len(), rows, row, help: hint(guest), sideways: true, ..Menu::default() })
}

/// expendable things, relics and valuable ones, each with a cursor and an order of its own.
fn items(guest: &Guest, camp: u32, state: u32, mode: u32) -> Option<Menu> {
    let (title, cursor, order, part, size, first, owned, check) = match mode {
        10 => ("Expendables", 0xB0, 0x147C, 1, 128, 1, 0x9964, 96),
        12 => ("Relics", 0x114, 0x14F4, 3, 60, 951, 0x9FE0, 32),
        _ => ("Key Items", 0x178, 0x1CC4, 0, 88, 831, 0x9874, 80),
    };
    let [shown, total, row, start] = window(guest, camp + cursor + 16)?;
    let (table, count) = guest.table(8, part, size)?;
    let mut help = String::new();
    let mut rows = Vec::new();
    for place in 0..shown {
        let id = guest.half(camp + order + 2 * (start + place))?;
        let index = id.checked_sub(first).filter(|index| *index < count)?;
        let at = table + size * index;
        if guest.half(at + check)? != id {
            return None;
        }
        if place == row {
            help = description(guest, id, at).unwrap_or_default();
        }
        rows.push(Row { text: guest.text(at, 32)?, detail: format!("×{}", guest.half(state + owned + 2 * index)?), ..Row::default() });
    }
    Some(Menu { title: title.into(), rows, row: row as usize, first: start as usize, total: total as usize, help, ..Menu::default() })
}

/// how many rows a list shows, how many it has, the one under the cursor, and how many come before.
fn window(guest: &Guest, at: u32) -> Option<[u32; 4]> {
    let found = [guest.word(at)?, guest.word(at + 12)?, guest.word(at + 16)?, guest.word(at + 20)?];
    let [shown, total, row, start] = found;
    (row < shown && shown <= 11 && total <= 200 && start.checked_add(shown)? <= total).then_some(found)
}

/// everybody's skills in one list.
fn skills(guest: &Guest, camp: u32, state: u32) -> Option<Menu> {
    let [shown, total, row, start] = [0x1F4, 0x1F8, 0x1FC, 0x200].map(|at| guest.word(camp + at).unwrap_or(u32::MAX));
    if row >= shown || shown > 11 || total > 200 || start.checked_add(shown)? > total {
        return None;
    }
    let cheaper = smoother(guest, state)?;
    let mut help = String::new();
    let mut about = None;
    let mut rows = Vec::new();
    for place in 0..shown {
        let at = camp + 0xE3C + 8 * (start + place);
        let (id, owner) = (guest.word(at)?, guest.word(at + 4)?);
        let (whose, hero) = if owner == u32::MAX { (flynn(guest, state)?, Some(state)) } else { (demon(guest, state, owner)?, None) };
        let (name, cost) = skill(guest, id, hero, cheaper)?;
        // only some can be cast outside a fight
        let field = guest.word(record(guest, id)? + 40)? & 0x200 != 0;
        if place == row {
            help = skill_help(guest, id).unwrap_or_default();
            about = if hero.is_some() { about_flynn(guest, state) } else { about_demon(guest, state, owner) };
        }
        rows.push(Row { text: name, detail: format!("{cost} MP"), dim: !field || whose.hp[0] == 0 || u32::from(whose.mp[0]) < cost, owner: whose.name });
    }
    Some(Menu { title: "Skills".into(), aside: true, about, rows, row: row as usize, first: start as usize, total: total as usize, help, ..Menu::default() })
}

/// the things one of the seven pieces of gear can be, and what Flynn would be with it.
fn gear(guest: &Guest, camp: u32, state: u32) -> Option<Menu> {
    let slots: &[usize] = match guest.word(camp + 0x6C)? {
        5 => &[0, 3, 4, 5, 6],
        7 => &[0, 1, 2, 3, 4, 5, 6],
        _ => return None,
    };
    let slot = *slots.get(guest.word(camp + 0x7C)? as usize)?;
    let grid = camp + 0x2A4 + 0x64 * slot as u32;
    if !matches!(guest.word(grid)?, 6 | 7) {
        return None;
    }
    let [shown, total, row, start] = window(guest, grid + 16)?;
    let first = [0, 120, 240, 290, 410, 530, 650][slot];
    let worn = guest.half(state + 0x90 + 2 * slot as u32)?;
    let mut rows = Vec::new();
    let mut help = String::new();
    let mut chosen = worn;
    for place in 0..shown {
        let id = guest.half(camp + 0x1E7C + 2 * (first + start + place))?;
        let at = piece(guest, id)?;
        if place == row {
            help = description(guest, id, at).unwrap_or_default();
            chosen = id;
        }
        let owner = if id == worn { "Equipped".into() } else { format!("×{}", guest.half(state + 0x9962 + 2 * id)?) };
        rows.push(Row { text: guest.text(at, 32)?, detail: strength(guest, at)?, owner, ..Row::default() });
    }
    let mut about = about_flynn(guest, state)?;
    let (old, new) = (worth(guest, worn), worth(guest, chosen));
    if slot > 2 {
        about.stats.insert(0, ("HP", about.member.hp[1].into(), about.member.hp[1].into()));
        about.stats.insert(1, ("MP", about.member.mp[1].into(), about.member.mp[1].into()));
    }
    for (name, now, then) in &mut about.stats {
        let index = ["St", "Dx", "Ma", "Ag", "Lu", "HP", "MP", ["Sword", "Gun", "Bullet"].get(slot).copied().unwrap_or("")].iter().position(|known| known == name);
        if let Some(index) = index {
            *then = now.saturating_add_signed(new[index] - old[index]);
        }
    }
    let names = ["Sword", "Gun", "Bullet", "Head", "Upper Body", "Lower Body", "Accessory"];
    Some(Menu { title: names[slot].into(), aside: true, about: Some(about), rows, row: row as usize, first: start as usize, total: total as usize, help, ..Menu::default() })
}

/// the row of a piece of gear.
fn piece(guest: &Guest, id: u32) -> Option<u32> {
    let (table, count) = guest.table(8, 2, 168)?;
    let at = table + 168 * id.checked_sub(61).filter(|index| *index < count)?;
    (guest.half(at + 80)? == id).then_some(at)
}

fn strength(guest: &Guest, at: u32) -> Option<String> {
    Some(match guest.byte(at + 82)? {
        2 | 3 => guest.half(at + 84)?.to_string(),
        4..=7 => match (guest.half(at + 102)?, guest.half(at + 104)?) {
            (0, 0) => String::new(),
            (0, mp) => format!("{mp} MP"),
            (hp, _) => format!("{hp} HP"),
        },
        _ => String::new(),
    })
}

/// what a piece adds to strength, dexterity, magic, agility, luck, HP, MP and power. nothing for no piece.
fn worth(guest: &Guest, id: u32) -> [i32; 8] {
    let Some(at) = piece(guest, id) else { return [0; 8] };
    let kind = guest.byte(at + 82).unwrap_or(0);
    std::array::from_fn(|index| {
        let index = index as u32;
        match index {
            0..=4 => guest.byte(at + 97 + index).map(|value| i32::from(value as u8 as i8)),
            5 | 6 if kind >= 4 => guest.half(at + 102 + 2 * (index - 5)).map(|value| value as i32),
            7 if kind < 4 => guest.half(at + 84).map(|value| value as i32),
            _ => None,
        }
        .unwrap_or(0)
    })
}

/// the name of anything that is carried.
fn thing_name(guest: &Guest, id: u32) -> Option<String> {
    let (part, first, size) = match id {
        1..=60 => (1, 1, 128),
        61..=830 => (2, 61, 168),
        831..=950 => (0, 831, 88),
        951..=1150 => (3, 951, 60),
        _ => return None,
    };
    let (table, count) = guest.table(8, part, size)?;
    guest.text(table + size * Some(id - first).filter(|index| *index < count)?, 32)
}

fn play_log(guest: &Guest) -> Option<Menu> {
    let log = guest.at(LOG)?;
    let (table, kinds) = guest.table(55, 0, 64)?;
    let (total, first) = (guest.word(log + 0x2F8)?, guest.word(log + 0x300)?);
    if total > kinds || first >= total {
        return None;
    }
    let mut rows = Vec::new();
    for place in first..(first + 5).min(total) {
        let id = guest.half(log + 0x424 + 2 * place)?;
        let at = table + 64 * Some(id).filter(|id| *id < kinds)?;
        let value = guest.word(log + 0x35C + 4 * id)?;
        let unit = guest.text(at + 55, 8)?;
        let detail = match unit.as_str() {
            _ if guest.byte(at + 63)? != 0 => format!("{}h {}m", value / 3600, value / 60 % 60),
            "" | "0" => value.to_string(),
            unit => format!("{value} {unit}"),
        };
        rows.push(Row { text: guest.text(at + 2, 53)?, detail, ..Row::default() });
    }
    // there is no cursor, only a window that moves
    let row = rows.len();
    Some(Menu { title: "Play Log".into(), rows, row, first: first as usize, total: total as usize, ..Menu::default() })
}

// ---- people ----

const ELEMENTS: [&str; 8] = ["Phys", "Gun", "Fire", "Ice", "Elec", "Force", "Light", "Dark"];

/// how somebody or something stands against each element. value gives the game's number for it.
pub(super) fn resists(value: impl Fn(u32) -> Option<u32>) -> Vec<(&'static str, &'static str)> {
    let kind = |index: usize| ["", "Null", "Weak", "Repel", "Drain", "Resist"].get(value(index as u32).unwrap_or(0) as usize >> 10).copied().unwrap_or("");
    ELEMENTS.iter().enumerate().map(|(index, name)| (*name, kind(index))).collect()
}

/// makes them better by a piece of gear or a passive skill.
fn better(resists: &mut [(&'static str, &'static str)], index: usize, kind: &'static str) {
    let rank = |kind| ["", "Weak", "Resist", "Null", "Repel", "Drain"].iter().position(|known| *known == kind).unwrap_or(0);
    if let Some((_, old)) = resists.get_mut(index).filter(|(_, old)| rank(kind) > rank(old)) {
        *old = kind;
    }
}

/// some passive skills stand against an element.
fn by_skills(guest: &Guest, resists: &mut [(&'static str, &'static str)], skills: impl Iterator<Item = u32>) {
    for at in skills.filter_map(|id| passive(guest, id)) {
        let effect = guest.word(at + 56).unwrap_or(0);
        if effect >> 6 & 31 == 5 {
            better(resists, (effect >> 11 & 31) as usize, ["", "Resist", "Null", "Repel", "Drain"].get((effect >> 16 & 15) as usize).unwrap_or(&""));
        }
    }
}

const STATS: [&str; 5] = ["St", "Dx", "Ma", "Ag", "Lu"];

fn stats(guest: &Guest, at: u32) -> Option<Vec<(&'static str, u32, u32)>> {
    STATS.iter().enumerate().map(|(index, name)| guest.half(at + 2 * index as u32).map(|value| (*name, value, value))).collect()
}

fn about_flynn(guest: &Guest, state: u32) -> Option<About> {
    let member = flynn(guest, state)?;
    // what each level needs, of which the experience since the last one is taken off
    let next = guest.table(9, 1, 4).filter(|(_, levels)| u32::from(member.level) <= *levels).and_then(|(table, _)| guest.word(table + 4 * (u32::from(member.level) - 1))?.checked_sub(guest.word(state + 0xC0)?));
    // light does nothing to him from the start. his gear adds the rest
    let mut resists = resists(|index| Some(if index == 6 { 1 << 10 } else { 0 }));
    for at in (3..7).filter_map(|slot| piece(guest, guest.half(state + 0x90 + 2 * slot)?)) {
        for (index, (_, kind)) in self::resists(|index| guest.half(at + 116 + 2 * index)).into_iter().enumerate() {
            better(&mut resists, index, kind);
        }
    }
    by_skills(guest, &mut resists, (0..8).filter_map(|slot| guest.half(state + 0xC4 + 2 * slot)));
    let mut stats = stats(guest, state + 0xB0)?;
    for (slot, name) in [(0, "Sword"), (1, "Gun")] {
        if let Some(power) = piece(guest, guest.half(state + 0x90 + 2 * slot)?).and_then(|at| guest.half(at + 84)) {
            stats.push((name, power, power));
        }
    }
    Some(About { member, next, resists, stats, ..About::default() })
}

fn about_demon(guest: &Guest, state: u32, index: u32) -> Option<About> {
    let member = demon(guest, state, index)?;
    let at = state + index * DEMON;
    let (kinds, count) = guest.table(0, 0, 148)?;
    let kind = kinds + 148 * u32::from(member.face);
    let (races, race_count) = guest.table(1, 0, 40)?;
    let race = guest.byte(kind + 2)?;
    if u32::from(member.face) >= count || race >= race_count {
        return None;
    }
    let mut resists = resists(|index| guest.half(kind + 108 + 2 * index));
    by_skills(guest, &mut resists, (0..8).filter_map(|slot| guest.half(at + 0x150 + 2 * slot)));
    // shortcut: what a demon needs for its next level is not among the tables known so far, so it is not told
    Some(About { member, kind: guest.text(races + 40 * race, 16)?, resists, stats: stats(guest, at + 0x12E)?, ..About::default() })
}

/// the party with those in stock, as the game has them on its cards.
struct Stock {
    order: Vec<Option<u32>>,
    chosen: Option<usize>,
    source: Option<usize>,
    sort: Option<usize>,
    /// whom the thing being used can go to, or who can be moved.
    fits: u32,
    /// it goes to all of them.
    group: bool,
    phase: u32,
}

/// places are the party's four and then the stock. swap is for a fight, which has no main menu.
fn stock(guest: &Guest, state: u32, mode: u32, swap: bool) -> Option<Stock> {
    let grid = guest.at(GRID)?;
    let get = |at: u32| guest.word(grid + at);
    let phase = get(0x1C)?;
    let room = guest.byte(state + 0x9197)?;
    if !(1..=24).contains(&room) || !matches!(phase, 0 | 4 | 6 | 8 | 10 | 15 | 18..=21) {
        return None;
    }
    let sort = if phase == 15 { Some(sort_row(guest)?).filter(|row| *row < PEOPLE.len()) } else { None };
    let small = get(0x40)? >> 16 & 0xFF != 0;
    let order = (0..room).map(|place| Some(get(0x738 + 8 * place)?).map(|id| (id < 24).then_some(id))).collect::<Option<Vec<_>>>()?;
    let cell = |at: u32, party: bool| -> Option<usize> {
        let (row, column) = (get(at + 0x20)?.checked_add(get(at + 0x24)?)?, get(at + 0x48)?);
        if row > 6 || column > 3 {
            return None;
        }
        if party && row == 0 {
            return Some(column as usize);
        }
        let place = (row - u32::from(party)) * 4 + column;
        // large cards have a second page
        let place = if !small && room > 12 { place + 12 * get(0x2C)?.min(1) } else { place };
        (place < room).then_some(place as usize + 4)
    };
    let stage = if (swap || mode == 24) && sort.is_some() { get(0x24)? } else { phase };
    let picked = || {
        let party = get(0x670)?;
        if (1..4).contains(&party) { Some(party as usize) } else { Some(get(0x674)? as usize + 4).filter(|place| *place < room as usize + 4) }
    };
    let (chosen, source) = match stage {
        8 | 19 => {
            let at = if small { 0xA6C } else { 0xA08 };
            // 6 and 7 are of a grid that has its cursor
            (if matches!(get(at)?, 6 | 7) { cell(at, true) } else { None }, None)
        }
        18 => (picked(), None),
        6 => (cell(if small { 0x9A4 } else { 0x940 }, false), picked()),
        4 => (Some(get(0x924)? as usize).filter(|place| *place < 4), Some(get(0x674)? as usize + 4)),
        _ => (None, None),
    };
    let mut fits = 0;
    for place in 0..4 {
        fits |= u32::from(guest.byte(grid + 0x678 + place)? != 0) << place;
    }
    for place in 0..room {
        fits |= u32::from(order[place as usize].is_some() && get(0x73C + 8 * place)? & 0xFFFF != 0) << (place + 4);
    }
    Some(Stock { order, chosen, source, sort, fits, group: matches!(phase, 10 | 20), phase })
}

/// somebody of the party or in stock: to look at, to use something on, to call or to send away.
pub(super) fn people(guest: &Guest, state: u32, mode: u32, swap: bool) -> Option<Menu> {
    let stock = stock(guest, state, mode, swap)?;
    let sheet = guest.at(SHEET)?;
    let who = |place: usize| -> Option<u32> {
        match place {
            0 => None,
            1..=3 => guest.byte(state + 0x9193 + place as u32).filter(|index| *index < 24),
            _ => stock.order.get(place - 4).copied().flatten(),
        }
    };
    let about = match stock.chosen {
        Some(0) => about_flynn(guest, state),
        Some(place) => who(place).and_then(|index| about_demon(guest, state, index)),
        None => None,
    };
    // the pages of one's sheet lie over the cards
    if guest.byte(sheet + 0x3FC)? != 0 && guest.word(guest.at(GRID)? + 0x24)? == 21 {
        return sheet_page(guest, state, about);
    }
    if matches!(stock.phase, 0 | 21) || matches!(guest.word(sheet + 0x400)?, 1 | 2) {
        return None;
    }
    let choosing = matches!(mode, 11 | 15) || matches!(stock.phase, 4 | 6);
    let cells = (0..4 + stock.order.len()).map(|place| {
        let mut member = if place == 0 { flynn(guest, state) } else { who(place).and_then(|index| demon(guest, state, index)) }?;
        let fits = stock.fits >> place & 1 != 0;
        member.lit = stock.group && fits;
        let away = place > 3 && (1..4).any(|party| who(party) == who(place));
        Some(Cell { member, note: if away { "Party".into() } else { String::new() }, dim: (choosing && !fits) || (away && mode != 20) })
    });
    let grid = Grid { cells: cells.collect(), party: true, chosen: stock.chosen, source: stock.source, first: 0 };
    let title = match mode {
        11 | 15 => "Use on",
        24 => "Summon",
        25 => "Delete",
        _ => "",
    };
    let help = match (&about, mode) {
        (Some(_), 20 | 24 | 25 | 26) => habits(guest),
        _ => hint(guest),
    };
    let popup = stock.sort.map(|row| List::of("Sort by", PEOPLE.iter().copied(), row));
    Some(Menu { title: title.into(), aside: true, about, grid: Some(grid), help, popup, ..Menu::default() })
}

/// how the one shown attacks, and which conditions do not take. the game fills these words in with the sheet.
fn habits(guest: &Guest) -> String {
    let word = |slot: u32| guest.text(0x4D_FC08 + 96 * slot, 96).unwrap_or_default().trim().to_owned();
    let (hits, kind, target) = (word(3), word(4), word(5));
    let attack = if [&hits, &kind, &target].iter().any(|word| word.is_empty()) { String::new() } else { format!("Attack: {kind}, {hits} hit(s), {target}") };
    format!("{}\n{attack}", word(7))
}

/// the skills, gear, past or story of the one whose sheet it is.
fn sheet_page(guest: &Guest, state: u32, about: Option<About>) -> Option<Menu> {
    let sheet = guest.at(SHEET)?;
    if matches!(guest.word(sheet + 0x400)?, 1 | 2) {
        return None;
    }
    let kind = guest.half(sheet + 0x47E)?;
    let hero = kind == 0xFFFF;
    let about = match about {
        None if hero => about_flynn(guest, state),
        // the skills of all have only the demon's kind to go by
        None => (0..24).find(|index| guest.half(state + index * DEMON + 0x162) == Some(kind)).and_then(|index| about_demon(guest, state, index)),
        about => about,
    };
    let page = Menu { aside: true, about, ..Menu::default() };
    Some(match guest.byte(sheet + 0x3FC)? {
        1 => {
            let (rows, help) = known_skills(guest, state, sheet, hero)?;
            let row = guest.word(sheet + 0x4F4)? as usize;
            let help = if rows.is_empty() { "No skills yet.".into() } else { help };
            Menu { title: "Skills".into(), total: rows.len(), row: row.min(rows.len().saturating_sub(1)), rows, help, ..page }
        }
        2 if hero => {
            let names = ["Sword", "Gun", "Bullet", "Head", "Upper Body", "Lower Body", "Accessory"];
            let chosen = guest.word(sheet + 0x584)? as usize;
            let (mut rows, mut row, mut help) = (Vec::new(), 0, String::new());
            for (slot, name) in names.iter().enumerate() {
                let id = guest.half(state + 0x90 + 2 * slot as u32)?;
                let Some(at) = piece(guest, id) else { continue };
                if slot == chosen {
                    row = rows.len();
                    help = description(guest, id, at).unwrap_or_default();
                }
                rows.push(Row { text: guest.text(at, 32)?, owner: (*name).into(), detail: strength(guest, at)?, ..Row::default() });
            }
            Menu { title: "Equipment".into(), total: rows.len(), rows, row, help, ..page }
        }
        4 if !hero => {
            let count = guest.half(sheet + 0x2230)?.min(1280);
            let first = guest.word(sheet + 0x2260)?.min(320);
            let chosen = guest.word(sheet + 0x225C)? as usize * 4 + guest.word(sheet + 0x2284)? as usize;
            let (names, kinds) = guest.table(1, 1, 32)?;
            let mut cells = Vec::new();
            for index in (first * 4..count).take(24) {
                let at = sheet + 0xE30 + 4 * index;
                let (id, times) = (guest.half(at)?, guest.half(at + 2)?);
                let name = guest.text(names + 32 * Some(id).filter(|id| *id < kinds)?, 32)?;
                cells.push(Some(Cell { member: Member { face: id as u16, name, ..Member::default() }, note: format!("×{times}"), dim: false }));
            }
            let help = cells.get(chosen).and_then(|cell| Some(cell.as_ref()?.member.name.clone())).unwrap_or_default();
            let popup = if guest.word(sheet + 0x400)? == 20 { Some(List::of("Sort by", ["Race", "Summons", "Level", "Alphabetic"], sort_row(guest)?)) } else { None };
            Menu { title: "Fused from".into(), grid: Some(Grid { cells, party: false, chosen: Some(chosen), source: None, first: first as usize }), help, popup, ..page }
        }
        5 if !hero => Menu { title: "Profile".into(), text: story(guest, kind, guest.word(sheet + 0x22CC)?)?, ..page },
        _ => return None,
    })
}

fn known_skills(guest: &Guest, state: u32, sheet: u32, hero: bool) -> Option<(Vec<Row>, String)> {
    let count = guest.word(sheet + 0x4F0)?.min(8);
    let chosen = guest.word(sheet + 0x4F4)?;
    let ids = (0..count).map(|slot| guest.half(sheet + 0x482 + 2 * slot)).collect::<Option<Vec<_>>>()?;
    let help = ids.get(chosen as usize).and_then(|id| skill_help(guest, *id)).unwrap_or_default();
    Some((skill_rows(guest, state, &ids, hero)?, help))
}

fn skill_rows(guest: &Guest, state: u32, ids: &[u32], hero: bool) -> Option<Vec<Row>> {
    let cheaper = if hero { 0 } else { smoother(guest, state)? };
    let row = |id: &u32| match id {
        0 | 0xFFFF => Some(Row { text: "-".into(), dim: true, ..Row::default() }),
        id => {
            let (name, cost) = skill(guest, *id, hero.then_some(state), cheaper)?;
            Some(Row { text: name, detail: if *id > 400 { "Passive".into() } else { format!("{cost} MP") }, ..Row::default() })
        }
    };
    ids.iter().map(row).collect()
}

/// a demon's story, from the line that is on top.
fn story(guest: &Guest, kind: u32, first: u32) -> Option<Vec<Vec<(String, bool)>>> {
    let entry = 0x49_3830 + 16 * 64;
    let file = guest.at(entry)?;
    let at = file + 32 + 16 * kind;
    if guest.word(file + 4)? != u32::from_le_bytes(*b"MSG2") || kind >= guest.word(file + 16)? || guest.word(at)? != kind {
        return None;
    }
    let (length, offset) = (guest.word(at + 4)?.min(8192), guest.word(at + 8)?);
    if offset.checked_add(length)? > guest.word(entry + 4)? {
        return None;
    }
    let codes = (0..length / 2).map(|index| guest.half(file + offset + 2 * index).map(|code| u32::from((code as u16).swap_bytes()))).collect::<Option<Vec<_>>>()?;
    Some(lines(&codes).into_iter().skip(first as usize).take(12).collect())
}

// ---- saving and loading ----

fn files(guest: &Guest) -> Option<Menu> {
    let files = guest.at(FILES)?;
    let phase = guest.word(files + 8)?;
    let row = guest.word(files + 0x18)? as usize;
    let title = *["Save", "Load"].get(guest.word(files + 0x34)? as usize)?;
    if !matches!(phase, 2 | 5 | 8) || row >= 2 {
        return None;
    }
    let mut saves = Vec::new();
    for slot in 0..2 {
        let at = files + 0x24C + 128 * slot;
        let mut save = Save::default();
        if guest.byte(files + 0x34C + slot)? != 0 {
            let seconds = guest.word(at + 0x50)?;
            save = Save {
                name: guest.text(at, 16)?,
                level: guest.byte(at + 0x4C)? as u16,
                place: place(guest, guest.half(at + 0x58)?, guest.half(at + 0x5A)?).unwrap_or_default(),
                time: format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60),
                faces: std::iter::once(0).chain((0..3).filter_map(|index| guest.half(at + 0x5C + 2 * index)).filter(|kind| (1..1200).contains(kind)).map(|kind| kind as u16)).collect(),
            };
        }
        saves.push(save);
    }
    let popup = answers(guest);
    let busy = phase != 2 && popup.is_none();
    let help = if phase == 2 { hint(guest) } else { String::new() };
    let keys = if busy && message(guest).is_some() { vec![('A', "Next")] } else { keys(guest) };
    let money = guest.at(CAMP).and(guest.at(STATE)).and_then(|state| macca(guest, state));
    Some(Menu { whole: true, title: title.into(), saves, row, total: 2, help, keys, popup, money, ..Menu::default() })
}

fn place(guest: &Guest, map: u32, part: u32) -> Option<String> {
    let (table, count) = guest.table(46, 2, 44)?;
    let at = (0..count.min(256)).map(|index| table + 44 * index).find(|at| guest.half(at + 32) == Some(map))?;
    let more = (0..175).map(|index| 0x44_8E18 + 92 * index).find(|at| guest.word(*at) == Some(map) && guest.word(at + 4) == Some(part));
    let more = more.and_then(|at| guest.text(at + 28, 64)).unwrap_or_default();
    Some(format!("{} {more}", guest.text(at, 32)?).trim().to_owned())
}

// ---- after a fight ----

/// points to give to Flynn's strength and the rest after a new level.
fn growth(guest: &Guest) -> Option<Menu> {
    let result = guest.at(RESULT)?;
    let state = guest.at(STATE)?;
    let phase = guest.word(result + 0x3534)?;
    if guest.word(result + 0x352C)? != 10 || !matches!(phase, 2..=4) {
        return None;
    }
    let (count, index) = (guest.word(result + 0xCF74)?, guest.word(result + 0xCF78)?);
    if count > 25 || index >= count {
        return None;
    }
    let record = result + 0x3654 + 0x620 * index;
    if guest.byte(record)? != 255 {
        return None;
    }
    let (left, row) = (guest.word(result + 0xCFCC)?, guest.word(result + 0xCFF4)? as usize);
    if row >= 5 || left > 99 {
        return None;
    }
    let mut about = about_flynn(guest, state)?;
    about.stats.truncate(5);
    for (index, (_, old, _)) in about.stats.iter_mut().enumerate() {
        *old = guest.half(record + 0x16 + 14 + 2 * index as u32)?;
    }
    about.stat = Some(row);
    let popup = answers(guest);
    Some(Menu { whole: true, aside: true, title: format!("Points left   {left}"), about: Some(about), help: hint(guest), keys: keys(guest), popup, ..Menu::default() })
}

/// a demon learns, or teaches Flynn some of what it knows. what is said about it stays in the game's own bubble.
fn lesson(guest: &Guest) -> Option<Menu> {
    let result = guest.at(RESULT)?;
    let (stage, phase) = (guest.word(result + 0x352C)?, guest.word(result + 0x3534)?);
    if !matches!(stage, 11 | 13 | 14 | 15 | 17) {
        return None;
    }
    let state = guest.at(STATE)?;
    let popup = answers(guest);
    let page = Menu { keys: keys(guest), aside: true, ..Menu::default() };
    if stage != 17 {
        let sheet = guest.at(SHEET)?;
        if guest.byte(sheet + 0x3FC)? != 1 {
            return popup.map(|popup| Menu { over: Over::Scene, popup: Some(popup), ..Menu::default() });
        }
        let (rows, help) = known_skills(guest, state, sheet, false)?;
        let row = guest.word(sheet + 0x4F4)? as usize;
        return Some(Menu { title: "Skills".into(), total: rows.len(), row: row.min(rows.len().saturating_sub(1)), rows, help, popup, ..page });
    }
    let index = guest.byte(result + 0x3654 + 0x620 * guest.word(result + 0xCF78)?.min(24))?;
    if index >= 24 || matches!(phase, 0 | 1 | 20) {
        return popup.map(|popup| Menu { over: Over::Scene, popup: Some(popup), ..Menu::default() });
    }
    let window = result + 0xD04C;
    let teacher = demon(guest, state, index)?;
    let ids = |at: u32, count: u32| (0..count.min(8)).map(|slot| guest.half(at + 2 * slot)).collect::<Option<Vec<_>>>();
    let offered = ids(state + DEMON * index + 0x150, guest.word(window + 0x74)?)?;
    let taken = ids(window + 0xC8, guest.word(window + 0x10)?)?;
    let (from, to) = (guest.word(window + 0x84)? as usize, guest.word(window + 0x20)? as usize);
    if from >= offered.len() || to >= taken.len() {
        return None;
    }
    let putting = phase == 3;
    let help = skill_help(guest, if putting { taken[to] } else { offered[from] }).unwrap_or_default();
    let theirs = List { title: teacher.name, rows: skill_rows(guest, state, &offered, false)?, row: from };
    let his = List { title: flynn(guest, state)?.name, rows: skill_rows(guest, state, &taken, true)?, row: to };
    let (at, beside) = if putting { (his, theirs) } else { (theirs, his) };
    Some(Menu { aside: false, title: at.title, total: at.rows.len(), rows: at.rows, row: at.row, beside: Some(beside), help, popup, ..page })
}

// ---- apps, quests, shops and places ----

fn apps(guest: &Guest) -> Option<Menu> {
    let apps = guest.at(APPS)?;
    let mode = guest.word(apps + 8)?;
    if !matches!(mode, 3..=7) {
        return None;
    }
    let state = guest.at(STATE)?;
    let (row, first, total) = (guest.word(apps + 0x30)?, guest.word(apps + 0x34)?, guest.word(apps + 0x2A8)?);
    if total > 141 || row >= 10 || first.checked_add(row)? >= total {
        return None;
    }
    let (table, count) = guest.table(11, 0, 64)?;
    let mut rows = Vec::new();
    for place in first..total.min(first + 10) {
        let id = guest.word(apps + 0x74 + 4 * place)?;
        let at = (0..count.min(141)).map(|index| table + 64 * index).find(|at| guest.half(at + 32) == Some(id))?;
        let owned = guest.byte(state + 0x981E + id / 8)? >> (id % 8) & 1 != 0;
        rows.push(Row { text: guest.text(at, 32)?, detail: if owned { "Owned".into() } else { format!("{} AP", guest.half(at + 38)?) }, dim: owned, ..Row::default() });
    }
    let popup = match mode {
        6 => Some(List::of("Sort by", ["Type", "Obtained Points", "Obtained", "Alphabetic"], sort_row(guest)?)),
        _ => answers(guest),
    };
    let points = guest.word(state + 0x9870)?;
    let help = hint(guest);
    Some(Menu { whole: true, title: "Apps".into(), rows, row: row as usize, first: first as usize, total: total as usize, help, keys: keys(guest), popup, money: Some((points, "App Points")), party: everybody(guest, state)?, ..Menu::default() })
}

fn quests(guest: &Guest) -> Option<Menu> {
    let quests = guest.at(QUESTS)?;
    let state = guest.at(STATE)?;
    let phase = guest.word(quests + 4)?;
    if !matches!(phase, 2 | 4 | 5 | 30) || (phase != 2 && phase != 30 && guest.word(quests + 0xC)? == 29) {
        return None;
    }
    let main = guest.word(quests + 0x5C4)? == 1;
    let (cursor, list, slot) = if main { (quests + 0x5FC, quests + 0x6C4, 27) } else { (quests + 0x660, quests + 0x78A, 28) };
    if !matches!(guest.word(cursor)?, 6 | 7) {
        return None;
    }
    let (total, row, first) = (guest.word(cursor + 28)?, guest.word(cursor + 32)?, guest.word(cursor + 36)?);
    if total > 130 || row >= 10 || first.checked_add(row)? >= total {
        return None;
    }
    let (table, count) = guest.table(slot, 0, 436)?;
    let taken = guest.half(state + 0xC1E4)?;
    let mut rows = Vec::new();
    let mut chosen = None;
    for place in first..total.min(first + 10) {
        let id = guest.half(list + 2 * place)?;
        let at = (0..count.min(256)).map(|index| table + 436 * index).find(|at| guest.half(*at) == Some(id))?;
        let flags = guest.word(state + 0xBBA4 + 4 * id.min(230))?;
        if place == first + row {
            chosen = Some((at, flags));
        }
        let status = match () {
            _ if flags & 8 != 0 => "Done",
            _ if main && flags & 0x40 != 0 => "On hold",
            _ if main && flags & 2 != 0 => "Active",
            _ if id == taken => "Taken",
            _ if flags & 32 != 0 => "New",
            _ => "",
        };
        rows.push(Row { text: guest.text(at + 8, 48)?, detail: status.into(), dim: flags & 8 != 0, ..Row::default() });
    }
    let (at, flags) = chosen?;
    let brief = guest.word(quests + 0x5C8)? == 1;
    let line = |name: &str, text: String| vec![(format!("{name}   "), true), (text, false)];
    let mut text = Vec::new();
    text.extend(guest.text(at + 184, 48).filter(|name| !name.is_empty()).map(|name| line("Client", name)));
    text.extend(reward(guest, at, flags & 8 != 0).map(|reward| line("Reward", reward)));
    text.extend(said(guest, quests + 0x5D8).map(|task| line("Task", plain(task).join(" "))));
    text.push(Vec::new());
    match tally(guest, state, at, taken).filter(|_| !main && brief) {
        Some(tally) => text.push(vec![(tally, false)]),
        None => text.extend(said(guest, quests + if main && brief { 0x5DC } else { 0x5D4 })?),
    }
    let popup = match phase {
        30 => Some(List::of("Sort by", ["Time", "Type", "Difficulty", "Incomplete", "Repeatable"], sort_row(guest)?)),
        _ => answers(guest),
    };
    Some(Menu { whole: true, title: if main { "Main Quests" } else { "Challenge Quests" }.into(), rows, row: row as usize, first: first as usize, total: total as usize, text, help: hint(guest), keys: keys(guest), popup, ..Menu::default() })
}

/// how much of a hunt or a delivery is done.
fn tally(guest: &Guest, state: u32, at: u32, taken: u32) -> Option<String> {
    let (target, need) = (guest.half(at + 366)?, guest.half(at + 368)?);
    match guest.half(at + 364)? {
        1 => Some(format!("{}   {} / {need}", thing_name(guest, target)?, guest.half(state + 0x9874 + 2 * target.checked_sub(831)?)?)),
        2 => {
            let (names, count) = guest.table(1, 1, 32)?;
            let name = guest.text(names + 32 * Some(target).filter(|kind| *kind < count)?, 32)?;
            let have = if guest.half(at)? == taken { guest.half(state + 0xC220)? } else { 0 };
            Some(format!("{name}   {have} / {need}"))
        }
        _ => None,
    }
}

fn reward(guest: &Guest, at: u32, again: bool) -> Option<String> {
    let at = at + if again && guest.half(at + 352)? != 0 { 352 } else { 340 };
    let (id, count) = (guest.half(at + 2)?, guest.half(at + 4)?);
    match guest.half(at)? {
        1 => Some(format!("{} ×{count}", thing_name(guest, id)?)),
        3 => Some(format!("{count} Macca")),
        4 => {
            let (table, sets) = guest.table(28, 1, 80)?;
            guest.text(table + 80 * Some(id).filter(|id| *id < sets)?, 48)
        }
        _ => None,
    }
}

fn shop(guest: &Guest) -> Option<Menu> {
    let shop = guest.at(guest.at(SHOP)? + 0x18)?;
    let state = guest.at(STATE)?;
    let (mode, phase) = (guest.word(shop + 4)?, guest.word(shop + 8)?);
    if !matches!(mode, 4..=11) {
        return None;
    }
    let part = guest.word(shop + 0x860)?;
    let sale = part == 8;
    let title = match part {
        8 => *["All Items", "Weapons", "Armor", "Items"].get(guest.word(shop + 0x864)? as usize)?,
        part => *["Sword", "Gun", "Bullet", "Head", "Upper Body", "Lower Body", "Accessory", "Items"].get(part as usize)?,
    };
    let grid = shop + 0x890 + 0x74 * part;
    let (shown, total, row, first) = (guest.word(grid + 16)?, guest.word(grid + 28)?, guest.word(grid + 32)?, guest.word(grid + 36)?);
    if !(1..=10).contains(&shown) || total > 1024 || row >= shown || first.checked_add(shown)? > total {
        return None;
    }
    let hard = !sale && guest.byte(state + 0x2_4BB0)? == 2;
    let (mut rows, mut help, mut price) = (Vec::new(), String::new(), 0);
    let mut chosen = 0;
    for place in first..first + shown {
        let at = shop + 0xC94 + 0x1002 * part + 4 * place;
        let (id, flags) = (guest.half(at)?, guest.half(at + 2)?);
        let (record, base) = wares(guest, id)?;
        let each = priced(guest.word(record + base + if sale { 4 } else { 0 })?, flags, hard)?;
        if place == first + row {
            help = description(guest, id, record).unwrap_or_default();
            (price, chosen) = (each, id);
        }
        let have = if id < 951 { format!("Have {}", guest.half(state + 0x9962 + 2 * id)?) } else { String::new() };
        rows.push(Row { text: guest.text(record, 32)?, owner: have, detail: each.to_string(), ..Row::default() });
    }
    // what Flynn would be with it
    let about = (part < 7).then(|| {
        let mut about = about_flynn(guest, state)?;
        let (old, new) = (worth(guest, guest.half(state + 0x90 + 2 * part)?), worth(guest, chosen));
        let named = ["St", "Dx", "Ma", "Ag", "Lu", "", "", ["Sword", "Gun"].get(part as usize).copied().unwrap_or("")];
        for (name, now, then) in &mut about.stats {
            if let Some(index) = named.iter().position(|known| known == name) {
                *then = now.saturating_add_signed(new[index] - old[index]);
            }
        }
        Some(about)
    });
    let amount = guest.word(shop + 0x868)?;
    let popup = match mode {
        8 => Some(List::of("Sort by", shop_sorts(sale, part).iter().copied(), sort_row(guest)?)),
        9..=11 => answers(guest).or_else(|| matches!(phase, 1 | 2 | 4..=6).then(|| List::of(if sale { "Sell" } else { "Buy" }, [format!("{amount}   for {} Macca", amount.saturating_mul(price))], 0))),
        _ => None,
    };
    let page = Menu { whole: true, title: title.into(), rows, row: row as usize, first: first as usize, total: total as usize, help, keys: keys(guest), popup, money: macca(guest, state), ..Menu::default() };
    Some(match about {
        Some(about) => Menu { aside: true, about: Some(about?), ..page },
        None => Menu { party: everybody(guest, state)?, ..page },
    })
}

/// the row of something in a shop, and where its price is there.
fn wares(guest: &Guest, id: u32) -> Option<(u32, u32)> {
    match id {
        1..=60 => {
            let (table, count) = guest.table(8, 1, 128)?;
            Some((table + 128 * Some(id - 1).filter(|index| *index < count)?, 120))
        }
        1351..=2050 => {
            let (table, count) = guest.table(8, 4, 48)?;
            Some(((0..count.min(800)).map(|index| table + 48 * index).find(|at| guest.half(at + 32) == Some(id))?, 44))
        }
        id => Some((piece(guest, id)?, 156)),
    }
}

/// a price with its discount, which the list has as a share of a hundred, and three times as much on the hardest.
fn priced(price: u32, flags: u32, hard: bool) -> Option<u32> {
    let price = if flags & 2 != 0 { price.checked_mul(flags >> 2 & 0xFF)? / 100 } else { price };
    price.checked_mul(if hard { 3 } else { 1 })
}

fn shop_sorts(sale: bool, part: u32) -> &'static [&'static str] {
    match (sale, part) {
        (true, _) => &["Item Type", "Price", "On Hand", "Effect"],
        (_, 7) => &["New Product", "Price", "Alphabetic", "Item Type", "On Hand"],
        _ => &["New Product", "Price", "Alphabetic", "Item Type", "On Hand", "Effect"],
    }
}

/// where to go in Mikado, and by a terminal.
fn town(guest: &Guest) -> Option<Menu> {
    let place = || {
        let town = guest.at(guest.at(TOWN)? + 8)?;
        let (total, row) = (guest.word(town + 0xBC)?, guest.word(town + 0xCC)?);
        if !matches!(guest.word(town + 0xAC)?, 6 | 7) || !(1..=20).contains(&total) || guest.word(town + 0x5C8)? != total || row >= total || keys(guest).is_empty() {
            return None;
        }
        let names = (0..total).map(|index| guest.text(guest.at(town + 0x5CC + 4 * index)?, 32).filter(|name| !name.is_empty())).collect::<Option<Vec<_>>>()?;
        Some((List::of("", names, row as usize), 0, total))
    };
    let terminal = || {
        let (terminal, grid) = (guest.at(0x43_2CE0)?, guest.at(SORT)?);
        if guest.word(terminal + 0x10)? != 6 || guest.word(grid + 0x744)? != 2 || guest.byte(grid + 0x74E)? != 2 {
            return None;
        }
        let (total, first, row) = (guest.word(grid + 0x754)?, guest.word(grid + 0x7AC)?, guest.word(grid + 0x7A8)?);
        if !(1..=20).contains(&total) || guest.word(terminal + 0x5E4)? != total || first >= total || row >= (total - first).min(10) {
            return None;
        }
        let name = |index: u32| {
            // the first one has the name the player gave it
            if guest.byte(grid + 0x758 + index)? == 61 { guest.text(guest.at(STATE)? + 0x1_F8E8, 24) } else { guest.text(guest.word(terminal + 0x594 + 4 * index)? + 6, 26) }
        };
        Some((List::of("Terminal", (first..total.min(first + 10)).map(name).collect::<Option<Vec<_>>>()?, row as usize), first, total))
    };
    let (list, first, total) = place().or_else(terminal)?;
    let state = guest.at(STATE)?;
    Some(Menu { title: list.title, rows: list.rows, row: list.row, first: first as usize, total: total as usize, help: hint(guest), keys: keys(guest), popup: answers(guest), party: everybody(guest, state)?, ..Menu::default() })
}

fn title(guest: &Guest) -> Option<Menu> {
    let task = guest.at(TITLE)?;
    let table = guest.at(0x49_3BD0)?;
    if guest.word(table)? != u32::from_le_bytes(*b"TBCR") || guest.word(task)? >> 16 != 0x20 {
        return None;
    }
    let mode = guest.word(task + 0x60)? & 0xFFFF;
    let (count, size, base) = match mode {
        1 => (4, 86, table + 0x30),
        0x101 => (3, 150, table + 0x1A0),
        _ => return None,
    };
    if guest.word(base - 16)? != u32::from_le_bytes(*b"TBL1") || guest.word(base - 12)? != count * size {
        return None;
    }
    let mut rows = (0..count).map(|index| guest.text(base + size * index, 22).map(Row::named)).collect::<Option<Vec<_>>>()?;
    let hints = (0..count).map(|index| guest.text(base + size * index + 22, size - 22)).collect::<Option<Vec<_>>>()?;
    let shown = guest.text(guest.at(HINTS)? + 0x4D0, 128)?;
    let row = if mode == 1 { guest.word(task + 8)? as usize } else { hints.iter().position(|text| *text == shown)? };
    if let Some(levels) = guest.at(0x44_E2D0).filter(|_| mode != 1) {
        for (index, row) in rows.iter_mut().enumerate() {
            row.detail = format!("{} / 10", guest.word(levels + 0x28 + 4 * index as u32)?);
        }
    }
    let help = hints.get(row)?.clone();
    Some(Menu { over: Over::Scene, popup: Some(List { title: String::new(), rows, row }), help, ..Menu::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_go_by_the_list_and_how_many_there_are() {
        // both have seven
        assert_eq!(commands(1, 7).unwrap().1[3], "Equip");
        assert_eq!(commands(5, 7).unwrap().1[3], "Head");
        assert_eq!(commands(3, 3).unwrap().1[0], "Expendable");
        assert_eq!(commands(9, 3).unwrap().1[0], "Save");
        assert!(commands(1, 3).is_none());
    }

    #[test]
    fn text_keeps_its_lines_and_marks_and_loses_the_speaker() {
        let wide = |text: &str| text.bytes().map(|letter| 0x8260 + u32::from(letter - b'A')).collect::<Vec<_>>();
        let codes = [vec![0xF812], wide("NAME"), vec![0], wide("TAKE"), vec![0x8140, 0xF804, 5], wide("IT"), vec![0xF804, 0, 0xF801], wide("NO"), vec![0xF802], wide("X")].concat();
        assert_eq!(lines(&codes), [vec![("TAKE ".to_owned(), false), ("IT".to_owned(), true)], vec![("NO".to_owned(), false)]]);
    }

    #[test]
    fn a_better_resistance_wins_and_a_worse_one_does_not() {
        // what Flynn's first uniform has, and then a skill
        let mut flynn = resists(|index| Some([0, 0, 0x0896, 0x17CE, 0, 0, 0x464, 0][index as usize]));
        better(&mut flynn, 2, "Resist");
        better(&mut flynn, 6, "Resist");
        assert_eq!(flynn.iter().map(|(_, kind)| *kind).collect::<Vec<_>>(), ["", "", "Resist", "Resist", "", "", "Null", ""]);
    }

    #[test]
    fn discounts_are_rounded_before_the_hardest_makes_them_dearer() {
        assert_eq!(priced(12760, 0x11A, false), Some(8932));
        assert_eq!(priced(15, 0x11A, true), Some(30));
        assert_eq!(priced(7330, 1, false), Some(7330));
    }
}
