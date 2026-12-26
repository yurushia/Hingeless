//! Places a moment's pieces of the bottom screen over the top one.

use zakuro_gpu::Panel;

use crate::kit::{Anchor, Moment, PanelSpec};
use crate::scene::Scene;

/// how far the cursor's tile and the like reach around what is avoided, as shares of the top screen.
const CLEAR: [f32; 2] = [0.02, 0.0];
/// the cursor hangs over the tile it points at.
const BELOW: f32 = 0.16;

/// frames something has to be in the panels' way before they change sides, longer than the camera
/// takes to follow the cursor, and frames their own side has to be clear before they go back.
const IN_THE_WAY: u32 = 20;
const CLEAR_AGAIN: u32 = 45;

#[derive(Default)]
pub struct Layout {
    /// the panels stand on the other side than the kit says.
    mirrored: bool,
    /// frames in a row they would be better off on the other side.
    better: u32,
    moment: String,
}

impl Layout {
    /// the panels to draw now, over a top screen of this width by 240, at this size of the kit's.
    pub fn panels(&mut self, moment: Option<&Moment>, scene: &Scene, width: f32, size: f32) -> Vec<Panel> {
        let Some(moment) = moment else { return Vec::new() };
        let size = fitting(&moment.panels, width, size);
        let specs: Vec<PanelSpec> = moment.panels.iter().map(|spec| spec.sized(size)).collect();
        let place = |mirrored: bool| -> Vec<Panel> { specs.iter().filter_map(|spec| panel(spec, scene, width, mirrored)).collect() };
        let hidden = |panels: &[Panel]| {
            let spans = moment.avoid.iter().flat_map(|marker| scene.spans(marker));
            spans.copied().any(|span| panels.iter().any(|panel| overlap(panel.place, span)))
        };
        let (home, away) = (place(false), place(true));
        let (home_clear, away_clear) = (!hidden(&home), !hidden(&away));
        if self.moment != moment.name {
            self.moment.clone_from(&moment.name);
            self.mirrored = !home_clear && away_clear;
            self.better = 0;
        }
        let (better, enough) = if self.mirrored { (home_clear, CLEAR_AGAIN) } else { (!home_clear && away_clear, IN_THE_WAY) };
        self.better = if better { self.better + 1 } else { 0 };
        if self.better >= enough {
            self.mirrored = !self.mirrored;
            self.better = 0;
        }
        if self.mirrored { away } else { home }
    }
}

/// the size wanted, or the largest under it at which the panels stay on the screen and off each other.
fn fitting(specs: &[PanelSpec], width: f32, wanted: f32) -> f32 {
    let mut size = wanted;
    while size > 1.0 {
        let places: Vec<[f32; 4]> = specs.iter().map(|spec| placed(&spec.sized(size), width, false)).collect();
        let on_screen = |[x, y, w, h]: &[f32; 4]| *x >= 0.0 && *y >= 0.0 && x + w <= width && y + h <= 240.0;
        let apart = |[x, y, w, h]: &[f32; 4], [left, top, across, down]: &[f32; 4]| x + w <= *left || left + across <= *x || y + h <= *top || top + down <= *y;
        // sides that touch at the kit's size are the same piece's, and stay so
        let clear = places.iter().enumerate().all(|(at, place)| places[..at].iter().enumerate().all(|(other, against)| specs[at].to == specs[other].to || apart(place, against)));
        if clear && places.iter().all(on_screen) {
            return size;
        }
        size -= 0.05;
    }
    wanted.min(1.0)
}

/// where a panel that is whole stands, in the top screen's pixels.
fn placed(spec: &PanelSpec, width: f32, mirrored: bool) -> [f32; 4] {
    let (across, down) = (spec.from[2] * spec.size, spec.from[3] * spec.size);
    let anchor = if mirrored { spec.to.mirrored() } else { spec.to };
    let [dx, dy] = spec.shift;
    let left = match anchor {
        Anchor::Top | Anchor::Bottom => (width - across) / 2.0 + if mirrored { -dx } else { dx },
        Anchor::TopLeft | Anchor::BottomLeft => dx,
        Anchor::TopRight | Anchor::BottomRight => width - across - dx,
    };
    let top = match anchor {
        Anchor::Top | Anchor::TopLeft | Anchor::TopRight => dy,
        _ => 240.0 - down - dy,
    };
    [left, top, across, down]
}

fn overlap([x, y, width, height]: [f32; 4], [left, top, right, bottom]: [f32; 4]) -> bool {
    x < right + CLEAR[0] && left - CLEAR[0] < x + width && y < bottom + BELOW && top - CLEAR[1] < y + height
}

