//! Draws a Menu: lists at the edges of the picture on a soft shade, the party's health, help and buttons at the foot.
//! All of it is flat pieces with letters and faces from one texture, for the GPU, or for a picture without a window.

use std::collections::HashMap;

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use image::RgbaImage;
use zakuro_gpu::{Overlay, OverlayMesh, OverlayTexture, OverlayVertex, Viewport};

use super::{smt4::Art, About, Grid, List, Map, Member, Menu, Over, Row, Save};

/// the picture's height here. its width goes by its shape.
const HEIGHT: f32 = 1080.0;
/// the texture's width and height, and its name among the overlay's.
const ATLAS: u32 = 1024;
const TEXTURE: u64 = 0x4D45_4E55;
/// frames in which it fades in.
const FADE: f32 = 8.0;

type Colour = [f32; 4];
const WHITE: Colour = [0.93, 0.94, 0.94, 1.0];
const GREY: Colour = [0.68, 0.70, 0.72, 1.0];
const DIM: Colour = [0.50, 0.52, 0.54, 1.0];
const INK: Colour = [0.06, 0.08, 0.05, 1.0];
const LIME: Colour = [0.75, 0.94, 0.24, 1.0];
const GOLD: Colour = [0.93, 0.63, 0.24, 1.0];
const RED: Colour = [0.95, 0.32, 0.28, 1.0];
const HP: Colour = [0.94, 0.80, 0.27, 1.0];
const MP: Colour = [0.47, 0.78, 0.35, 1.0];
const TRACK: Colour = [0.24, 0.25, 0.27, 0.9];

fn shade(alpha: f32) -> Colour {
    [0.03, 0.04, 0.05, alpha]
}

#[derive(Clone, Copy)]
struct Quad {
    /// left, top, right, bottom.
    at: [f32; 4],
    /// the same in the texture's pixels.
    from: [f32; 4],
    /// at its left and right, or top and bottom.
    colours: [Colour; 2],
    down: bool,
}

#[derive(Clone, Copy)]
struct Glyph {
    from: [u32; 4],
    /// from the pen to its upper left corner.
    offset: [f32; 2],
}

/// letters and faces, side by side in rows.
struct Atlas {
    image: RgbaImage,
    pen: [u32; 3],
    glyphs: HashMap<(char, u32), Option<Glyph>>,
    faces: HashMap<(bool, u16), Option<[u32; 4]>>,
    /// where the map is, which is painted over as it changes, and what is there.
    map: Option<([u32; 4], Map)>,
    /// what the presenter does not have yet. none before it has any of it.
    fresh: Option<Vec<[u32; 4]>>,
}

impl Atlas {
    fn new() -> Atlas {
        let mut atlas = Atlas { image: RgbaImage::new(ATLAS, ATLAS), pen: [0, 0, 0], glyphs: HashMap::new(), faces: HashMap::new(), map: None, fresh: None };
        // plain colour comes from the middle of this
        atlas.put(&RgbaImage::from_pixel(4, 4, image::Rgba([255; 4])));
        atlas
    }

    /// none once it is full.
    fn put(&mut self, piece: &RgbaImage) -> Option<[u32; 4]> {
        let (width, height) = piece.dimensions();
        let [mut x, mut y, mut row] = self.pen;
        if x + width > ATLAS {
            (x, y, row) = (0, y + row, 0);
        }
        if width > ATLAS || y + height > ATLAS {
            return None;
        }
        image::imageops::replace(&mut self.image, piece, x.into(), y.into());
        // a pixel between them, so that none shines into its neighbour
        self.pen = [x + width + 1, y, row.max(height + 1)];
        let at = [x, y, width, height];
        self.fresh.iter_mut().for_each(|fresh| fresh.push(at));
        Some(at)
    }

    /// puts it in the place of the last one.
    fn put_map(&mut self, map: &Map, picture: &RgbaImage) -> Option<[u32; 4]> {
        let at = match self.map.take() {
            Some((at, _)) => {
                image::imageops::replace(&mut self.image, picture, at[0].into(), at[1].into());
                self.fresh.iter_mut().for_each(|fresh| fresh.push(at));
                at
            }
            None => self.put(picture)?,
        };
        self.map = Some((at, map.clone()));
        Some(at)
    }
}

pub(super) struct Sheet {
    font: FontRef<'static>,
    art: Art,
    atlas: Atlas,
    /// the window's pixels for one of ours, which the letters were made for.
    scale: f32,
    /// how far it has faded in, and where the bar under the chosen row is on its way.
    shown: f32,
    bar: f32,
    /// the page it is on.
    page: (String, usize),
    /// how each of the party in a fight was before, to show what a hit does.
    felt: Vec<Felt>,
    quads: Vec<Quad>,
}

/// the health that a bar still shows, and how much of a blow is left, 1 to 0.
#[derive(Clone, Copy)]
struct Felt {
    face: u16,
    hp: u16,
    bar: f32,
    blow: f32,
}

