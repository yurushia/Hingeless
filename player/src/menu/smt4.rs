//! Reads the menus of Shin Megami Tensei IV (USA) from its memory: the main menu with its lists, and fights.
//!
//! Where everything is comes from Masakado (MIT, see NOTICES.txt), whose authors worked it out: src/camp.rs,
//! status.rs, stock.rs, shop.rs, quest.rs, battle.rs, pages.rs, targets.rs and iv_art.rs there. Nothing here is ever
//! written to the game.

mod map;
mod pages;

pub(crate) use map::{Piece, Seen};

use std::collections::HashMap;
use std::sync::Arc;

use image::{imageops, RgbaImage};
use zakuro_core::memory::Memory;
use zakuro_fs::{data_archive::lz11_decompress, Title};
use zakuro_gpu::texture::{decode_etc1_texture, decode_texture, TextureFormat};
use zakuro_gpu::{Hidden, NO_TEXTURE};

use super::{Found, Hit, List, Member, Menu, Over, Row};

pub(super) const USA: u64 = 0x0004_0000_000E_5C00;

const CAMP: u32 = 0x43_DA90;
const HINTS: u32 = 0x43_DA2C;
const STATE: u32 = 0x43_E2AC;
const FIGHT: u32 = 0x43_9CA8;
const FILES: u32 = 0x44_DE2C;

/// one of Flynn's demons is this long in the state.
const DEMON: u32 = 0x604;

struct Guest<'a>(&'a Memory);

impl Guest<'_> {
    fn word(&self, at: u32) -> Option<u32> {
        self.0.plain_read32(at)
    }

    fn half(&self, at: u32) -> Option<u32> {
        Some(self.word(at & !3)? >> (8 * (at & 2)) & 0xFFFF)
    }

    fn byte(&self, at: u32) -> Option<u32> {
        Some(self.word(at & !3)? >> (8 * (at & 3)) & 0xFF)
    }

    /// what the word there points to, if it is in the game's own memory. pointers outlive what they point to.
    fn at(&self, at: u32) -> Option<u32> {
        self.word(at).filter(|to| to % 4 == 0 && matches!(to, 0x0800_0000..=0x0FFF_FFFF | 0x1400_0000..=0x1FFF_FFFF | 0x3000_0000..=0x3FFF_FFFF))
    }

    fn text(&self, at: u32, most: u32) -> Option<String> {
        let bytes = (0..most).map(|i| self.byte(at + i).map(|byte| byte as u8)).take_while(|byte| *byte != Some(0)).collect::<Option<Vec<u8>>>()?;
        Some(letters(&bytes))
    }

    /// a part of one of the game's tables: where it begins and how many rows it has.
    fn table(&self, number: u32, part: u32, row: u32) -> Option<(u32, u32)> {
        let entry = 0x49_3830 + 16 * number;
        let file = self.at(entry)?;
        let end = file.checked_add(self.word(entry + 4)?)?;
        if self.word(file)? != u32::from_le_bytes(*b"TBCR") || part >= self.word(file + 8)? {
            return None;
        }
        let head = file.checked_add(self.word(file + 4)?)?.checked_add(self.word(file + 12 + 4 * part)?)?;
        let size = self.word(head + 4)?;
        let fits = self.word(head)? == u32::from_le_bytes(*b"TBL1") && self.word(head + 8)? == row && head.checked_add(16)?.checked_add(size)? <= end;
        fits.then_some((head + 16, size / row))
    }
}

/// the game's letters, which are Shift-JIS and mostly the wide ones. only what the American game writes with.
fn letters(bytes: &[u8]) -> String {
    let mut text = String::new();
    let mut bytes = bytes.iter().copied();
    while let Some(byte) = bytes.next() {
        let letter = match byte {
            0x81 => match bytes.next().unwrap_or(0) {
                0x40 => ' ',
                0x41 | 0x43 => ',',
                0x44 | 0x42 => '.',
                0x46 => ':',
                0x47 => ';',
                0x48 => '?',
                0x49 => '!',
                0x5B..=0x5D | 0x7C => '-',
                0x5E => '/',
                0x60 => '~',
                0x65 | 0x66 => '\'',
                0x67 | 0x68 => '"',
                0x69 => '(',
                0x6A => ')',
                0x7B => '+',
                0x7D => '±',
                0x7E => '×',
                0x81 => '=',
                0x83 => '<',
                0x84 => '>',
                0x93 => '%',
                0x95 => '&',
                0x96 => '*',
                _ => '?',
            },
            0x82 => match bytes.next().unwrap_or(0) {
                digit @ 0x4F..=0x58 => (digit - 0x4F + b'0') as char,
                large @ 0x60..=0x79 => (large - 0x60 + b'A') as char,
                small @ 0x81..=0x9A => (small - 0x81 + b'a') as char,
                _ => '?',
            },
            0x83..=0x9F | 0xE0..=0xFC => {
                bytes.next();
                '?'
            }
            b'\n' | 0x20..=0x7E => byte as char,
            _ => continue,
        };
        text.push(letter);
    }
    text
}

/// what the game shows now, if there is a page for it here. moment is what the kit takes it for.
pub(super) fn read(memory: &Memory, moment: Option<&str>) -> Found {
    let guest = Guest(memory);
    match fight(&guest, moment) {
        Some(found) => found,
        None => pages::read(&guest).or_else(|| map::read(&guest).map(Found::Menu)).unwrap_or(Found::Nothing),
    }
}