fn panel(spec: &PanelSpec, scene: &Scene, width: f32, mirrored: bool) -> Option<Panel> {
    if spec.when.as_ref().is_some_and(|marker| !scene.there(marker)) {
        return None;
    }
    if !spec.around.is_empty() {
        let spec = &PanelSpec { from: around(spec, scene)?, ..spec.clone() };
        return Some(shown(spec, spec.from, [0.0, 0.0], width, mirrored));
    }
    let [mut x, mut y, mut w, mut h] = spec.from;
    // what moved off the bottom screen's edge is cut from the panel, left and top
    let mut cut = [0.0, 0.0];
    if let Some(follow) = &spec.follow {
        let span = scene.spans(&follow.marker).first()?;
        x += span[0] * 320.0 - follow.rest[0];
        y += span[1] * 240.0 - follow.rest[1];
        cut = [(-x).max(0.0), (-y).max(0.0)];
        w = w.min(320.0 - x) - cut[0];
        h = h.min(240.0 - y) - cut[1];
        if w < 1.0 || h < 1.0 {
            return None;
        }
        (x, y) = (x.max(0.0), y.max(0.0));
    }
    Some(shown(spec, [x, y, w, h], cut, width, mirrored))
}

fn shown(spec: &PanelSpec, source: [f32; 4], cut: [f32; 2], width: f32, mirrored: bool) -> Panel {
    let [left, top, ..] = placed(spec, width, mirrored);
    let place = [(left + cut[0] * spec.size) / width, (top + cut[1] * spec.size) / 240.0, source[2] * spec.size / width, source[3] * spec.size / 240.0];
    Panel { source, place, radius: spec.round, shadow: spec.shadow, clear: false }
}

/// the part of a panel around its markers, on whole pixels so that it does not shimmer. none when there are none.
fn around(spec: &PanelSpec, scene: &Scene) -> Option<[f32; 4]> {
    let [x, y, w, h] = spec.from;
    let inside = |[left, top, right, bottom]: &[f32; 4]| *left >= x && *top >= y && *right <= x + w && *bottom <= y + h;
    let spans = spec.around.iter().flat_map(|marker| scene.spans(marker)).map(|[l, t, r, b]| [l * 320.0, t * 240.0, r * 320.0, b * 240.0]).filter(inside);
    let [left, top, right, bottom] = spans.reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])?;
    let [across, down] = spec.pad;
    let (left, top) = ((left - across).max(x).floor(), (top - down).max(y).floor());
    Some([left, top, (right + across).min(x + w).ceil() - left, (bottom + down).min(y + h).ceil() - top])
}

impl PanelSpec {
    /// the same panel at another size, its corner of the screen staying where it is.
    fn sized(&self, size: f32) -> PanelSpec {
        PanelSpec { size: self.size * size, shift: self.shift.map(|by| by * size), ..self.clone() }
    }
}

impl Anchor {
    fn mirrored(self) -> Anchor {
        match self {
            Anchor::TopLeft => Anchor::TopRight,
            Anchor::TopRight => Anchor::TopLeft,
            Anchor::BottomLeft => Anchor::BottomRight,
            Anchor::BottomRight => Anchor::BottomLeft,
            middle => middle,
        }
    }
}

#[cfg(test)]
mod tests {
    use zakuro_core::services::hid::PadState;
    use zakuro_gpu::Sprite;

    use super::*;
    use crate::kit::Kit;

    fn sprite(texture: (u32, u32, u32), bottom: bool, [left, top, width, height]: [f32; 4]) -> Sprite {
        Sprite { bottom, texture, span: [left, top, left + width, top + height] }
    }

    /// the panels over a unit with the cursor there, after frames of it.
    fn over_a_unit(scene: &mut Scene, layout: &mut Layout, kit: &Kit, cursor: [f32; 2], frames: u32) -> Vec<Panel> {
        let sprites = [
            sprite((0xD, 256, 256), false, [0.64, 0.02, 0.36, 0.17]),
            sprite((0xD, 32, 32), false, [cursor[0], cursor[1], 0.062, 0.11]),
            sprite((0xD, 512, 256), true, [0.0, 0.0, 0.23, 0.33]),
        ];
        let mut panels = Vec::new();
        for _ in 0..frames {
            scene.frame(kit, &sprites.iter().collect::<Vec<_>>(), PadState::default());
            panels = layout.panels(scene.moment(kit), scene, 426.67, 1.0);
        }
        panels
    }

