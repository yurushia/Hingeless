//! The map of the floor, as far as it is explored, from the pieces the game has laid out for its bottom screen. Adapted
//! from Masakado's chart.rs.

use std::collections::BTreeSet;

use super::*;
use crate::menu::Map;

/// half of what is shown, in the game's own pixels, and the middle of the bottom screen, which it goes around.
pub(super) const HALF: [i32; 2] = [74, 51];
const MIDDLE: [i32; 2] = [160, 120];
/// pixels here for one of the game's.
pub(super) const SCALE: u32 = 3;

pub(super) fn read(guest: &Guest) -> Option<Menu> {
    let map = guest.at(0x44_CDF0)?;
    let sheet = guest.word(map + 40)?;
    let number = |at| guest.word(at).map(f32::from_bits).filter(|value| value.abs() < 32768.0).map(|value| value.round() as i32);
    let spot = |at| guest.word(at).map(|value| value as i32).filter(|value| value.unsigned_abs() < 65536);
    let [rooms, marks, seen] = [0x61F0, 0x5AC8, 0x1_21F4].map(|at| guest.word(map + at));
    let (rooms, marks, seen) = (rooms?, marks?, seen?);
    // shortcut: the maps of Tokyo's surface are kept another way, which is left out until there is a save to try it with
    if !(1..100).contains(&sheet) || !(1..=24).contains(&rooms) || marks > 256 || seen > 1024 {
        return None;
    }
    // the game remembers where he was on another floor
    let here = guest.byte(map + 0x1_220C)? == guest.byte(map + 0xA0)?;
    let player = if here { Some([spot(map + 0x1_2204)?, spot(map + 0x1_2208)?]) } else { None };
    let mut picture = Map { sheet, small: guest.byte(guest.at(STATE)? + 0xB61A)? == 6, player, heading: number(map + 24)?.rem_euclid(360) as u16, ..Map::default() };
    let pieces = (0..rooms).map(|index| (map + 0x5AD0 + 76 * index, true)).chain((0..marks).map(|index| (map + 0xEC8 + 76 * index, false)));
    for (at, room) in pieces {
        // the floor's own pieces are in archive 51
        if guest.half(at + 52)? == 0 || guest.word(at)? != 51 {
            continue;
        }
        let Some(from) = piece(guest, sheet, guest.half(at + 54)?) else { continue };
        picture.pieces.push(Piece {
            room: if room { Some((guest.byte(at + 4)? as u8, number(at + 12)?, number(at + 16)?)) } else { None },
            at: [spot(at + 56)? - MIDDLE[0], spot(at + 60)? - MIDDLE[1]],
            colour: guest.word(at + 72)?.to_be_bytes(),
            from,
        });
    }
    for at in (0..seen).map(|index| map + 0x61F4 + 48 * index) {
        let state = guest.word(at)?;
        if state & 0xFFFF == 1 {
            picture.seen.insert(((state >> 16) as u8, number(at + 12)?, number(at + 16)?));
        }
    }
    let title = guest.text(map + 0x1_22A8, 96)?;
    (!picture.seen.is_empty()).then(|| Menu { over: Over::Scene, title, map: Some(picture), ..Menu::default() })
}

/// where a piece is on the sheet. the sheet the game has loaded has to be the one of this floor.
fn piece(guest: &Guest, sheet: u32, id: u32) -> Option<[u16; 4]> {
    let archive = guest.at(guest.at(0x44_EA28)? + 51 * 24)?;
    let (group, index) = (id / 1000, id % 1000);
    if group >= guest.word(guest.at(archive + 4)? + 40)? {
        return None;
    }
    let list = guest.at(guest.at(archive)? + group * 32 + 4)?;
    if index >= guest.byte(list + 12)? || guest.text(guest.word(list + 8)?, 6)? != name(sheet) {
        return None;
    }
    let at = guest.at(list)? + 20 * index;
    let [x, y, width, height] = [0, 2, 4, 6].map(|part| guest.half(at + part).map(|value| value as u16));
    Some([x?, y?, width?, height?])
}

pub(super) fn name(sheet: u32) -> String {
    format!("am{sheet:03}")
}