/// the boxes, bars, letters and numbers of the game's own pages on the top screen. the tiles behind them, faders and
/// the pictures of people are not among them.
pub(super) fn boxes() -> Vec<Hidden> {
    const ANY: [f32; 2] = [-9.0, 9.0];
    let low = |texture, most| Hidden { bottom: false, texture, at: [ANY, ANY, ANY, [0.0, most]] };
    vec![low(NO_TEXTURE, 0.8), low((0xD, 256, 256), 0.2), low((8, 128, 512), 0.2), low((5, 64, 32), 0.2), low((4, 512, 128), 0.2), low((8, 256, 256), 0.2), low((8, 512, 128), 0.2), low((2, 128, 64), 0.2), low((5, 256, 256), 0.3)]
}

/// the words that go with a hit, and whether they are good ones.
const HIT_WORDS: [(&str, bool); 4] = [("Critical!", false), ("Weak!", false), ("Block!", true), ("Miss!", true)];

/// what the strip of buttons says at the foot of the bottom screen.
fn keys(guest: &Guest) -> Vec<(char, &'static str)> {
    let read = || {
        let root = guest.at(HINTS)?;
        if !matches!(guest.byte(root + 0x10)?, 1 | 2) || guest.byte(root + 0x4C4)? != 1 {
            return None;
        }
        (0..6).map(|slot| guest.word(root + 0x494 + 4 * slot)).collect::<Option<Vec<_>>>()
    };
    read().into_iter().flatten().filter_map(key).collect()
}

fn key(slot: u32) -> Option<(char, &'static str)> {
    let name = match slot >> 16 {
        0x01 => "OK",
        0x02 => "Back",
        0x03 => "Effects",
        0x04 => "Analyze",
        0x05 => "Auto",
        0x0B => "Sort",
        0x0C => "Sword",
        0x0D => "Gun",
        0x0E => "Bullet",
        0x0F => "Head",
        0x10 => "Body",
        0x11 => "Legs",
        0x12 => "Acc.",
        0x13 => "Current",
        0x14 => "Summon",
        0x15 => "Skill",
        0x16 => "Equip",
        0x18 => "History",
        0x19 => "Profile",
        0x1C => "All",
        0x23 => "Reg. All",
        0x24 => "Skip",
        0x27 => "Reset",
        0x28 => "Switch",
        0x2A => "Recs.",
        0x2B => "Fusion",
        0x2D => "Run Search",
        0x2E => "Info",
        0x2F => "Note",
        0x30 => "Brief",
        0x32 => "Give",
        0x35 => "Settle",
        0x36 => "All",
        0x37 => "Weapon",
        0x38 => "Armor",
        0x39 => "Items",
        0x40 => "Old",
        0x41 => "New",
        0x43 => "Equal",
        0x44 => "Change Skill",
        0x47 => "Allot",
        0x50 => "Quest",
        0x25 => "Next",
        0x2C => "Cancel",
        0x45 => "Learned",
        0x49 => "Attack",
        // closer and further away are of the game's own cards, which are not here
        _ => return None,
    };
    let button = ['A', 'B', 'X', 'Y', 'L', 'R'].get((slot & 0xFFFF).checked_sub(1)? as usize)?;
    Some((*button, name))
}

fn condition(bits: u32, hp: u32) -> Option<(&'static str, bool)> {
    let ill = [(0x20, "Poison"), (0x40, "Panic"), (0x80, "Sleep"), (0x100, "Bind"), (0x200, "Sick")];
    let ill = ill.iter().find(|(bit, _)| hp > 0 && bits & bit != 0).map(|(_, name)| (*name, false));
    ill.or((bits & 0x10 != 0).then_some(("Smirk", true)))
}

fn member(name: String, face: u32, level: u32, [hp, most_hp, mp, most_mp]: [u32; 4], bits: u32) -> Option<Member> {
    let sound = most_hp > 0 && hp <= most_hp && mp <= most_mp && !name.is_empty();
    sound.then(|| Member { face: face as u16, name, level: level as u16, hp: [hp as u16, most_hp as u16], mp: [mp as u16, most_mp as u16], condition: condition(bits, hp), lit: false, hits: Vec::new() })
}

fn flynn(guest: &Guest, state: u32) -> Option<Member> {
    let numbers = [guest.half(state + 0xBA)?, guest.half(state + 0xAC)?, guest.half(state + 0xBC)?, guest.half(state + 0xAE)?];
    member(guest.text(state + 0xDC, 16)?, 0, guest.byte(state + 0x106)?, numbers, guest.half(state + 0x102)?)
}

fn demon(guest: &Guest, state: u32, index: u32) -> Option<Member> {
    if index >= 24 {
        return None;
    }
    let at = state + index * DEMON;
    let kind = guest.half(at + 0x162)?;
    let (names, count) = guest.table(1, 1, 32)?;
    if kind == 0 || kind >= count {
        return None;
    }
    let numbers = [guest.half(at + 0x146)?, guest.half(at + 0x12A)?, guest.half(at + 0x148)?, guest.half(at + 0x12C)?];
    member(guest.text(names + kind * 32, 32)?, kind, guest.byte(at + 0x164)?, numbers, guest.half(at + 0x160)?)
}

