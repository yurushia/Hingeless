//! Position HD dialogue sprites at their visible ink edges. The console
//! still chooses every character, row and reveal tick. A prefix must look
//! the same when another character appears, so never justify a whole line.
use super::{Draw, Geometry, Inputs, Pass, Replaced};
use crate::pack::{DialogueSheet, Picture};
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct Layout {
    pub(crate) sheets: &'static [DialogueSheet],
    last: Option<Pen>,
    twin: Adjustment,
}

// Distances in guest pixels. The upper LCD is rotated, so vertical
// alignment changes the viewport's X axis, and tracking changes Y.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Adjustment {
    pub left: f32,
    pub rise: f32,
    pub stretch: f32,
}

#[derive(Clone, Copy, Debug, Default)]
struct Ink {
    ch: u8,
    left: f32,
    right: f32,
    rise: f32,
    stretch: f32,
}

#[derive(Clone, Copy, Default)]
struct Bounds {
    top: f32,
    bottom: f32,
}

// Use the installed letters as references. Packs disagree on the baseline,
// and matching the bounding box of a descender would pull it up into the line.
fn align(cells: &mut [Option<Ink>], bounds: &[Bounds]) {
    let samples = |letters: &[u8], bottom: bool| {
        let mut values: Vec<_> = cells
            .iter()
            .zip(bounds)
            .filter_map(|(ink, b)| {
                let ch = ink.as_ref()?.ch;
                letters
                    .contains(&ch)
                    .then_some(if bottom { b.bottom } else { b.top })
            })
            .collect();
        if values.len() < 4 {
            return None;
        }
        values.sort_unstable_by(f32::total_cmp);
        Some(values[values.len() / 2])
    };
    const CAPS: &[u8] = b"ABDEFGHIKLMNPRTUVWXYZ";
    const LOWER: &[u8] = b"acemnorsuvwxz";
    let Some(base) = samples(b"EHIKLMNablmnru", true) else {
        return;
    };
    let cap = samples(CAPS, false);
    let lower = samples(LOWER, false);
    for (cell, b) in cells.iter_mut().zip(bounds) {
        let Some(ink) = cell else { continue };
        let descender = b"gjpqy".contains(&ink.ch);
        let target = match ink.ch {
            b'Q' => continue,
            b'A'..=b'Z' | b'b' | b'd' | b'f' | b'h' | b'i' | b'j' | b'k' | b'l' => cap,
            b't' => None,
            b'a'..=b'z' => lower,
            _ => continue,
        };
        if descender {
            if let Some(top) = target {
                ink.rise = (b.top - top).clamp(-0.5, 0.5);
            }
            continue;
        }
        let rise = b.bottom - base;
        if rise.abs() > 0.625 {
            continue;
        }
        // Snap both edges when the height discrepancy is only a few HD
        // texels. Leave distinct letter proportions and ascenders intact.
        if let Some(top) = target {
            let stretch = (base - top) / (b.bottom - b.top) - 1.;
            if stretch.abs() <= 0.04 {
                ink.stretch = stretch;
            }
        }
        ink.rise = rise + ink.stretch * b.bottom;
    }
}

pub(super) struct Metrics {
    sheet: &'static DialogueSheet,
    cells: Vec<Option<Ink>>,
}

impl Layout {
    pub(crate) fn begin_list(&mut self) {
        self.last = None;
        self.twin = Adjustment::default();
    }