impl Felt {
    fn next(old: Option<Felt>, member: &Member) -> Felt {
        let now = member.hp[0];
        let Some(old) = old.filter(|old| old.face == member.face) else {
            return Felt { face: member.face, hp: now, bar: now.into(), blow: 0.0 };
        };
        let blow = if now < old.hp { 1.0 } else { (old.blow - 1.0 / 30.0).max(0.0) };
        // what was lost stays on the bar until the blow is over, and then drains
        let bar = if now >= old.hp && blow == 0.0 { old.bar + (f32::from(now) - old.bar) * 0.12 } else { old.bar };
        Felt { face: member.face, hp: now, bar: bar.max(now.into()), blow }
    }
}

impl Sheet {
    pub(super) fn new(art: Art) -> Sheet {
        let font = FontRef::try_from_slice(include_bytes!("../../assets/NotoSans-SemiBold.ttf")).expect("the font is whole");
        Sheet { font, art, atlas: Atlas::new(), scale: 1.0, shown: 0.0, bar: 0.0, page: Default::default(), felt: Vec::new(), quads: Vec::new() }
    }

    /// moves what moves by a frame.
    pub(super) fn tick(&mut self, menu: Option<&Menu>) {
        let Some(menu) = menu else {
            self.shown = 0.0;
            return;
        };
        if menu.over != Over::Fight {
            self.felt.clear();
        } else if !menu.party.is_empty() {
            self.felt = menu.party.iter().enumerate().map(|(place, member)| Felt::next(self.felt.get(place).copied(), member)).collect();
        }
        // the bar goes with the cursor, which a question over the page has
        let (row, page) = match &menu.popup {
            Some(popup) => (popup.row as f32, (popup.title.clone(), 1000 + popup.rows.len())),
            None => (menu.row as f32, (menu.title.clone(), menu.total)),
        };
        let turned = std::mem::replace(&mut self.page, page) != self.page;
        self.bar = if turned || self.shown == 0.0 || (row - self.bar).abs() > 1.5 { row } else { self.bar + (row - self.bar) * 0.45 };
        self.shown = (self.shown + 1.0 / FADE).min(1.0);
    }

    fn rescale(&mut self, scale: f32) {
        // the letters are made anew for another size, or when there is no more room for them
        if self.scale != scale || self.atlas.pen[1] > ATLAS * 7 / 8 {
            self.scale = scale;
            self.atlas = Atlas::new();
        }
    }

    pub(super) fn overlay(&mut self, menu: &Menu, place: Viewport) -> Overlay {
        let scale = place.height / HEIGHT;
        self.rescale(scale);
        self.paint(menu, place.width / scale);
        let mut mesh = OverlayMesh {
            texture: TEXTURE,
            clip: [place.x.max(0.0) as u32, place.y.max(0.0) as u32, (place.x + place.width) as u32, (place.y + place.height) as u32],
            vertices: Vec::with_capacity(self.quads.len() * 4),
            indices: Vec::with_capacity(self.quads.len() * 6),
        };
        for quad in &self.quads {
            let first = mesh.vertices.len() as u32;
            for (right, low) in [(false, false), (true, false), (false, true), (true, true)] {
                let pick = |r: [f32; 4]| [if right { r[2] } else { r[0] }, if low { r[3] } else { r[1] }];
                let [x, y] = pick(quad.at);
                let [r, g, b, a] = quad.colours[usize::from(if quad.down { low } else { right })];
                mesh.vertices.push(OverlayVertex {
                    position: [place.x + x * scale, place.y + y * scale],
                    uv: pick(quad.from).map(|c| c / ATLAS as f32),
                    color: [r * a, g * a, b * a, a].map(|c| (c * self.shown * 255.0).round() as u8),
                });
            }
            mesh.indices.extend([0, 1, 2, 2, 1, 3].map(|corner| first + corner));
        }
        let piece = |[x, y, width, height]: [u32; 4]| image::imageops::crop_imm(&self.atlas.image, x, y, width, height).to_image().into_raw();
        let textures = match self.atlas.fresh.replace(Vec::new()) {
            None => vec![OverlayTexture { id: TEXTURE, offset: None, size: [ATLAS; 2], pixels: self.atlas.image.as_raw().clone(), linear: true }],
            Some(fresh) => fresh.into_iter().map(|at| OverlayTexture { id: TEXTURE, offset: Some([at[0], at[1]]), size: [at[2], at[3]], pixels: piece(at), linear: true }).collect(),
        };
        Overlay { textures, meshes: vec![mesh], free: Vec::new() }
    }