/// those who fight, with their places, as one can be free.
fn party(guest: &Guest, state: u32) -> Option<Vec<(u32, Member)>> {
    let mut party = vec![(0, flynn(guest, state)?)];
    for place in 1..4 {
        party.extend(demon(guest, state, guest.byte(state + 0x9193 + place)?).map(|member| (place, member)));
    }
    Some(party)
}

/// which of the party's cards something belongs to, by where the game puts it on the bottom screen. a second hit has a
/// place of its own.
fn card(x: f32, y: f32) -> Option<usize> {
    let place = (0.0..316.0).contains(&x).then_some(x as usize / 79)?;
    let second = (y == 81.0 && x == 39.0 + 79.0 * place as f32) || (y == 128.0 && x == 54.0 + 79.0 * place as f32);
    ((90.0..=120.0).contains(&y) || second).then_some(place)
}

/// what the party is being hit or healed by, from the numbers and words that fly over the game's own cards.
fn hits(base: u32, word: impl Fn(u32) -> Option<u32>) -> Vec<(usize, Hit)> {
    let float = |at| word(at).map(f32::from_bits);
    let faded = |at| float(at + 0x20).filter(|fade| *fade > 0.0 && *fade <= 1.0);
    // in use, on the bottom screen, and a picture that is shown
    let live = |at, flags| word(at) == Some(21) && word(at + flags).map(|flags| flags & 0xFFFF) == Some(1);
    let mut hits = Vec::new();
    for at in (0..16).map(|index| base + 0x8208 + 0x400 * index).filter(|at| live(*at, 0x124)) {
        let read = || {
            let (sign, unit, good) = match (word(at + 4)?, word(at + 0x90)?) {
                (1000, 1002) => ('-', "", false),
                (1001, 1004) => ('+', "", true),
                (1056, 1003) => ('-', " MP", false),
                (1057, 1005) => ('+', " MP", true),
                _ => return None,
            };
            let amount = word(at + 0x13C).filter(|amount| (1..=99999).contains(amount))?;
            Some((card(float(at + 0x118)?, float(at + 0x11C)?)?, Hit { text: format!("{sign}{amount}{unit}"), good, fade: faded(at)? }))
        };
        hits.extend(read());
    }
    for at in (0..16).map(|index| base + 0xBF4C + 0xA0 * index).filter(|at| live(*at, 0x98)) {
        let read = || {
            let (text, good) = *HIT_WORDS.get(word(at + 4)?.checked_sub(1006)? as usize)?;
            Some((card(float(at + 0x8C)?, float(at + 0x90)?)?, Hit { text: text.into(), good, fade: faded(at)? }))
        };
        hits.extend(read());
    }
    hits
}

// ---- skills ----

/// the row of an active skill. passive ones have a table of their own.
fn record(guest: &Guest, id: u32) -> Option<u32> {
    let (table, count) = guest.table(4, 0, 104)?;
    (1..=count).contains(&id).then(|| table + (id - 1) * 104)
}

fn passive(guest: &Guest, id: u32) -> Option<u32> {
    let (table, count) = guest.table(4, 1, 60)?;
    Some(table + 60 * id.checked_sub(401).filter(|index| *index < count)?)
}

/// its name, and what it costs Flynn, or a demon.
fn skill(guest: &Guest, id: u32, hero: Option<u32>, cheaper: u32) -> Option<(String, u32)> {
    let at = if id > 400 { passive(guest, id)? } else { record(guest, id)? };
    if guest.half(at + 32)? != id {
        return None;
    }
    let name = guest.word(0x44_6548 + 4 * id).filter(|at| (0x10_0000..0x43_0000).contains(at))?;
    let full = if id > 400 { 0 } else { guest.byte(at + 34)? };
    let cost = match hero {
        _ if full == 0 => 0,
        None => full.saturating_sub(cheaper).max(1),
        Some(state) => {
            let rank = (0..8).find(|slot| guest.half(state + 0xC4 + 2 * slot) == Some(id)).and_then(|slot| guest.byte(state + 0xD4 + slot)).unwrap_or(0).saturating_sub(1);
            let fixed = guest.word(at + 56)? >> 31 != 0;
            if fixed { full } else { ranked(full, rank, |step| guest.half(at + 88 + 2 * step))? }
        }
    };
    Some((guest.text(name, 48)?, cost))
}

/// Flynn's skills get better with each rank, and some of the steps make them cheaper.
fn ranked(full: u32, rank: u32, step: impl Fn(u32) -> Option<u32>) -> Option<u32> {
    let mut cost = full;
    for index in 0..rank.min(8) {
        match step(index)? {
            step if step & 0xFF == 0 => break,
            step if step & 0xFF == 4 => cost = cost.saturating_sub(step >> 8),
            _ => {}
        }
    }
    Some(cost.max(1))
}

/// how much less demons pay, by the Skill Smoothers bought.
fn smoother(guest: &Guest, state: u32) -> Option<u32> {
    let owned = guest.byte(state + 0x981F)? >> 4;
    if owned == 0 {
        return Some(0);
    }
    let (apps, count) = guest.table(11, 0, 64)?;
    let rows = (0..count.min(141)).map(|index| apps + 64 * index);
    rows.filter(|at| guest.half(at + 32).is_some_and(|id| (12..=15).contains(&id) && owned & (1 << (id - 12)) != 0)).map(|at| guest.word(at + 56)).sum()
}