    // Read the actual uploaded image once, including reconstructed cells.
    // Keep only small per-letter adjustments when the CPU picture is released.
    pub(super) fn measure(&self, hash: u64, image: &Picture) -> Option<Box<Metrics>> {
        let sheet = self.sheets.iter().find(|s| s.hash == hash)?;
        let (w, h) = sheet.size;
        let (dx, dy) = sheet.pitch;
        if dx < 2
            || dy < 2
            || w < dx
            || h < dy
            || image.width <= w
            || image.width % w != 0
            || image.height % h != 0
            || image.width / w != image.height / h
        {
            return None;
        }
        let scale = image.width / w;
        let columns = w / dx;
        let count = columns * (h / dy);
        let mut bounds = vec![Bounds::default(); count as usize];
        let mut cells: Vec<_> = (0..count)
            .map(|i| {
                let ch = (sheet.ascii)(i)?;
                let x = (i % columns * dx + 1) * scale;
                let y = (i / columns * dy + 1) * scale;
                let (mut left, mut right) = ((dx - 1) * scale, 0);
                let mut vertical = Bounds {
                    top: dy as f32,
                    bottom: 0.,
                };
                for row in y..y + (dy - 1) * scale {
                    let start = ((row * image.width + x) * 4) as usize;
                    let pixels = image
                        .texels
                        .get(start..start + ((dx - 1) * scale * 4) as usize)?;
                    let solid = |rgba: &[u8]| rgba[3] >= 120;
                    if let Some(l) = pixels.chunks_exact(4).position(solid) {
                        vertical.top = vertical.top.min((row - y) as f32 / scale as f32);
                        vertical.bottom = (row + 1 - y) as f32 / scale as f32;
                        left = left.min(l as u32);
                        right = right.max(1 + pixels.chunks_exact(4).rposition(solid)? as u32);
                    }
                }
                bounds[i as usize] = vertical;
                (right > left).then_some(Ink {
                    ch,
                    left: left as f32 / scale as f32,
                    right: right as f32 / scale as f32,
                    ..Ink::default()
                })
            })
            .collect();
        align(&mut cells, &bounds);
        Some(Box::new(Metrics { sheet, cells }))
    }

    pub(super) fn shift(
        &mut self,
        draw: &Draw,
        replaced: &HashMap<u64, Replaced>,
        pass: Pass,
    ) -> Adjustment {
        if self.sheets.is_empty() {
            return Adjustment::default();
        }
        // The interpolated pass follows its real draw, never typeset it twice.
        if pass == Pass::Twin {
            return self.twin;
        }
        let next = (|| {
            if draw.height != 400 {
                return None;
            }
            let tex = draw.textures[0].as_ref()?;
            let metrics = tex
                .replacement
                .as_ref()
                .and_then(|m| replaced.get(&m.hash()))
                .and_then(|r| r.glyphs.as_deref());
            let size = (tex.width, tex.height);
            let sheet = match metrics {
                Some(m) if size == m.sheet.size => m.sheet,
                // A partial pack can leave a native letter or symbol between
                // two HD glyphs. Only carry the existing offset through it.
                None if self.last.is_some() => self.sheets.iter().find(|s| s.size == size)?,
                _ => return None,
            };
            Quad::read(draw)?.pen(sheet, metrics)
        })();
        let shift = match next {
            Some(p) if p.width == 0. => Adjustment::default(), // a zero-width space draw may be culled entirely
            Some(p) => Adjustment {
                left: self.place(p),
                rise: p.ink.rise - (240. - p.line) * p.ink.stretch,
                stretch: p.ink.stretch,
            },
            None => {
                self.last = None;
                Adjustment::default()
            }
        };
        self.twin = if pass == Pass::Twinned {
            shift
        } else {
            Adjustment::default()
        };
        shift
    }

    fn place(&mut self, mut p: Pen) -> f32 {
        if let Some(prev) = self
            .last
            .filter(|prev| prev.line == p.line && prev.scale == p.scale)
        {
            let gap = (p.x - prev.x) / p.scale - prev.width;
            if (-0.25..=9.).contains(&gap) {
                if p.ink.ch == 0 || prev.ink.ch == 0 {
                    p.shift = prev.shift;
                } else {
                    let space = (p.x - prev.x) / p.scale - prev.ink.right + p.ink.left;
                    let want = spacing(prev.ink.ch, p.ink.ch, gap);
                    // Don't push a glyph past its original right edge. The
                    // game's line fitting and return marker count on that edge.
                    p.shift = (prev.shift + (space - want) * p.scale).max(0.);
                }
            }
        }
        self.last = (p.ink.ch != 0 || p.shift > 0.).then_some(p);
        p.shift
    }
}