    #[test]
    fn a_panel_fits_what_is_there() {
        let kit = Kit::parse(r#"
kit = 1
name = "Test"
author = "Hingeless"
version = 1
title_ids = ["00040000000A0500"]
[markers]
bar = { screen = "bottom", texture = "none", at = [0.0, 0.617, 1.0, 0.167] }
icon = { screen = "bottom", texture = "4:256x128", at = [[0.0, 1.0], 0.633, 0.106, 0.142] }
[[moments]]
name = "fight"
when = ["bar"]
panels = [{ from = [0, 148, 320, 40], to = "bottom-right", around = ["icon"], pad = [4, 2] }]
"#).unwrap();
        let bar = Sprite { texture: zakuro_gpu::NO_TEXTURE, ..sprite((0, 0, 0), true, [0.0, 0.617, 1.0, 0.167]) };
        let icon = |left: f32| sprite((4, 256, 128), true, [left, 0.633, 0.106, 0.142]);
        let icons = [icon(0.2), icon(0.32), icon(0.44)];
        let panels = |count: usize| {
            let mut scene = Scene::default();
            scene.frame(&kit, &std::iter::once(&bar).chain(&icons[..count]).collect::<Vec<_>>(), PadState::default());
            Layout::default().panels(scene.moment(&kit), &scene, 426.67, 1.0)
        };
        let (two, three) = (panels(2)[0], panels(3)[0]);
        assert!(three.source[2] > two.source[2] + 30.0);
        // both end at the same place on the right
        let right = |panel: &Panel| panel.place[0] + panel.place[2];
        assert!((right(&two) - right(&three)).abs() < 0.001);
        // with none of them there, it is left out
        assert!(panels(0).is_empty());
    }

    #[test]
    fn the_stats_stand_clear_of_the_cursor() {
        let kit = Kit::built_in(0x0004_0000_000A_0500).expect("Awakening has a kit");
        let (mut scene, mut layout) = (Scene::default(), Layout::default());
        let side = |panels: &[Panel]| if panels[0].place[0] > 0.5 { "right" } else { "left" };
        assert_eq!(side(&over_a_unit(&mut scene, &mut layout, &kit, [0.45, 0.4], 30)), "right");
        // the cursor on its way through leaves them, one that stays moves them
        assert_eq!(side(&over_a_unit(&mut scene, &mut layout, &kit, [0.8, 0.7], 10)), "right");
        assert_eq!(side(&over_a_unit(&mut scene, &mut layout, &kit, [0.8, 0.7], 20)), "left");
        assert_eq!(side(&over_a_unit(&mut scene, &mut layout, &kit, [0.45, 0.4], 50)), "right");
    }

    #[test]
    fn every_game_has_its_unit_page_up() {
        // the cursor and the plate of the unit under it, as each game draws them
        let games = [
            (0x0004_0000_0017_9800, "unit"),
            (0x0004_0000_001B_4000, "unit"),
        ];
        for (title, name) in games {
            let kit = Kit::built_in(title).expect("the game has a kit");
            let moment = kit.moments.iter().find(|moment| moment.name == name).expect("it knows a unit");
            let page = moment.page.as_ref().expect("a unit has a page");
            assert!(kit.pages.contains_key(page) && !moment.panels.is_empty(), "{title:016X}");
            assert_eq!(moment.avoid, ["cursor"], "{title:016X}");
        }
    }

    #[test]
    fn bigger_panels_stay_on_the_screen_and_apart() {
        let kit = Kit::built_in(0x0004_0000_000A_0500).unwrap();
        for moment in &kit.moments {
            for width in [400.0, 426.67] {
                let size = fitting(&moment.panels, width, 1.5);
                assert!((1.0..=1.5).contains(&size), "{} at {size}", moment.name);
                for spec in &moment.panels {
                    let [x, y, w, h] = placed(&spec.sized(size), width, false);
                    assert!(size == 1.0 || (x >= 0.0 && y >= 0.0 && x + w <= width && y + h <= 240.0), "{}", moment.name);
                }
            }
        }
        assert_eq!(fitting(&kit.moments[0].panels, 426.67, 0.8), 0.8);
    }

    #[test]
    fn nothing_known_on_the_screens_shows_no_panels() {
        let kit = Kit::built_in(0x0004_0000_000A_0500).unwrap();
        let (mut scene, mut layout) = (Scene::default(), Layout::default());
        scene.frame(&kit, &[], PadState::default());
        assert!(layout.panels(scene.moment(&kit), &scene, 426.67, 1.0).is_empty());
    }
}