fn element(number: u32) -> Option<&'static str> {
    ["Phys", "Gun", "Fire", "Ice", "Elec", "Force", "Light", "Dark"].get(number as usize).copied().or((number == 17).then_some("Almighty"))
}

fn skill_help(guest: &Guest, id: u32) -> Option<String> {
    let (table, count) = guest.table(17, 1, 102)?;
    let at = table + id.checked_sub(1).filter(|index| *index < count)? * 102;
    if guest.half(at)? != id {
        return None;
    }
    let flags = record(guest, id).and_then(|at| guest.word(at + 40)).unwrap_or(0);
    let targets = ["1 enemy", "All enemies", "1 ally", "All allies", "Self", "Everyone", "Multi-enemies", "1 ally", "All allies"];
    let text = guest.text(at + 2, 100)?;
    let text = text.replace("<help_prm 15>", targets.get((flags >> 5 & 15) as usize)?).replace("<help_prm 14>", element(flags >> 12 & 31).unwrap_or(""));
    (!text.contains('<') && text != "Dummy").then_some(text)
}

/// what an expendable thing does. its text has places for whom it helps and how many can be carried.
fn description(guest: &Guest, id: u32, record: u32) -> Option<String> {
    let entry = 0x49_3830 + 15 * 16;
    let file = guest.at(entry)?;
    if guest.word(file + 4)? != u32::from_le_bytes(*b"MSG2") || id >= guest.word(file + 16)? {
        return None;
    }
    let at = file + 32 + 16 * id;
    let (length, offset) = (guest.word(at + 4)?, guest.word(at + 8)?);
    if guest.word(at)? != id || length > 512 || offset.checked_add(length)? > guest.word(entry + 4)? {
        return None;
    }
    let mut text = String::new();
    let mut place = 0;
    while place + 1 < length {
        let code = u32::from((guest.half(file + offset + place)? as u16).swap_bytes());
        place += 2;
        match code {
            0xFFFF => break,
            0xF801 => text.push('\n'),
            0xF87D => {
                let value = guest.half(file + offset + place)?;
                place += 2;
                match value {
                    0 if id <= 60 => {
                        let skill = guest.half(record + 98)?;
                        text += match () {
                            _ if skill != 0 => ["1 enemy", "all enemies", "1 ally", "all allies", "self"].get((guest.word(self::record(guest, skill)? + 40)? >> 5 & 7) as usize)?,
                            _ if guest.byte(record + 106)? & 128 != 0 => "all allies",
                            _ => "1 ally",
                        };
                    }
                    1 if id <= 60 => text += &guest.byte(record + 113)?.to_string(),
                    13 if id > 60 => text += "None",
                    _ if id > 60 => text += &gear_word(guest, record, value)?,
                    _ => return None,
                }
            }
            code if code >= 0xF800 => return None,
            code => text += &letters(&[(code >> 8) as u8, code as u8]),
        }
    }
    Some(text.trim().to_owned())
}

/// what the text of a piece of gear leaves open.
fn gear_word(guest: &Guest, record: u32, word: u32) -> Option<String> {
    Some(match word {
        2 => guest.half(record + 84)?.to_string(),
        3 => {
            let hits = guest.byte(record + 88)?;
            let (least, most) = (hits & 15, hits >> 4);
            if least == most { least.to_string() } else { format!("{least}~{most}") }
        }
        4 => element(guest.word(record + 84)? >> 20 & 31)?.into(),
        5 => match guest.byte(record + 89)? { 0 => "1 enemy", 1 => "All enemies", 6 => "Multi-enemies", _ => return None }.into(),
        6 => match guest.byte(record + 91)? { 0 => "None", 5 => "Poison", 6 => "Panic", 7 => "Sleep", 8 => "Bind", 9 => "Sick", _ => return None }.into(),
        7..=11 => match guest.byte(record + 90 + word)? as u8 as i8 { 0 => "±0".into(), more => format!("{more:+}") },
        12 => {
            let kinds = pages::resists(|index| guest.half(record + 116 + 2 * index));
            kinds.into_iter().filter(|(_, kind)| !kind.is_empty()).map(|(name, kind)| format!("{name} {kind}")).collect::<Vec<_>>().join("   ")
        }
        _ => return None,
    })
}

// ---- fights ----

const ORDERS: [&str; 8] = ["Skill", "DDS", "Item", "Talk", "Swap", "Flee", "Fusion", "Next"];