fn spacing(a: u8, b: u8, gap: f32) -> f32 {
    if gap >= 3.5 {
        return 4.1;
    }
    // The tips of diagonals and overhangs leave more white space than
    // two upright strokes at the same bounding-box distance.
    match (a, b) {
        (b'y' | b'v' | b'w' | b'T' | b'V' | b'Y', b',' | b'.') => 0.42,
        (_, b',' | b'.' | b';' | b':') => 0.88,
        (_, b'?' | b'!') => 1.05,
        (b'\'', _) | (_, b'\'') => 1.,
        (b'k' | b'K' | b'X' | b'x', b'e' | b'o' | b'c') => 0.78,
        (
            b't' | b'r' | b'f' | b'V' | b'W' | b'T' | b'y' | b'v' | b'w',
            b'a' | b'c' | b'e' | b'o' | b'u',
        ) => 1.,
        (b'o' | b'e' | b'a', b'v' | b'w' | b'y') | (b'r', b't') => 1.08,
        (b'o' | b'g' | b'e' | b'c', b'o' | b'a' | b'e') => 1.2,
        (_, b'o' | b'd' | b'g' | b'e' | b'c') => 1.28,
        (
            b'a' | b'd' | b'i' | b'l' | b'n' | b'h' | b'm' | b'u',
            b'i' | b'l' | b'n' | b'h' | b'm' | b'u' | b'k' | b'r',
        ) => 1.56,
        _ => 1.36,
    }
}

#[derive(Clone, Copy)]
struct Pen {
    x: f32,
    line: f32,
    width: f32,
    scale: f32,
    ink: Ink,
    shift: f32,
}

struct Quad {
    x: f32,
    line: f32,
    z: f32,
    width: f32,
    u: f32,
    v: f32,
    du: f32,
    dv: f32,
}

impl Quad {
    // The GPU shader receives logical pixels. For CPU placement (including
    // Deck), undo the upper screen's rotation and its vertical supersampling.
    fn read(d: &Draw) -> Option<Self> {
        match d.geometry {
            Geometry::Shaded(s) => {
                let Inputs::Decoded([a, b, c, _]) = s.inputs else {
                    return None;
                };
                if s.unit.float_uniforms[1] != [-0.005, 0., 0., 1.] {
                    return None;
                }
                Some(Self {
                    x: a[0][0],
                    line: a[0][1],
                    z: a[0][2],
                    width: c[0][0] - a[0][0],
                    u: a[2][0],
                    v: a[2][1],
                    du: c[2][0] - a[2][0],
                    dv: b[2][1] - a[2][1],
                })
            }
            Geometry::Placed {
                vertices: [a, b, c, _],
                ..
            } if a.inv_w == 1. => {
                let [u, v] = a.texcoords_over_w[0];
                Some(Self {
                    x: 400. - a.y,
                    line: 240. - a.x * 240. / d.width as f32,
                    z: -a.z,
                    width: a.y - c.y,
                    u,
                    v: 1. - v,
                    du: c.texcoords_over_w[0][0] - u,
                    dv: v - b.texcoords_over_w[0][1],
                })
            }
            _ => None,
        }
    }