    pub(super) fn onto(&mut self, menu: &Menu, picture: &mut RgbaImage) {
        let (width, height) = picture.dimensions();
        let scale = height as f32 / HEIGHT;
        self.rescale(scale);
        self.paint(menu, width as f32 / scale);
        let shown = self.shown;
        for quad in &self.quads {
            let [left, top, right, bottom] = quad.at.map(|c| c * scale);
            let [u0, v0, u1, v1] = quad.from;
            for y in (top.round().max(0.0) as u32)..(bottom.round().max(0.0) as u32).min(height) {
                for x in (left.round().max(0.0) as u32)..(right.round().max(0.0) as u32).min(width) {
                    let (across, down) = (((x as f32 + 0.5 - left) / (right - left)).clamp(0.0, 1.0), ((y as f32 + 0.5 - top) / (bottom - top)).clamp(0.0, 1.0));
                    let texel = image::imageops::sample_bilinear(&self.atlas.image, (u0 + across * (u1 - u0)) / ATLAS as f32, (v0 + down * (v1 - v0)) / ATLAS as f32);
                    let Some(texel) = texel else { continue };
                    let along = if quad.down { down } else { across };
                    let colour: [f32; 4] = std::array::from_fn(|c| quad.colours[0][c] + (quad.colours[1][c] - quad.colours[0][c]) * along);
                    let alpha = texel[3] as f32 / 255.0 * colour[3] * shown;
                    let pixel = picture.get_pixel_mut(x, y);
                    for c in 0..3 {
                        pixel[c] = (pixel[c] as f32 * (1.0 - alpha) + texel[c] as f32 * colour[c] * colour[3] * shown).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
    }

    fn plain(&mut self, at: [f32; 4], colours: [Colour; 2], down: bool) {
        self.quads.push(Quad { at, from: [2.0, 2.0, 2.0, 2.0], colours, down });
    }

    fn fill(&mut self, at: [f32; 4], colour: Colour) {
        self.plain(at, [colour; 2], false);
    }

    fn glyph(&mut self, letter: char, size: f32) -> Option<Glyph> {
        let pixels = (size * self.scale).round().max(1.0) as u32;
        if let Some(glyph) = self.atlas.glyphs.get(&(letter, pixels)) {
            return *glyph;
        }
        let outline = self.font.outline_glyph(self.font.glyph_id(letter).with_scale(PxScale::from(pixels as f32)));
        let glyph = outline.and_then(|outline| {
            let bounds = outline.px_bounds();
            let mut piece = RgbaImage::new(bounds.width() as u32, bounds.height() as u32);
            outline.draw(|x, y, covered| {
                if x < piece.width() && y < piece.height() {
                    piece.put_pixel(x, y, image::Rgba([(covered.min(1.0) * 255.0).round() as u8; 4]));
                }
            });
            Some(Glyph { from: self.atlas.put(&piece)?, offset: [bounds.min.x, bounds.min.y] })
        });
        self.atlas.glyphs.insert((letter, pixels), glyph);
        glyph
    }

    fn width(&self, text: &str, size: f32) -> f32 {
        let font = self.font.as_scaled(PxScale::from(size));
        text.chars().map(|letter| font.h_advance(font.glyph_id(letter))).sum()
    }

    /// a line around the height y, no wider than most, from x on, or up to it.
    fn text(&mut self, text: &str, [x, y]: [f32; 2], size: f32, colour: Colour, ends: bool, most: f32) {
        let size = size * (most / self.width(text, size).max(1.0)).min(1.0);
        let font = self.font.clone();
        let font = font.as_scaled(PxScale::from(size));
        let mut pen = if ends { x - self.width(text, size) } else { x };
        let base = y + self.font.as_scaled(PxScale::from(size)).ascent() * 0.36;
        for letter in text.chars() {
            if let Some(glyph) = self.glyph(letter, size) {
                // on whole pixels, which it was made for
                let left = ((pen * self.scale).round() + glyph.offset[0]) / self.scale;
                let top = ((base * self.scale).round() + glyph.offset[1]) / self.scale;
                let [u, v, w, h] = glyph.from.map(|c| c as f32);
                self.quads.push(Quad { at: [left, top, left + w / self.scale, top + h / self.scale], from: [u, v, u + w, v + h], colours: [colour; 2], down: false });
            }
            pen += font.h_advance(font.glyph_id(letter));
        }
    }

    /// a bust of the party, or the eyes of an enemy.
    fn face(&mut self, eyes: bool, id: u16, at: [f32; 4], colour: Colour) {
        let from = match self.atlas.faces.get(&(eyes, id)) {
            Some(known) => *known,
            None => {
                let from = self.art.face(eyes, id).and_then(|face| self.atlas.put(&face));
                self.atlas.faces.insert((eyes, id), from);
                from
            }
        };
        if let Some([x, y, w, h]) = from.map(|from| from.map(|c| c as f32)) {
            self.quads.push(Quad { at, from: [x + 0.5, y + 0.5, x + w - 0.5, y + h - 0.5], colours: [colour; 2], down: false });
        }
    }

    fn paint(&mut self, menu: &Menu, width: f32) {
        self.quads.clear();
        match menu.over {
            Over::Page => self.page(menu, width),
            Over::Fight => self.fight(menu, width),
            Over::Scene => self.targets(&menu.targets, width),
        }
        if let Some(map) = &menu.map {
            self.map(map, &menu.title, width);
        }
        if !menu.raised {
            self.buttons(&menu.keys, width);
        }
        if let Some(popup) = &menu.popup {
            self.popup(popup, width);
            if menu.over == Over::Scene && !menu.help.is_empty() {
                self.plain([0.0, 940.0, width, HEIGHT], [shade(0.0), shade(0.85)], true);
                self.text(&menu.help, [88.0, 1026.0], 30.0, WHITE, false, width - 176.0);
            }
        }
    }

    /// the floor in the upper right corner, with the player in the middle of it, or near.
    fn map(&mut self, map: &Map, title: &str, width: f32) {
        let old = self.atlas.map.as_ref().filter(|(_, old)| old == map).map(|(at, _)| *at);
        let Some(from) = old.or_else(|| self.art.map(map).and_then(|picture| self.atlas.put_map(map, &picture))) else { return };
        let [x, y, w, h] = from.map(|c| c as f32);
        // the game's own pixels are this large
        let size = 2.4;
        let (wide, tall) = (w / 3.0 * size, h / 3.0 * size);
        let (left, top) = (width - 40.0 - wide, 40.0);
        self.fill([left, top, left + wide, top + tall + 44.0], shade(0.62));
        self.quads.push(Quad { at: [left, top, left + wide, top + tall], from: [x + 0.5, y + 0.5, x + w - 0.5, y + h - 0.5], colours: [[1.0, 1.0, 1.0, 0.92]; 2], down: false });
        self.text(title, [left + 14.0, top + tall + 21.0], 24.0, WHITE, false, wide - 28.0);
        let Some(player) = map.player else { return };
        let (x, y) = (left + wide / 2.0 + (player[0] - 160) as f32 * size, top + tall / 2.0 + (player[1] - 120) as f32 * size);
        if x < left || x > left + wide || y < top || y > top + tall {
            return;
        }
        // smaller and smaller towards where he looks
        let angle = f32::from(map.heading).to_radians();
        let (east, south) = (angle.sin(), angle.cos());
        for (edge, colour) in [(3.0, shade(1.0)), (0.0, WHITE)] {
            for (far, half) in [(0.0, 7.0), (6.0, 5.5), (11.0, 4.0), (15.0, 2.5), (18.0, 1.5)] {
                let (x, y, half) = (x + east * far, y + south * far, half + edge);
                self.fill([x - half, y - half, x + half, y + half], colour);
            }
        }
    }

    /// a page of its own. at the left are its rows, or whom it is about, and at the right all else.
    fn page(&mut self, menu: &Menu, width: f32) {
        let right = width - 780.0;
        let on = menu.popup.is_none();
        if menu.aside {
            self.plain([right - 170.0, 0.0, right - 20.0, HEIGHT], [shade(0.0), shade(0.66)], false);
            self.fill([right - 20.0, 0.0, width, HEIGHT], shade(0.66));
            if let Some(about) = &menu.about {
                self.about(about);
            }
            self.text(&menu.title, [right, 130.0], 30.0, GOLD, false, 420.0);
        } else {
            let wide = menu.rows.iter().any(|row| !row.detail.is_empty()) || !menu.saves.is_empty();
            self.plain([0.0, 880.0, width, HEIGHT], [shade(0.0), shade(0.92)], true);
            self.fill([0.0, 0.0, if wide { 700.0 } else { 300.0 }, HEIGHT], shade(0.88));
            self.plain([if wide { 700.0 } else { 300.0 }, 0.0, if wide { 1250.0 } else { 900.0 }, HEIGHT], [shade(0.88), shade(0.0)], false);
            self.plain([width - 1000.0, 0.0, width - 600.0, HEIGHT], [shade(0.0), shade(0.80)], false);
            self.fill([width - 600.0, 0.0, width, HEIGHT], shade(0.80));
            self.text(&menu.title, [88.0, 130.0], 30.0, GOLD, false, 600.0);
        }
        let step = 78.0_f32.min(650.0 / menu.rows.len().max(1) as f32);
        let long = menu.rows.iter().any(|row| !row.detail.is_empty());
        self.rows(menu, if menu.aside { [right, 215.0] } else { [88.0, 215.0] }, step, if menu.aside { 730.0 } else if long { 880.0 } else { 560.0 }, on);
        self.saves(&menu.saves, menu.row);
        if let Some(grid) = &menu.grid {
            self.grid(grid, [right, 180.0]);
        }
        for (place, member) in menu.party.iter().enumerate() {
            self.member(member, [width - 510.0, 180.0 + 162.0 * place as f32]);
        }
        if let Some(List { title, rows, row }) = &menu.beside {
            self.text(title, [width - 720.0, 130.0], 30.0, GOLD, false, 600.0);
            for (place, line) in rows.iter().enumerate() {
                let y = 215.0 + 72.0 * place as f32;
                if place == *row {
                    self.fill([width - 748.0, y - 30.0, width - 60.0, y + 30.0], TRACK);
                }
                self.row(line, [width - 720.0, y], 36.0, 630.0, false);
            }
        }
        if !menu.text.is_empty() {
            self.lines(&menu.text, if menu.aside { [right, 200.0] } else { [width - 830.0, 200.0] }, 760.0, 860.0);
        }
        if let Some((money, name)) = menu.money {
            let money = money.to_string();
            self.text(&money, [width - 70.0, 76.0], 32.0, WHITE, true, 300.0);
            self.text(name, [width - 84.0 - self.width(&money, 32.0), 76.0], 25.0, GREY, true, 240.0);
        }
        let mut lines = menu.help.lines().map(str::trim).filter(|line| !line.is_empty());
        let (first, second) = (lines.next().unwrap_or(""), lines.collect::<Vec<_>>().join("   "));
        if menu.aside {
            self.text(first, [right, 920.0], 29.0, WHITE, false, 710.0);
            self.text(&second, [right, 964.0], 26.0, GREY, false, 710.0);
            return;
        }
        let most = width - self.keys_width(&menu.keys) - 88.0 - 130.0;
        if second.is_empty() {
            self.text(first, [88.0, 1024.0], 32.0, WHITE, false, most);
        } else {
            self.text(first, [88.0, 980.0], 32.0, WHITE, false, width - 176.0);
            self.text(&second, [88.0, 1028.0], 28.0, GREY, false, most);
        }
    }

    /// a question, or an order to sort by, on a dark card above what is said.
    fn popup(&mut self, popup: &List, width: f32) {
        let size = 34.0;
        let widest = popup.rows.iter().map(|row| self.width(&row.text, size) + if row.detail.is_empty() { 0.0 } else { 190.0 }).fold(self.width(&popup.title, 26.0), f32::max);
        let wide = (widest + 110.0).clamp(330.0, width - 400.0);
        let (step, head) = (66.0, if popup.title.is_empty() { 24.0 } else { 74.0 });
        let tall = head + step * popup.rows.len() as f32 + 20.0;
        let (x, bottom) = (width - 70.0 - wide, 690.0_f32.max(tall + 60.0));
        let top = bottom - tall;
        self.fill([x, top, x + wide, bottom], shade(0.93));
        self.text(&popup.title, [x + 44.0, top + 42.0], 26.0, GOLD, false, wide - 70.0);
        let first = top + head + step / 2.0;
        self.bar([x, first + step * self.bar.min(popup.rows.len() as f32 - 1.0)], 30.0, wide);
        for (place, row) in popup.rows.iter().enumerate() {
            let on = (self.bar - place as f32).abs() < 0.5;
            self.row(row, [x + 44.0, first + step * place as f32], size, wide - 60.0, on);
        }
    }

    /// somebody's numbers.
    fn about(&mut self, about: &About) {
        self.fill([0.0, 0.0, 560.0, HEIGHT], shade(0.88));
        self.plain([560.0, 0.0, 860.0, HEIGHT], [shade(0.88), shade(0.0)], false);
        let (left, right) = (88.0, 640.0);
        let member = &about.member;
        self.text(&about.kind, [left, 82.0], 27.0, GOLD, false, 400.0);
        self.text(&member.name, [left, 132.0], 46.0, WHITE, false, 400.0);
        match member.condition {
            Some((name, good)) => self.text(name, [right, 82.0], 27.0, if good { LIME } else { RED }, true, 140.0),
            None => {}
        }
        self.text(&format!("Lv {}", member.level), [right, 134.0], 34.0, GREY, true, 140.0);
        self.vitals(member, [left, right], 200.0, 60.0);
        if let Some(next) = about.next {
            self.text("Next level", [left, 322.0], 25.0, GREY, false, 200.0);
            self.text(&format!("{next} EXP"), [right, 322.0], 28.0, WHITE, true, 250.0);
        }
        for (place, (name, kind)) in about.resists.iter().enumerate() {
            let (x, y) = (left + 139.0 * (place % 4) as f32, 392.0 + 84.0 * (place / 4) as f32);
            self.text(name, [x, y], 23.0, GREY, false, 125.0);
            let colour = match *kind { "" => DIM, "Weak" => RED, _ => LIME };
            self.text(if kind.is_empty() { "-" } else { kind }, [x, y + 32.0], 28.0, colour, false, 125.0);
        }
        let step = 56.0_f32.min(400.0 / about.stats.len().max(1) as f32);
        for (place, (name, now, then)) in about.stats.iter().enumerate() {
            let y = 588.0 + step * place as f32;
            let on = about.stat == Some(place);
            if on {
                self.bar([left - 28.0, y], step * 0.44, right - left + 60.0);
            }
            self.text(name, [left, y], 28.0, if on { INK } else { GREY }, false, 110.0);
            self.text(&now.to_string(), [left + 190.0, y], 31.0, if on { INK } else { WHITE }, true, 80.0);
            if name.len() == 2 && !matches!(*name, "HP" | "MP") {
                let (from, long) = (left + 220.0, right - left - 220.0 - 80.0);
                let share = |value: u32| from + long * (value as f32 / 100.0).min(1.0);
                self.fill([from, y - 4.0, from + long, y + 4.0], TRACK);
                self.fill([from, y - 4.0, share(*now), y + 4.0], if on { INK } else { MP });
            }
            if then != now {
                self.text(&then.to_string(), [right, y], 31.0, if then > now { if on { INK } else { LIME } } else { RED }, true, 80.0);
            }
        }
    }

    /// people on small cards, four in a row.
    fn grid(&mut self, grid: &Grid, [x, y]: [f32; 2]) {
        let rows = grid.cells.len().div_ceil(4);
        let gap = if grid.party { 54.0 } else { 0.0 };
        let (across, step) = (178.0, 112.0_f32.min((710.0 - gap) / rows.max(1) as f32));
        if grid.party {
            let there = grid.cells.iter().skip(4).flatten().count();
            self.text("Stock", [x, y + step + 24.0], 26.0, GOLD, false, 200.0);
            self.text(&format!("{there} / {}", grid.cells.len().saturating_sub(4)), [x + 4.0 * across - 14.0, y + step + 24.0], 26.0, GREY, true, 200.0);
        }
        for (place, cell) in grid.cells.iter().enumerate() {
            let (left, top) = (x + across * (place % 4) as f32, y + step * (place / 4) as f32 + if place > 3 { gap } else { 0.0 });
            let at = [left, top, left + across - 10.0, top + step - 10.0];
            let chosen = grid.chosen == Some(place);
            let lit = chosen || cell.as_ref().is_some_and(|cell| cell.member.lit);
            if lit || grid.source == Some(place) {
                let edge = if lit { LIME } else { GOLD };
                self.fill([at[0] - 4.0, at[1] - 4.0, at[2] + 4.0, at[3] + 4.0], edge);
                self.fill(at, [0.10, 0.12, 0.08, 1.0]);
            } else {
                self.fill(at, [0.16, 0.17, 0.19, if cell.is_some() { 0.85 } else { 0.35 }]);
            }
            let Some(cell) = cell else { continue };
            let (member, dim) = (&cell.member, cell.dim);
            self.text(&member.name, [left + 9.0, top + 18.0], 23.0, if dim { DIM } else { WHITE }, false, across - 28.0);
            let face = (step - 48.0).min(58.0);
            let grey = if dim || (member.hp[0] == 0 && member.hp[1] > 0) { [0.45, 0.45, 0.45, 1.0] } else { [1.0; 4] };
            self.face(false, member.face, [left + 8.0, top + 33.0, left + 8.0 + face, top + 33.0 + face], grey);
            let (from, to) = (left + face + 18.0, at[2] - 8.0);
            let note = if cell.note.is_empty() { format!("Lv {}", member.level) } else { cell.note.clone() };
            self.text(&note, [from, top + 45.0], 22.0, GREY, false, to - from);
            if member.hp[1] > 0 {
                for (y, [now, most], colour) in [(top + step - 38.0, member.hp, HP), (top + step - 26.0, member.mp, MP)] {
                    self.fill([from, y, to, y + 6.0], TRACK);
                    self.fill([from, y, from + (to - from) * f32::from(now) / f32::from(most.max(1)), y + 6.0], if dim { DIM } else { colour });
                }
            }
        }
    }

    fn saves(&mut self, saves: &[Save], chosen: usize) {
        for (place, save) in saves.iter().enumerate() {
            let (left, top, right) = (88.0, 200.0 + 290.0 * place as f32, 960.0);
            if place == chosen {
                self.fill([left - 5.0, top - 5.0, right + 5.0, top + 265.0], LIME);
            }
            self.fill([left, top, right, top + 260.0], [0.09, 0.10, 0.11, if place == chosen { 1.0 } else { 0.8 }]);
            if save.name.is_empty() {
                self.text("Empty", [left + 36.0, top + 130.0], 36.0, DIM, false, 400.0);
                continue;
            }
            self.text(&save.name, [left + 36.0, top + 48.0], 42.0, WHITE, false, 500.0);
            self.text(&format!("Lv {}", save.level), [right - 36.0, top + 48.0], 32.0, GREY, true, 150.0);
            self.text(&save.place, [left + 36.0, top + 104.0], 29.0, GOLD, false, 780.0);
            self.text(&save.time, [right - 36.0, top + 205.0], 32.0, WHITE, true, 200.0);
            for (index, face) in save.faces.iter().enumerate() {
                let x = left + 36.0 + 106.0 * index as f32;
                self.fill([x, top + 146.0, x + 94.0, top + 240.0], shade(1.0));
                self.face(false, *face, [x, top + 146.0, x + 94.0, top + 240.0], [1.0; 4]);
            }
        }
    }

    /// text in lines no longer than this, as far as there is room.
    fn lines(&mut self, text: &[Vec<(String, bool)>], [x, y]: [f32; 2], most: f32, end: f32) {
        let (size, step) = (29.0, 44.0);
        let mut y = y;
        for line in text {
            let mut pen = x;
            for (part, marked) in line {
                for word in part.split_inclusive(' ') {
                    let wide = self.width(word, size);
                    if pen > x && pen + self.width(word.trim_end(), size) > x + most {
                        (pen, y) = (x, y + step);
                    }
                    if y > end {
                        return;
                    }
                    self.text(word, [pen, y], size, if *marked { GOLD } else { WHITE }, false, most);
                    pen += wide;
                }
            }
            y += if line.is_empty() { step * 0.5 } else { step };
        }
    }

    /// in a fight: the party at the lower left, what to do at the lower right, and the enemies' eyes above.
    fn fight(&mut self, menu: &Menu, width: f32) {
        self.plain([0.0, 700.0, width, HEIGHT], [shade(0.0), shade(0.62)], true);
        if !menu.party.is_empty() {
            self.plain([0.0, 0.0, 700.0, HEIGHT], [shade(0.55), shade(0.0)], false);
        }
        let step = 150.0;
        for (place, member) in menu.party.iter().enumerate() {
            let y = if menu.raised { 968.0 } else { 1062.0 } - step * (menu.party.len() - place) as f32;
            let Some(felt) = self.felt.get(place).copied() else {
                self.member(member, [64.0, y]);
                continue;
            };
            // it shakes, and turns red
            let x = 64.0 + 14.0 * felt.blow * (felt.blow * 30.0 * 1.6).sin();
            if felt.blow > 0.0 {
                self.plain([x - 20.0, y - 6.0, x + 500.0, y + 132.0], [[RED[0], RED[1], RED[2], 0.75 * felt.blow], [RED[0], RED[1], RED[2], 0.0]], false);
            }
            self.member(member, [x, y]);
            let (from, long) = (x + 146.0, 294.0);
            let share = |hp: f32| from + long * hp / f32::from(member.hp[1].max(1));
            if felt.bar > f32::from(member.hp[0]) + 0.5 {
                self.fill([share(member.hp[0].into()), y + 72.0, share(felt.bar), y + 79.0], RED);
            }
            // over the face, as the game's own signs come right up to the card
            let lines = member.hits.len().min(3) as f32;
            for (line, hit) in member.hits.iter().take(3).enumerate() {
                let colour = if hit.good { LIME } else { RED };
                let size = if hit.text.starts_with(['+', '-']) { 54.0 } else { 34.0 };
                let left = (x + 63.0 - self.width(&hit.text, size) / 2.0).max(8.0);
                let middle = y + 63.0 + 46.0 * (line as f32 - (lines - 1.0) / 2.0);
                for (dx, dy) in [(-3.0, 0.0), (3.0, 0.0), (0.0, -3.0), (0.0, 3.0)] {
                    self.text(&hit.text, [left + dx, middle + dy], size, shade(hit.fade), false, 300.0);
                }
                self.text(&hit.text, [left, middle], size, [colour[0], colour[1], colour[2], hit.fade], false, 300.0);
            }
        }
        let asks = !menu.rows.is_empty() || !menu.targets.is_empty() || !menu.help.is_empty();
        if !asks {
            return;
        }
        self.plain([width - 900.0, 0.0, width, HEIGHT], [shade(0.0), shade(0.80)], false);
        if menu.rows.is_empty() {
            self.text(&menu.title, [width - 70.0, 880.0], 38.0, LIME, true, 800.0);
        } else {
            let long = menu.rows.iter().any(|row| !row.detail.is_empty()) || !menu.title.is_empty();
            let step = 64.0;
            let (left, top) = (if long { width - 690.0 } else { width - 400.0 }, 890.0 - step * (menu.rows.len() - 1) as f32);
            self.text(&menu.title, [left, top - 76.0], 28.0, GOLD, false, 500.0);
            self.rows(menu, [left, top], step, if long { 648.0 } else { 358.0 }, true);
        }
        let help = menu.help.lines().map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>().join("   ");
        self.text(&help, [width - 70.0, 965.0], 26.0, GREY, true, width - 640.0);
        self.targets(&menu.targets, width);
    }

    fn targets(&mut self, targets: &[(Option<u16>, bool)], width: f32) {
        let across = 148.0;
        let left = (width - across * targets.len() as f32) / 2.0;
        for (place, (face, chosen)) in targets.iter().enumerate() {
            let at = [left + across * place as f32 + 6.0, 64.0, left + across * (place + 1) as f32 - 6.0, 132.0];
            let Some(face) = face else { continue };
            let edge = if *chosen { 5.0 } else { 2.0 };
            self.fill([at[0] - edge, at[1] - edge, at[2] + edge, at[3] + edge], if *chosen { LIME } else { shade(0.8) });
            self.fill(at, shade(1.0));
            self.face(true, *face, at, if *chosen { [1.0; 4] } else { [0.55, 0.55, 0.55, 1.0] });
        }
    }

    /// the bar under what is chosen, around the height y.
    fn bar(&mut self, [x, y]: [f32; 2], half: f32, width: f32) {
        let (full, none) = ([LIME[0], LIME[1], LIME[2], 0.96], [LIME[0], LIME[1], LIME[2], 0.0]);
        let middle = x + width * 0.52;
        self.fill([x, y - half, middle, y + half], full);
        self.plain([middle, y - half, x + width, y + half], [full, none], false);
    }

    fn row(&mut self, row: &Row, [x, y]: [f32; 2], size: f32, width: f32, on: bool) {
        let colour = if on { INK } else if row.dim { DIM } else { WHITE };
        let most = if row.detail.is_empty() { width - 40.0 } else if row.owner.is_empty() { width - 190.0 } else { width * 0.53 - 20.0 };
        self.text(&row.text, [x, y], size, colour, false, most);
        self.text(&row.owner, [x + width * 0.55, y], size * 0.76, if on { WHITE } else { GREY }, false, width * 0.25);
        self.text(&row.detail, [x + width - 24.0, y], size * 0.88, if row.dim && !on { DIM } else { WHITE }, true, 160.0);
    }

    /// on tells whether they have the cursor, or something over them has it.
    fn rows(&mut self, menu: &Menu, [x, y]: [f32; 2], step: f32, width: f32, on: bool) {
        let size = (step * 0.5).min(38.0);
        let half = (step * 0.44).min(31.0);
        if menu.rows.is_empty() {
            return;
        }
        // a list without a cursor has its row behind the last one
        let cursor = menu.row < menu.rows.len();
        if on && cursor {
            self.bar([x - 28.0, y + step * self.bar.min(menu.rows.len() as f32 - 1.0)], half, width + 28.0);
        } else if cursor {
            let bar = y + step * menu.row as f32;
            self.fill([x - 28.0, bar - half, x + width, bar + half], TRACK);
        }
        for (place, row) in menu.rows.iter().enumerate() {
            // the letters go dark as the bar comes under them
            self.row(row, [x, y + step * place as f32], size, width, on && cursor && (self.bar - place as f32).abs() < 0.5);
        }
        if menu.total > menu.rows.len() {
            let (top, long) = (y - half, step * (menu.rows.len() - 1) as f32 + 2.0 * half);
            let share = |rows: usize| long * rows as f32 / menu.total as f32;
            self.fill([x - 44.0, top, x - 39.0, top + long], TRACK);
            self.fill([x - 44.0, top + share(menu.first), x - 39.0, top + share(menu.first + menu.rows.len())], GREY);
        }
    }

    fn member(&mut self, member: &Member, [x, y]: [f32; 2]) {
        const FACE: f32 = 126.0;
        if member.lit {
            self.plain([x - 20.0, y - 6.0, x + 460.0, y + FACE + 6.0], [[LIME[0], LIME[1], LIME[2], 0.30], [LIME[0], LIME[1], LIME[2], 0.0]], false);
            self.fill([x - 20.0, y - 6.0, x - 13.0, y + FACE + 6.0], LIME);
        }
        let down = member.hp[0] == 0;
        self.fill([x, y, x + FACE, y + FACE], shade(0.55));
        self.face(false, member.face, [x, y, x + FACE, y + FACE], if down { [0.4, 0.4, 0.4, 1.0] } else { [1.0; 4] });
        let (left, right) = (x + FACE + 20.0, x + 440.0);
        self.text(&member.name, [left, y + 14.0], 33.0, if down { DIM } else { WHITE }, false, 190.0);
        match member.condition {
            Some((name, good)) => self.text(name, [right, y + 14.0], 27.0, if good { LIME } else { RED }, true, 95.0),
            None => self.text(&format!("Lv {}", member.level), [right, y + 14.0], 27.0, GREY, true, 95.0),
        }
        self.vitals(member, [left, right], y + 54.0, 44.0);
    }

    /// health and magic with their bars, the second line this far below the first.
    fn vitals(&mut self, member: &Member, [left, right]: [f32; 2], y: f32, step: f32) {
        let low = u32::from(member.hp[0]) * 5 <= u32::from(member.hp[1]);
        for (name, [now, most], colour, y) in [("HP", member.hp, if low { RED } else { HP }, y), ("MP", member.mp, MP, y + step)] {
            self.text(name, [left, y], 23.0, GREY, false, 50.0);
            self.text(&format!("{now} / {most}"), [right, y], 29.0, if low && name == "HP" { RED } else { WHITE }, true, 230.0);
            self.fill([left, y + 18.0, right, y + 25.0], TRACK);
            self.fill([left, y + 18.0, left + (right - left) * f32::from(now) / f32::from(most.max(1)), y + 25.0], colour);
        }
    }

    fn keys_width(&self, keys: &[(char, &'static str)]) -> f32 {
        keys.iter().map(|(_, name)| self.width(name, 27.0) + 88.0).sum()
    }

    fn buttons(&mut self, keys: &[(char, &'static str)], width: f32) {
        let mut x = width - 70.0;
        for (key, name) in keys.iter().rev() {
            self.text(name, [x, 1026.0], 27.0, WHITE, true, 300.0);
            x -= self.width(name, 27.0) + 14.0;
            self.fill([x - 34.0, 1009.0, x, 1043.0], WHITE);
            let letter = key.to_string();
            let half = self.width(&letter, 23.0) / 2.0;
            self.text(&letter, [x - 17.0 - half, 1026.0], 23.0, INK, false, 34.0);
            x -= 34.0 + 40.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::Row;

    #[test]
    fn a_menu_is_drawn_and_its_letters_go_up_once() {
        let menu = Menu { rows: vec![Row { text: "Skill".into(), ..Row::default() }], keys: vec![('A', "OK")], ..Menu::default() };
        let mut sheet = Sheet::new(Art::default());
        (0..8).for_each(|_| sheet.tick(Some(&menu)));
        let mut picture = RgbaImage::from_pixel(640, 360, image::Rgba([90, 90, 90, 255]));
        sheet.onto(&menu, &mut picture);
        let lime = picture.get_pixel(24, 72);
        assert!(lime[1] > 200 && lime[2] < 90, "the bar under the row, {lime:?}");
        let place = Viewport { x: 0.0, y: 0.0, width: 1920.0, height: 1080.0 };
        let first = sheet.overlay(&menu, place);
        assert_eq!(first.textures[0].size, [ATLAS; 2]);
        assert!(sheet.overlay(&menu, place).textures.is_empty());
        assert!(first.meshes[0].vertices.iter().all(|vertex| vertex.uv.iter().all(|c| (0.0..=1.0).contains(c))));
    }
}