/// none when there is no fight.
fn fight(guest: &Guest, moment: Option<&str>) -> Option<Found> {
    let fight = guest.at(FIGHT)? + 0x54A0;
    if guest.at(fight)? != guest.at(0x43_5D90)? {
        return None;
    }
    let mode = guest.word(fight + 8)?;
    if let Some(menu) = pages::question(guest) {
        return Some(Found::Menu(menu));
    }
    // a demon talks, and nothing can be done but to read on
    let said = matches!(moment, Some("question" | "talk"));
    if (said && pages::message(guest).is_some()) || guest.at(HINTS).and_then(|root| guest.word(root + 0x498)) == Some(0x3B_0006) {
        return Some(Found::Menu(Menu { over: Over::Scene, ..Menu::default() }));
    }
    let state = guest.at(STATE)?;
    let page = match mode {
        // whom to look at: an enemy, or one of one's own
        4 => {
            let window = guest.at(0x43_DD24)?;
            let row = guest.word(window + 0x7A8)? as usize;
            let there = guest.word(window + 0x744)? == 2 && guest.word(window + 0x798)? == 2 && row < 2;
            there.then(|| Menu { over: Over::Fight, title: "Analyze".into(), rows: ["Enemy", "Demon"].map(Row::named).into(), row, total: 2, ..Menu::default() })
        }
        // shortcut: the game writes everybody's effects on the top screen, and where it keeps them is not known. until
        // then its own boxes stay
        2 => Some(Menu { over: Over::Scene, ..Menu::default() }),
        // the enemy's sheet is on the top screen
        6 => targets(guest, fight).map(|targets| Menu { over: Over::Scene, targets, ..Menu::default() }),
        7 => pages::people(guest, state, 20, false).map(|menu| Menu { whole: true, ..menu }),
        20 | 21 => pages::people(guest, state, 11, true).map(|menu| Menu { whole: true, ..menu }),
        26 => pages::people(guest, state, 26, true).map(|menu| Menu { whole: true, ..menu }),
        // shortcut: fusing in a fight has no page here, and shows the bottom screen's pieces. every other order goes through
        // these on its way too
        27 | 28 if fuses(guest, fight, state) == Some(true) => return Some(Found::Unread),
        _ => None,
    };
    if matches!(mode, 2 | 4 | 6 | 7 | 20 | 21 | 26) {
        return Some(page.map_or(Found::Between, |menu| Found::Menu(Menu { keys: keys(guest), ..menu })));
    }
    let mut party = party(guest, state)?;
    let actor = guest.word(fight + 0x1C)?;
    let mut menu = Menu { over: Over::Fight, raised: said, ..Menu::default() };
    if actor < 4 && matches!(mode, 1 | 8 | 10 | 12 | 18 | 19 | 34 | 35) {
        if let Some(turn) = turn(guest, fight, state, mode, actor) {
            // the party stands in a column here, and in a row in the game
            menu = Menu { raised: said, sideways: turn.sideways || mode == 34, ..turn };
        }
        menu.keys = if mode == 18 { Vec::new() } else { keys(guest) };
        let chosen = match mode {
            34 => guest.word(fight + 0x3B0).map(|place| 1u32.checked_shl(8 * place).unwrap_or(0)),
            35 => guest.word(fight + 0x41C),
            _ => Some(1 << (8 * actor)),
        };
        for (place, member) in &mut party {
            member.lit = chosen.is_some_and(|chosen| chosen >> (8 * *place) & 0xFF == 1);
        }
    } else if auto(guest) {
        menu.keys = vec![('B', "Stop")];
    }
    for (place, hit) in hits(guest.at(FIGHT)?, |at| guest.word(at)) {
        party.iter_mut().filter(|(slot, _)| *slot as usize == place).for_each(|(_, member)| member.hits.push(hit.clone()));
    }
    // the game puts the enemy's name where the party is here
    if menu.targets.is_empty() {
        menu.party = party.into_iter().map(|(_, member)| member).collect();
    }
    Some(Found::Menu(menu))
}

fn auto(guest: &Guest) -> bool {
    let strip = |root: u32| (0..6).map(|slot| guest.word(root + 0x494 + 4 * slot)).eq([0x51_0012, 0x51_0012, 0x51_0012, 0x51_0012, 0x2_0002, 0x51_0012].map(Some));
    guest.at(HINTS).is_some_and(|root| guest.byte(root + 0x4C4) == Some(1) && strip(root))
}

fn fuses(guest: &Guest, fight: u32, state: u32) -> Option<bool> {
    let actor = guest.word(fight + 0x1C).filter(|actor| *actor < 4)?;
    let rail = fight + actor * 0x64;
    Some(*orders(guest, fight, state, actor, guest.word(rail + 0x80)?)?.get(guest.word(rail + 0x90)? as usize)? == "Fusion")
}

fn turn(guest: &Guest, fight: u32, state: u32, mode: u32, actor: u32) -> Option<Menu> {
    let rail = fight + actor * 0x64;
    let names = orders(guest, fight, state, actor, guest.word(rail + 0x80)?)?;
    let row = guest.word(rail + 0x90)? as usize;
    let order = *names.get(row)?;
    if mode == 1 {
        let rows: Vec<_> = names.iter().map(|name| Row { text: (*name).into(), ..Row::default() }).collect();
        return Some(Menu { over: Over::Fight, total: rows.len(), rows, row, help: order_help(guest, order).unwrap_or_default(), sideways: true, ..Menu::default() });
    }
    let list = match order {
        "Skill" => fight_skills(guest, fight, state, actor)?,
        "Item" => fight_items(guest, fight, state)?,
        "Talk" => fight_talk(guest, fight, state)?,
        _ => return None,
    };
    let mut menu = Menu { over: Over::Fight, title: order.into(), ..list };
    if mode != 8 && mode != 10 && mode != 12 {
        // it is chosen, and now on whom
        let chosen = menu.rows.get(menu.row)?;
        menu.title = [chosen.text.as_str(), chosen.detail.as_str()].join("   ").trim().to_owned();
        menu.rows.clear();
        if mode == 19 {
            menu.targets = targets(guest, fight)?;
        }
    }
    Some(menu)
}