/// a part of the floor. the bits above a width or a height turn it around.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Piece {
    /// which room it is, and where that begins, by which its explored squares are known.
    pub room: Option<(u8, i32, i32)>,
    /// from the middle of what is shown.
    pub at: [i32; 2],
    pub colour: [u8; 4],
    pub from: [u16; 4],
}

/// the pieces side by side, without what is not explored yet.
pub(super) fn draw(map: &Map, sheet: &RgbaImage) -> RgbaImage {
    let [across, down] = HALF.map(|half| 2 * half);
    let mut picture = RgbaImage::new(across as u32, down as u32);
    let square = if map.small { 12 } else { 24 };
    for piece in &map.pieces {
        let [u, v, width, height] = piece.from;
        let (wide, tall) = (i32::from(width & 0x7FFF), i32::from(height & 0x7FFF));
        if u32::from(u) + wide as u32 > sheet.width() || u32::from(v) + tall as u32 > sheet.height() {
            continue;
        }
        let [left, top] = [piece.at[0] + HALF[0], piece.at[1] + HALF[1]];
        for y in (-top).max(0)..(down - top).min(tall) {
            for x in (-left).max(0)..(across - left).min(wide) {
                let known = piece.room.is_none_or(|(room, east, south)| map.seen.contains(&(room, east + 24 * (x / square), south + 24 * (y / square))));
                let from = [if width & 0x8000 != 0 { wide - 1 - x } else { x }, if height & 0x8000 != 0 { tall - 1 - y } else { y }];
                let texel = sheet.get_pixel(u32::from(u) + from[0] as u32, u32::from(v) + from[1] as u32);
                if !known || texel[3] == 0 {
                    continue;
                }
                let by = |a: u8, b: u8| (u16::from(a) * u16::from(b) / 255) as u8;
                let alpha = by(texel[3], piece.colour[3]);
                let pixel = picture.get_pixel_mut((left + x) as u32, (top + y) as u32);
                for c in 0..3 {
                    pixel[c] = by(by(texel[c], piece.colour[c]), piece.colour[3]).saturating_add(by(pixel[c], 255 - alpha));
                }
                pixel[3] = alpha.saturating_add(by(pixel[3], 255 - alpha));
            }
        }
    }
    picture
}

/// each pixel stays a square. image's own resize takes several times as long, and this is for every step he walks.
pub(super) fn enlarge(picture: &RgbaImage) -> RgbaImage {
    let scale = SCALE as usize;
    let mut large = Vec::with_capacity(picture.as_raw().len() * scale * scale);
    for row in picture.as_raw().chunks_exact(4 * picture.width() as usize) {
        let first = large.len();
        for pixel in row.as_chunks::<4>().0 {
            for _ in 0..scale {
                large.extend_from_slice(pixel);
            }
        }
        let end = large.len();
        for _ in 1..scale {
            large.extend_from_within(first..end);
        }
    }
    RgbaImage::from_raw(picture.width() * SCALE, picture.height() * SCALE, large).expect("as large as was made")
}

pub(crate) type Seen = BTreeSet<(u8, i32, i32)>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_explored_is_on_the_map_and_turned_pieces_are_turned() {
        // a sheet with a white column at the left of the piece
        let sheet = RgbaImage::from_fn(64, 64, |x, _| image::Rgba(if x == 0 { [255; 4] } else { [40, 40, 40, 255] }));
        let piece = |width| Piece { room: Some((1, 0, 0)), at: [0, 0], colour: [255; 4], from: [0, 0, width, 24] };
        let mut map = Map { pieces: vec![piece(48)], seen: Seen::from([(1, 0, 0)]), ..Map::default() };
        let [x, y] = HALF.map(|half| half as u32);
        let picture = draw(&map, &sheet);
        assert_eq!([picture.get_pixel(x, y)[0], picture.get_pixel(x + 23, y)[0], picture.get_pixel(x + 24, y)[3]], [255, 40, 0]);
        map.pieces = vec![piece(24 | 0x8000)];
        let picture = draw(&map, &sheet);
        assert_eq!([picture.get_pixel(x, y)[0], picture.get_pixel(x + 23, y)[0]], [40, 255]);
        assert_eq!(enlarge(&picture).get_pixel(3 * x + 71, 3 * y + 2)[0], 255);
    }
}