    fn pen(self, sheet: &DialogueSheet, metrics: Option<&Metrics>) -> Option<Pen> {
        let q = self;
        // Top-screen dialogue plane only. The same sheets are used for
        // portraits, battle statistics, location names and choice rows.
        if let Some(line) = sheet.speaker_line {
            if q.z.abs() > 0.0001 || (q.line - line as f32).abs() > 0.01 {
                return None;
            }
        } else if (q.z - 0.80078125).abs() > 0.0001 || !(178.0..=224.0).contains(&q.line) {
            return None;
        }
        let (w, h) = sheet.size;
        let (dx, dy) = sheet.pitch;
        let u = (q.u * w as f32).round() as u32;
        let v = (q.v * h as f32).round() as u32;
        if u >= w
            || v >= h
            || u % dx != 1
            || v % dy != 1
            || (q.dv * h as f32 - (dy - 1) as f32).abs() > 0.01
        {
            return None;
        }
        let width = (q.du * w as f32).round();
        let cell = (v / dy * (w / dx) + u / dx) as usize;
        let mut ink = metrics
            .and_then(|m| m.cells.get(cell).copied().flatten())
            .unwrap_or(Ink {
                ch: 0,
                left: 0.,
                right: width,
                ..Ink::default()
            });
        ink.right = ink.right.min(width);
        let scale = if width == 0. {
            1.
        } else {
            (q.width / width * 16.).round() / 16.
        };
        if !(0.75..=1.125).contains(&scale)
            || width < 0.
            || width > dx as f32
            || (width > 0. && ink.right <= ink.left)
        {
            return None;
        }
        Some(Pen {
            x: q.x,
            line: q.line,
            width,
            scale,
            ink,
            shift: 0.,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHEET: DialogueSheet = DialogueSheet {
        hash: 1,
        size: (16, 8),
        pitch: (8, 8),
        speaker_line: None,
        ascii: |i| (i == 0).then_some(b'y'),
    };

    #[test]
    fn only_bound_hd_cells_contribute_ink_in_guest_texels() {
        let layout = Layout {
            sheets: &[SHEET],
            ..Layout::default()
        };
        let mut picture = Picture {
            width: 32,
            height: 16,
            texels: vec![0; 32 * 16 * 4],
            levels: vec![],
        };
        for (x, y, alpha) in [(2, 5, 10), (3, 5, 170), (11, 13, 255), (18, 4, 255)] {
            picture.texels[(y * 32 + x) * 4 + 3] = alpha;
        }
        let m = layout.measure(1, &picture).unwrap();
        assert_eq!(m.cells.len(), 2);
        let ink = m.cells[0].unwrap();
        assert_eq!((ink.left, ink.right), (0.5, 5.));
        assert!(m.cells[1].is_none());
        assert!(layout.measure(2, &picture).is_none());
        picture.height = 8;
        assert!(layout.measure(1, &picture).is_none());
        picture.width = 16;
        assert!(layout.measure(1, &picture).is_none());
    }

    #[test]
    fn body_sheet_requires_the_dialogue_plane_and_grid() {
        let sample = |line, z, u| {
            Quad {
                x: 50.,
                line,
                z,
                width: 7.,
                u,
                v: 1. / 8.,
                du: 7. / 16.,
                dv: 7. / 8.,
            }
            .pen(&SHEET, None)
        };
        let plane = 0.80078125;
        assert!(sample(190., plane, 1. / 16.).is_some());
        assert!(sample(162., plane, 1. / 16.).is_none());
        assert!(sample(190., 0.75, 1. / 16.).is_none());
        assert!(sample(190., plane, 2. / 16.).is_none());
    }

    fn glyph(ch: u8, x: f32) -> Pen {
        Pen {
            x,
            line: 190.,
            width: 7.,
            scale: 1.,
            ink: Ink {
                ch,
                left: 0.5,
                right: 6.5,
                ..Ink::default()
            },
            shift: 0.,
        }
    }

    #[test]
    fn revealed_prefix_stays_put_and_new_lines_keep_their_anchor() {
        let mut layout = Layout::default();
        let text = [
            glyph(b'a', 50.),
            glyph(b'y', 59.),
            glyph(b',', 68.),
            glyph(b'w', 81.),
        ];
        let offsets = text.map(|g| layout.place(g));
        assert_eq!(offsets[0], 0.);
        let [letters, comma, word] = std::array::from_fn(|i| {
            let (l, r) = (text[i], text[i + 1]);
            (r.x - offsets[i + 1] + r.ink.left) - (l.x - offsets[i] + l.ink.right)
        });
        assert!(comma > 0. && comma < letters && letters < word && word < 6.);
        for count in 1..=text.len() {
            layout.begin_list();
            for i in 0..count {
                assert_eq!(layout.place(text[i]), offsets[i]);
            }
        }
        assert_eq!(
            layout.place(Pen {
                line: 206.,
                ..glyph(b'p', 90.)
            }),
            0.
        );
        assert_eq!(layout.place(glyph(b'a', 50.)), 0.);
        assert_eq!(layout.place(glyph(b'i', 57.)), 0.);
    }

    #[test]
    fn partial_pack_keeps_a_native_symbol_in_the_same_run() {
        let mut layout = Layout::default();
        assert_eq!(layout.place(glyph(0, 40.)), 0.);
        assert_eq!(layout.place(glyph(b'a', 50.)), 0.);
        let shift = layout.place(glyph(b'b', 59.));
        assert!(shift > 0.);
        assert_eq!(layout.place(glyph(0, 68.)), shift);
        assert_eq!(layout.place(glyph(b'd', 77.)), shift);
        assert_eq!(layout.place(glyph(b'e', 112.)), 0.);
    }

    #[test]
    fn speaker_sheet_ignores_body_and_other_zero_depth_text() {
        let sheet = DialogueSheet {
            speaker_line: Some(175),
            ..SHEET
        };
        let at = |line, z| {
            Quad {
                x: 40.,
                line,
                z,
                width: 7.,
                u: 1. / 16.,
                v: 1. / 8.,
                du: 7. / 16.,
                dv: 7. / 8.,
            }
            .pen(&sheet, None)
        };
        assert!(at(175., 0.).is_some());
        assert!(at(175., 0.80078125).is_none());
        assert!(at(190., 0.80078125).is_none());
        assert!(at(174., 0.).is_none());
    }

    #[test]
    fn match_cap_height_and_baseline_but_keep_descenders_and_punctuation() {
        let text = b"EHIKamnrdkg,";
        let mut glyphs = text.map(|ch| {
            Some(Ink {
                ch,
                ..Ink::default()
            })
        });
        let bounds = text.map(|ch| {
            let (top, bottom) = match ch {
                b'd' => (29., 107.),
                b'k' => (26., 103.),
                b'a' => (46., 104.),
                b'm' | b'n' | b'r' => (47., 104.),
                b'g' => (43., 122.),
                b',' => (100., 122.),
                _ => (27., 104.),
            };
            Bounds {
                top: top / 8.,
                bottom: bottom / 8.,
            }
        });
        align(&mut glyphs, &bounds);
        for (cell, b) in glyphs.iter().zip(bounds) {
            let ink = cell.unwrap();
            let mapped = |y: f32| (y * (1. + ink.stretch) - ink.rise) * 8.;
            let top = mapped(b.top);
            let bottom = mapped(b.bottom);
            if ink.ch == b',' {
                assert_eq!((top, bottom), (100., 122.));
            } else if ink.ch == b'g' {
                assert_eq!(top, 47.);
                assert_eq!(bottom - top, 79.);
            } else {
                assert!((bottom - 104.).abs() < 0.001);
                let target = if b"amnr".contains(&ink.ch) { 47. } else { 27. };
                assert!((top - target).abs() < 0.001);
            }
        }
    }

    #[test]
    fn open_and_closed_edges_use_different_tracking() {
        assert!(spacing(b'k', b'e', 1.) < spacing(b'n', b'd', 1.));
        assert!(spacing(b'n', b'd', 1.) < spacing(b'd', b'r', 1.));
        assert_eq!(spacing(b'k', b'e', 5.), spacing(b'd', b'r', 5.));
    }
}