/// the commands a turn has, which change with the story and whose turn it is. count is how many the game shows.
fn orders(guest: &Guest, fight: u32, state: u32, actor: u32, count: u32) -> Option<Vec<&'static str>> {
    let place = guest.at(fight)?;
    let (rows, most) = guest.table(22, u32::from(actor != 0), 96)?;
    let tight = guest.word(place + 0x44A0)? & 0x4_0000 != 0;
    let learnt = |base: u32, bit: u32| Some(bit == 0 || guest.byte(base + bit / 8)? >> (bit % 8) & 1 != 0);
    let mut names = Vec::new();
    for at in (0..most.min(9)).map(|index| rows + 96 * index) {
        let id = guest.byte(at)?;
        let there = (1..=8).contains(&id)
            && guest.byte(at + 1)? == 1
            && learnt(state + 0xB9A4, guest.half(at + 0x5C)?)?
            && learnt(state + 0x981E, guest.half(at + 0x5E)?)?
            && !(tight && guest.byte(at + 0x5B)? != 0)
            && match id {
                2 => {
                    let summoned = guest.word(place + 0x44A8)? & 64 != 0 || (1..=4).contains(&guest.word(place + 0x2F34)?);
                    !tight && (summoned || (0..12).any(|slot| guest.half(state + 0x2_485C + 76 * slot).is_some_and(|dds| dds != 0)))
                }
                3 => actor == 0 || knows_items(guest, state, actor)?,
                5 => actor == 0 || guest.byte(fight + 0x891)? == 0,
                _ => true,
            };
        if there {
            names.push(id as usize - 1);
        }
    }
    names.sort_unstable();
    // a mistake here would put the cursor on the wrong word. shortcut: an escorted Flynn, who can only flee, has no
    // rows here and plays by the kit's pieces
    (names.len() == count as usize).then(|| names.into_iter().map(|index| ORDERS[index]).collect())
}

/// a demon with the right passive skill can use things as well.
fn knows_items(guest: &Guest, state: u32, actor: u32) -> Option<bool> {
    let index = guest.byte(state + 0x9193 + actor)?;
    let (table, count) = guest.table(4, 1, 60)?;
    for slot in 0..8 {
        let id = guest.half(state + 0x11C + DEMON * index.min(23) + 0x34 + 2 * slot)?;
        if let Some(passive) = id.checked_sub(401).filter(|passive| *passive < count) {
            if guest.byte(table + passive * 60 + 0x35)? != 0 {
                return Some(true);
            }
        }
    }
    Some(false)
}

fn order_help(guest: &Guest, order: &str) -> Option<String> {
    let id = ORDERS.iter().position(|name| *name == order)? as u32 + 1;
    let (rows, count) = guest.table(22, 0, 96)?;
    let at = (0..count.min(16)).map(|index| rows + 96 * index).find(|at| guest.byte(*at) == Some(id))?;
    // the game fills in the chance to flee
    guest.text(at + 3, 93).filter(|help| !help.contains('%'))
}

fn fight_skills(guest: &Guest, fight: u32, state: u32, actor: u32) -> Option<Menu> {
    let [total, row, start] = [guest.word(fight + 0x1F4)?, guest.word(fight + 0x1F8)?, guest.word(fight + 0x1FC)?];
    if total > 10 || start >= total || row >= (total - start).min(6) {
        return None;
    }
    let mut ids = Vec::new();
    for slot in 0..8 {
        match guest.half(fight + 0x3DC + 16 * actor + 2 * slot)? {
            0 | 0xFFFF => break,
            id => ids.push(id),
        }
    }
    // the attack comes before them, and Flynn's gun if he has one
    let plain = (total as usize).checked_sub(ids.len()).filter(|plain| *plain == 1 || (actor == 0 && *plain == 2))?;
    let hero = (actor == 0).then_some(state);
    let cheaper = if actor == 0 { 0 } else { smoother(guest, state)? };
    let mp = match hero {
        Some(state) => guest.half(state + 0xBC)?,
        None => guest.half(state + guest.byte(state + 0x9193 + actor)?.min(23) * DEMON + 0x148)?,
    };
    let mut rows: Vec<_> = ["Attack", "Shoot"][..plain].iter().map(|name| Row { text: (*name).into(), detail: "0 MP".into(), ..Row::default() }).collect();
    for id in &ids {
        let (name, cost) = skill(guest, *id, hero, cheaper)?;
        let useful = guest.word(record(guest, *id)? + 40)? & 0x400 != 0;
        rows.push(Row { text: name, detail: format!("{cost} MP"), dim: !useful || mp < cost, ..Row::default() });
    }
    let help = match ((start + row) as usize).checked_sub(plain) {
        Some(index) => skill_help(guest, ids[index]),
        None => attack_help(guest),
    };
    let rows = rows.into_iter().skip(start as usize).take(6).collect();
    Some(Menu { rows, row: row as usize, first: start as usize, total: total as usize, help: help.unwrap_or_default(), ..Menu::default() })
}

/// the game writes this for the weapon at hand.
fn attack_help(guest: &Guest) -> Option<String> {
    let [hits, element, target, more] = [3, 4, 5, 6].map(|slot| guest.text(0x4D_FC08 + 96 * slot, 32).unwrap_or_default());
    let sound = hits.starts_with(|letter: char| letter.is_ascii_digit()) && ![&element, &target, &more].iter().any(|part| part.is_empty());
    sound.then(|| format!("{hits} attack(s), {element}\nTarget: {target}\nAdd: {more}"))
}

fn fight_items(guest: &Guest, fight: u32, state: u32) -> Option<Menu> {
    let [most, total, row, start] = [0x2B8, 0x2BC, 0x2C0, 0x2C4].map(|at| guest.word(fight + at).unwrap_or(u32::MAX));
    if total > 124 || start >= total {
        return None;
    }
    let shown = most.min(total - start).min(10);
    let (table, count) = guest.table(8, 1, 128)?;
    let mut rows = Vec::new();
    let mut help = String::new();
    for place in 0..shown {
        let id = guest.half(fight + 0x440 + 2 * (start + place))?;
        let at = table + 128 * id.checked_sub(1).filter(|index| *index < count)?;
        if place == row {
            help = description(guest, id, at).unwrap_or_default();
        }
        rows.push(Row { text: guest.text(at, 32)?, detail: format!("×{}", guest.half(state + 0x9962 + 2 * id)?), ..Row::default() });
    }
    (row < shown).then(|| Menu { rows, row: row as usize, first: start as usize, total: total as usize, help, ..Menu::default() })
}

fn fight_talk(guest: &Guest, fight: u32, state: u32) -> Option<Menu> {
    let (total, row) = (guest.word(fight + 0x320)?, guest.word(fight + 0x324)?);
    let bought = (guest.byte(state + 0x9823)? | guest.byte(state + 0x9824)? << 8) >> 6 & 0x3F;
    if row >= total || total != bought.count_ones() {
        return None;
    }
    let (table, count) = guest.table(22, 2, 100)?;
    let mut rows = Vec::new();
    let mut help = String::new();
    for id in (0..6).filter(|id| bought >> id & 1 != 0) {
        let at = table + 100 * id;
        if id >= count || guest.byte(at)? != id {
            return None;
        }
        if rows.len() == row as usize {
            help = guest.text(at + 19, 80)?;
        }
        rows.push(Row { text: guest.text(at + 1, 18)?, ..Row::default() });
    }
    Some(Menu { rows, row: row as usize, total: total as usize, help, ..Menu::default() })
}

fn targets(guest: &Guest, fight: u32) -> Option<Vec<(Option<u16>, bool)>> {
    let count = guest.word(fight + 0x2718).filter(|count| (1..=12).contains(count))?;
    let mut targets = Vec::new();
    for at in (0..count).map(|index| fight + 0x2720 + 0x2C * index) {
        let standing = guest.word(at + 0x18)? == 1;
        targets.push((standing.then_some(guest.half(at)? as u16), standing && guest.word(at + 0x28)? == 1));
    }
    Some(targets)
}

// ---- faces ----

/// pictures from the player's own game file.
#[derive(Default)]
pub(super) struct Art {
    title: Option<Arc<Title>>,
    /// which picture each kind of demon has.
    models: HashMap<u16, u16>,
    busts: Vec<u8>,
    eyes: HashMap<&'static str, Option<RgbaImage>>,
    /// the picture with the pieces of a floor, and which it is.
    floor: Option<(u32, Option<RgbaImage>)>,
}

fn half(data: &[u8], at: usize) -> Option<u32> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?).into())
}

fn word(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize)
}

impl Art {
    pub(super) fn new(title: Arc<Title>) -> Art {
        let models = title.romfs_file("battle/NKMBaseTable.tbb").and_then(|data| models(&data)).unwrap_or_default();
        let busts = title.romfs_file("tex/stbustup.ttd").unwrap_or_default();
        Art { title: Some(title), models, busts, eyes: HashMap::new(), floor: None }
    }

    pub(super) fn map(&mut self, map: &super::Map) -> Option<RgbaImage> {
        if self.floor.as_ref().is_none_or(|(sheet, _)| *sheet != map.sheet) {
            self.floor = Some((map.sheet, self.picture("automap", &map::name(map.sheet))));
        }
        Some(map::enlarge(&map::draw(map, self.floor.as_ref()?.1.as_ref()?)))
    }

    /// the bust of one of the party, or an enemy's eyes. 0 is Flynn.
    pub(super) fn face(&mut self, eyes: bool, kind: u16) -> Option<RgbaImage> {
        let model = u32::from(*self.models.get(&kind)?);
        if !eyes {
            return self.bust(model as usize);
        }
        if model == 0 {
            return self.eyes("icon_pc001").cloned();
        }
        let (sheet, cell) = if model <= 512 { ("faceiconall", model - 1) } else { ("faceiconall_002", model - 513) };
        let sheet = self.eyes(sheet)?;
        let (x, y) = (cell % 16 * 32, cell / 16 * 16);
        (x + 32 <= sheet.width() && y + 16 <= sheet.height()).then(|| imageops::crop_imm(sheet, x, y, 32, 16).to_image())
    }

    fn eyes(&mut self, name: &'static str) -> Option<&RgbaImage> {
        if !self.eyes.contains_key(name) {
            let picture = self.picture("faceiconall", name);
            self.eyes.insert(name, picture);
        }
        self.eyes[name].as_ref()
    }

    /// the upper, square part of a bust, by the list of pieces that goes with its picture.
    fn bust(&self, group: usize) -> Option<RgbaImage> {
        let data = &self.busts;
        if data.get(..4)? != b"201\0" || group >= word(data, 40)? {
            return None;
        }
        let entry = word(data, 36)? + group * 16;
        let name = data.get(word(data, 44)? + word(data, entry + 8)?..)?;
        let name = std::str::from_utf8(name.split(|byte| *byte == 0).next()?).ok()?;
        let picture = self.picture("stbustup", name)?;
        let piece = word(data, 28)? + 20 * (word(data, entry)? + 1);
        let [x, y, width, height] = [half(data, piece)?, half(data, piece + 2)?, half(data, piece + 4)?, half(data, piece + 6)?];
        let (turned, width, height) = (width & 0x8000 != 0, width & 0x7FFF, height & 0x7FFF);
        if width == 0 || x + width > picture.width() || y + height > picture.height() {
            return None;
        }
        let side = width.min(height);
        let bust = imageops::crop_imm(&picture, x + (width - side) / 2, y, side, side).to_image();
        Some(if turned { imageops::flip_horizontal(&bust) } else { bust })
    }

    /// a picture with its colours multiplied by its alpha.
    fn picture(&self, folder: &str, name: &str) -> Option<RgbaImage> {
        let title = self.title.as_ref()?;
        let data = ["stex", "cmp"].iter().find_map(|kind| title.romfs_file(&format!("tex/stex/{folder}/{name}.{kind}")))?;
        let data = if data.first() == Some(&0x11) { lz11_decompress(&data).ok()? } else { data };
        if data.get(..4)? != b"STEX" {
            return None;
        }
        let (width, height) = (word(&data, 12)? as u32, word(&data, 16)? as u32);
        let format = match (word(&data, 20)?, word(&data, 24)?) {
            (0x8034, _) => TextureFormat::Rgba5551,
            (0x8033, _) => TextureFormat::Rgba4,
            (0x8363, _) => TextureFormat::Rgb565,
            (0x1401, 0x6752) => TextureFormat::Rgba8,
            (0x1401, 0x675B) => TextureFormat::Etc1A4,
            (0x1401, 0x675A) => TextureFormat::Etc1,
            _ => return None,
        };
        if width > 4096 || height > 4096 {
            return None;
        }
        let packed = data.get(word(&data, 32)?..)?;
        let pixels = decode_texture(packed, format, width, height).or_else(|| decode_etc1_texture(packed, format, width, height))?;
        let pixels = pixels.into_iter().flat_map(|[r, g, b, a]| {
            let by = |colour: u8| (u16::from(colour) * u16::from(a) / 255) as u8;
            [by(r), by(g), by(b), a]
        });
        RgbaImage::from_raw(width, height, pixels.collect())
    }
}

fn models(data: &[u8]) -> Option<HashMap<u16, u16>> {
    let start = word(data, 4)? + word(data, 12)?;
    let table = data.get(start..)?;
    if data.get(..4)? != b"TBCR" || table.get(..4)? != b"TBL1" || word(table, 8)? != 148 {
        return None;
    }
    let rows = table.get(16..16 + word(table, 4)?)?.chunks_exact(148);
    let mut models: HashMap<u16, u16> = rows.filter_map(|row| Some((half(row, 0)? as u16, (half(row, 144)? as u16).checked_add(1)?))).collect();
    models.insert(0, 0);
    Some(models)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_letters_come_out_plain() {
        assert_eq!(letters(b"\x82\x67\x82\x8f\x81\x40\x82\x54\x82\x4f\x81\x44"), "Ho 50.");
        assert_eq!(letters(b"Lv 3\x81\x7e"), "Lv 3×");
    }

    #[test]
    fn a_rank_makes_a_skill_cheaper_until_its_steps_end() {
        let dia = [0x502, 0x104, 0x502, 0x502, 0x502, 0x502, 0x502, 0x502];
        for (rank, cost) in [(0, 5), (1, 5), (2, 4), (8, 4)] {
            assert_eq!(ranked(5, rank, |step| dia.get(step as usize).copied()), Some(cost));
        }
        assert_eq!(ranked(5, 3, |step| [0x204, 0, 0x104].get(step as usize).copied()), Some(3));
        assert_eq!(ranked(2, 1, |_| Some(0x204)), Some(1));
    }

    #[test]
    fn a_hit_goes_to_the_card_it_flies_over() {
        let entry = |at: u32| match at {
            0 => Some(21),
            4 => Some(1000),
            0x20 => Some(0.5f32.to_bits()),
            0x90 => Some(1002),
            0x118 => Some(119.0f32.to_bits()),
            0x11C => Some(100.0f32.to_bits()),
            0x124 => Some(1),
            0x13C => Some(12),
            _ => None,
        };
        let hit = Hit { text: "-12".into(), good: false, fade: 0.5 };
        assert_eq!(hits(0, |at| at.checked_sub(0x8208 + 0x400).and_then(entry)), [(1, hit)]);
        // the same over the top screen is an enemy's
        assert_eq!(hits(0, |at| at.checked_sub(0x8208).and_then(|at| if at == 0x124 { Some(0x101) } else { entry(at) })), []);
    }

    #[test]
    fn the_strip_names_its_buttons() {
        assert_eq!(key(0x1_0001), Some(('A', "OK")));
        assert_eq!(key(0x5_0006), Some(('R', "Auto")));
        assert_eq!(key(0x51_0012), None);
        assert_eq!(key(0x7_0004), None);
    }
}
