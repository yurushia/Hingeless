//! An optional panel with the presented frame rate and the game's speed.
//! It repaints twice a second, so measuring does not slow the game down.
use crate::{pacing::STEP, Result};
use ab_glyph::{point, Font, FontRef, ScaleFont};
use sdl3::{
    pixels::PixelFormat,
    render::{FRect, Texture, TextureCreator, WindowCanvas},
    video::WindowContext,
};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

const REFRESH: Duration = Duration::from_millis(500);
/// About two seconds of frames at 60 Hz.
const HISTORY: usize = 120;
/// The layout uses the coordinates of a 720-line picture.
const LINES: f32 = 720.;
const MARGIN: f32 = 14.;
const PAD: f32 = 12.;
const GRAPH: f32 = 24.;
/// Between the baselines of two lines of small text.
const LINE: f32 = 18.;
/// A panel's first line starts below this.
const TOP: f32 = 8.;
/// Where a row's first value ends.
const COLUMN: f32 = 176.;
const WIDTH: f32 = 2. * PAD + 2. * HISTORY as f32;
/// A strip has lines this high, with this much space around each divider.
const STRIP: f32 = 28.;
const GAP: f32 = 10.;
/// Between two words in a strip.
const WORD: f32 = 5.;
/// The strip's graph has the newest half of the history.
const SHORT: usize = HISTORY / 2;

const TEXT: [u8; 3] = [0xf1, 0xf3, 0xf7];
const MUTED: [u8; 3] = [0xa6, 0xaf, 0xbf];
const DIVIDER: [u8; 3] = [0x4a, 0x52, 0x60];
const GOOD: [u8; 3] = [0x8f, 0xae, 0xf2];
const SLOW: [u8; 3] = [0xf2, 0xb8, 0x72];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Reading {
    fps: f64,
    /// Guest time over real time.
    speed: f64,
    /// Mean time to run and draw one tick, without waiting for the display.
    work: Option<Duration>,
}

/// A line below the graph, such as a temperature. Either text may be empty.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub label: &'static str,
    pub value: String,
    pub detail: String,
}

/// Where the panel is on the screen, each from 0 (left, top) to 1 (right, bottom).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place(pub f32, pub f32);

/// How the panel looks, and which of its own readings it shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub place: Place,
    /// A strip with everything side by side.
    pub horizontal: bool,
    pub fps: bool,
    pub speed: bool,
    pub frame_time: bool,
    pub graph: bool,
    pub driver: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            place: Place(0., 0.),
            horizontal: false,
            fps: true,
            speed: true,
            frame_time: true,
            graph: true,
            driver: true,
        }
    }
}

/// One part of the strip: text in one or two colors, or the graph.
enum Part {
    Text(Vec<([u8; 3], String)>),
    Graph,
}

pub struct Panel {
    style: Style,
    font: FontRef<'static>,
    gpu: String,
    since: Option<Instant>,
    last: Option<Instant>,
    frames: u32,
    ticks: u32,
    work: Duration,
    worked: u32,
    intervals: VecDeque<Duration>,
    reading: Reading,
    rows: Vec<Row>,
    stale: bool,
}

impl Panel {
    pub fn new(font: &'static [u8], gpu: String) -> Result<Self> {
        Ok(Self {
            style: Style::default(),
            font: FontRef::try_from_slice(font)?,
            gpu,
            since: None,
            last: None,
            frames: 0,
            ticks: 0,
            work: Duration::ZERO,
            worked: 0,
            intervals: VecDeque::with_capacity(HISTORY),
            reading: Reading::default(),
            rows: Vec::new(),
            stale: true,
        })
    }

    /// Whether the font can show the numbers and labels. The GPU name is extra.
    pub fn legible(&self) -> bool {
        "0123456789.% FPS Speed Frame time ms CPU, game only GPU Battery Charging Power use +°C W"
            .chars()
            .all(|c| self.font.glyph_id(c).0 != 0)
    }

    pub fn style(&mut self, style: Style) {
        self.stale |= self.style != style;
        self.style = style;
    }

    /// Readings only the host can take. They stay until the next ones.
    pub fn show(&mut self, rows: Vec<Row>) {
        self.stale |= self.rows != rows;
        self.rows = rows;
    }

    /// Time spent in a menu is not a slow frame.
    pub fn restart(&mut self) {
        self.since = None;
        self.last = None;
    }

    /// Call once per guest tick, whether or not it is drawn.
    pub fn tick(&mut self) {
        self.ticks += 1;
    }

    /// Call after each present. An interpolated picture has no work of its own.
    pub fn presented(&mut self, now: Instant, work: Option<Duration>) {
        if let Some(last) = self.last.replace(now) {
            if self.intervals.len() == HISTORY {
                self.intervals.pop_front();
            }
            self.intervals.push_back(now.duration_since(last));
        }
        let Some(since) = self.since else {
            self.since = Some(now);
            (self.frames, self.ticks) = (0, 0);
            (self.work, self.worked) = (Duration::ZERO, 0);
            return;
        };
        self.frames += 1;
        if let Some(work) = work {
            self.work += work;
            self.worked += 1;
        }
        let elapsed = now.duration_since(since);
        if elapsed < REFRESH {
            return;
        }
        self.reading = Reading {
            fps: f64::from(self.frames) / elapsed.as_secs_f64(),
            speed: STEP.as_secs_f64() * f64::from(self.ticks) / elapsed.as_secs_f64(),
            work: (self.worked != 0).then(|| self.work / self.worked),
        };
        self.stale = true;
        self.since = Some(now);
        (self.frames, self.ticks) = (0, 0);
        (self.work, self.worked) = (Duration::ZERO, 0);
    }

    /// Draw over the finished picture, just before presenting it.
    pub fn draw<'a>(
        &mut self,
        canvas: &mut WindowCanvas,
        creator: &'a TextureCreator<WindowContext>,
        layer: &mut Option<Texture<'a>>,
    ) -> Result<()> {
        let (width, height) = canvas.output_size()?;
        let k = height as f32 / LINES;
        let room = width as f32 / k - 2. * MARGIN;
        let (w, h) = self.size(k, room);
        if w == 0 {
            return Ok(());
        }
        if layer.as_ref().is_none_or(|t| {
            let q = t.query();
            (q.width, q.height) != (w, h)
        }) {
            let tex = creator.create_texture_streaming(PixelFormat::RGBA32, w, h)?;
            // SAFETY: the texture and its renderer live on this thread.
            if !unsafe {
                sdl3::sys::render::SDL_SetTextureBlendMode(
                    tex.raw(),
                    sdl3::sys::blendmode::SDL_BLENDMODE_BLEND_PREMULTIPLIED,
                )
            } {
                return Err(sdl3::get_error().into());
            }
            *layer = Some(tex);
            self.stale = true;
        }
        let tex = layer.as_mut().unwrap();
        if std::mem::take(&mut self.stale) {
            tex.update(None, &self.paint(k, room).data, w as usize * 4)?;
        }
        let margin = MARGIN * k;
        let at = |place: f32, all: u32, own: u32| {
            (margin + place * (all as f32 - 2. * margin - own as f32)).round()
        };
        let Place(x, y) = self.style.place;
        let dst = FRect::new(at(x, width, w), at(y, height, h), w as f32, h as f32);
        canvas.copy(tex, None, dst)?;
        Ok(())
    }

    /// Nothing at all when every reading is off.
    fn size(&self, k: f32, room: f32) -> (u32, u32) {
        let (w, h) = if self.style.horizontal {
            let lines = self.lines(room);
            let widest = lines
                .iter()
                .map(|line| self.line_width(line))
                .fold(0., f32::max);
            (widest + 2. * PAD, STRIP * lines.len() as f32)
        } else {
            let y = self.column(None, k);
            (WIDTH, if y > TOP { y + 11. } else { 0. })
        };
        if h == 0. {
            return (0, 0);
        }
        ((w * k).ceil() as u32, (h * k).ceil() as u32)
    }

    fn paint(&self, k: f32, room: f32) -> Image {
        let (w, h) = self.size(k, room);
        let mut img = Image::panel(w, h, if self.style.horizontal { 8. } else { 12. } * k);
        if self.style.horizontal {
            self.strip(&mut img, k, room);
        } else {
            self.column(Some(&mut img), k);
        }
        img
    }

    fn speed(&self) -> ([u8; 3], String) {
        let speed = self.reading.speed;
        (
            if speed < 0.97 { SLOW } else { TEXT },
            format!("{:.0}%", speed * 100.),
        )
    }

    fn frame_time(&self) -> Option<([u8; 3], String)> {
        let work = self.reading.work?;
        let color = if work > STEP { SLOW } else { TEXT };
        Some((color, format!("{:.1} ms", work.as_secs_f64() * 1000.)))
    }

    /// The panel from top to bottom. Without an image it only finds the last line.
    fn column(&self, mut img: Option<&mut Image>, k: f32) -> f32 {
        let right = WIDTH - PAD;
        let on = self.style;
        let mut y = TOP;
        if on.fps {
            y += 23.;
            if let Some(img) = &mut img {
                let end = self.text(
                    img,
                    k,
                    PAD,
                    y,
                    25.,
                    TEXT,
                    &format!("{:.0}", self.reading.fps),
                );
                self.text(img, k, end + 5., y, 13., MUTED, "FPS");
                if on.speed {
                    let (color, speed) = self.speed();
                    self.right(img, k, right, y, 16., color, &speed);
                }
            }
        }
        let mut line = |img: &mut Option<&mut Image>, label, value: Option<([u8; 3], String)>| {
            y += LINE;
            if let Some(img) = img {
                self.text(img, k, PAD, y, 13., MUTED, label);
                if let Some((color, value)) = value {
                    self.right(img, k, right, y, 13., color, &value);
                }
            }
        };
        if on.speed && !on.fps {
            line(&mut img, "Speed", Some(self.speed()));
        }
        if on.frame_time {
            line(&mut img, "Frame time", self.frame_time());
        }
        if on.graph {
            y += 7. + GRAPH;
            if let Some(img) = &mut img {
                self.graph(img, k, [right, y], GRAPH, HISTORY);
            }
        }
        for row in &self.rows {
            y += LINE;
            if let Some(img) = &mut img {
                self.text(img, k, PAD, y, 13., MUTED, row.label);
                self.right(img, k, COLUMN, y, 13., TEXT, &row.value);
                self.right(img, k, right, y, 13., TEXT, &row.detail);
            }
        }
        if on.driver && !self.gpu.is_empty() {
            y += LINE;
            if let Some(img) = &mut img {
                self.text(img, k, PAD, y, 12., MUTED, &self.driver(right - PAD));
            }
        }
        y
    }

    /// The driver's name, cut to a width.
    fn driver(&self, room: f32) -> String {
        let mut name = self.gpu.clone();
        let mut kept = self.gpu.as_str();
        while !kept.is_empty() && self.width(12., &name) > room {
            kept = &kept[..kept.char_indices().next_back().map_or(0, |(at, _)| at)];
            name = format!("{}…", kept.trim_end());
        }
        name
    }

    /// The newest frames at the right. Full height is three guest ticks, or 20 FPS.
    fn graph(&self, img: &mut Image, k: f32, [right, base]: [f32; 2], height: f32, count: usize) {
        for (i, interval) in self.intervals.iter().rev().take(count).enumerate() {
            let level = (interval.as_secs_f32() / (3. * STEP.as_secs_f32())).min(1.);
            let color = if *interval > STEP * 3 / 2 { SLOW } else { GOOD };
            let x = right - 2. * (i + 1) as f32;
            let top = base - (height * level).max(1.);
            img.fill([x * k, top * k, (x + 1.4) * k, base * k], color);
        }
    }

    fn parts(&self) -> Vec<Part> {
        let on = self.style;
        let named = |label: &str, values: Vec<([u8; 3], String)>| {
            let label = (MUTED, label.to_owned());
            Part::Text(std::iter::once(label).chain(values).collect())
        };
        let mut parts = Vec::new();
        if on.fps {
            let fps = (TEXT, format!("{:.0}", self.reading.fps));
            parts.push(Part::Text(vec![fps, (MUTED, "FPS".into())]));
        }
        if on.speed {
            parts.push(named("Speed", vec![self.speed()]));
        }
        if on.frame_time {
            parts.push(named("Frame time", self.frame_time().into_iter().collect()));
        }
        if on.graph {
            parts.push(Part::Graph);
        }
        for row in &self.rows {
            let values = [&row.value, &row.detail]
                .into_iter()
                .filter(|v| !v.is_empty());
            parts.push(named(
                row.label,
                values.map(|v| (TEXT, v.clone())).collect(),
            ));
        }
        if on.driver && !self.gpu.is_empty() {
            parts.push(Part::Text(vec![(MUTED, self.driver(WIDTH))]));
        }
        parts
    }

    /// A changing digit must not move everything after it.
    fn steady(&self, text: &str) -> f32 {
        let digits = text.replace(|c: char| c.is_ascii_digit(), "0");
        self.width(13., &digits).ceil()
    }

    fn part_width(&self, part: &Part) -> f32 {
        match part {
            Part::Graph => 2. * SHORT as f32,
            Part::Text(words) => {
                let words = words.iter().map(|(_, word)| self.steady(word) + WORD);
                words.sum::<f32>() - WORD
            }
        }
    }

    fn line_width(&self, line: &[Part]) -> f32 {
        let gaps = 2. * GAP * line.len().saturating_sub(1) as f32;
        line.iter().map(|part| self.part_width(part)).sum::<f32>() + gaps
    }

    /// The strip continues on another line where the screen ends.
    fn lines(&self, room: f32) -> Vec<Vec<Part>> {
        let mut lines: Vec<Vec<Part>> = Vec::new();
        for part in self.parts() {
            let more = 2. * GAP + self.part_width(&part);
            match lines.last_mut() {
                Some(line) if self.line_width(line) + more <= room - 2. * PAD => line.push(part),
                _ => lines.push(vec![part]),
            }
        }
        lines
    }

    fn strip(&self, img: &mut Image, k: f32, room: f32) {
        for (i, line) in self.lines(room).iter().enumerate() {
            let y = STRIP * i as f32;
            let mut x = PAD;
            for (j, part) in line.iter().enumerate() {
                if j > 0 {
                    x += 2. * GAP;
                    let at = x - GAP;
                    img.fill(
                        [at * k, (y + 8.) * k, (at + 1.) * k, (y + 20.) * k],
                        DIVIDER,
                    );
                }
                let start = x;
                x += self.part_width(part);
                match part {
                    Part::Graph => self.graph(img, k, [x, y + 21.], 14., SHORT),
                    Part::Text(words) => {
                        let mut at = start;
                        for (color, word) in words {
                            self.text(img, k, at, y + 18.5, 13., *color, word);
                            at += self.steady(word) + WORD;
                        }
                    }
                }
            }
        }
    }

    fn width(&self, px: f32, s: &str) -> f32 {
        let font = self.font.as_scaled(px);
        s.chars().map(|c| font.h_advance(font.glyph_id(c))).sum()
    }

    fn right(&self, img: &mut Image, k: f32, x: f32, y: f32, px: f32, c: [u8; 3], s: &str) {
        self.text(img, k, x - self.width(px, s), y, px, c, s);
    }

    /// Returns the end of the text. `y` is its baseline.
    fn text(&self, img: &mut Image, k: f32, x: f32, y: f32, px: f32, c: [u8; 3], s: &str) -> f32 {
        let font = self.font.as_scaled(px * k);
        let mut cursor = x * k;
        for ch in s.chars() {
            let mut glyph = font.scaled_glyph(ch);
            glyph.position = point(cursor, (y * k).round());
            cursor += font.h_advance(glyph.id);
            if let Some(outline) = font.outline_glyph(glyph) {
                let origin = outline.px_bounds().min;
                outline.draw(|gx, gy, cover| {
                    img.blend(
                        origin.x as i32 + gx as i32,
                        origin.y as i32 + gy as i32,
                        c,
                        cover,
                    );
                });
            }
        }
        cursor / k
    }
}

/// Premultiplied RGBA, as SDL composes it.
struct Image {
    w: i32,
    h: i32,
    data: Vec<u8>,
}

impl Image {
    fn panel(w: u32, h: u32, radius: f32) -> Self {
        let (fw, fh) = (w as f32, h as f32);
        let mut data = Vec::with_capacity(w as usize * h as usize * 4);
        for y in 0..h {
            for x in 0..w {
                let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
                let dx = (radius - x).max(x - (fw - radius)).max(0.);
                let dy = (radius - y).max(y - (fh - radius)).max(0.);
                let a = 0.82 * (radius - dx.hypot(dy) + 0.5).clamp(0., 1.);
                data.extend([13., 16., 22., 255.].map(|c: f32| (c * a).round() as u8));
            }
        }
        Self {
            w: w as i32,
            h: h as i32,
            data,
        }
    }

    fn blend(&mut self, x: i32, y: i32, c: [u8; 3], cover: f32) {
        if !(0..self.w).contains(&x) || !(0..self.h).contains(&y) {
            return;
        }
        let at = (y * self.w + x) as usize * 4;
        let cover = cover.clamp(0., 1.);
        for (dst, src) in self.data[at..at + 4]
            .iter_mut()
            .zip([c[0], c[1], c[2], 255])
        {
            *dst = (f32::from(*dst) * (1. - cover) + f32::from(src) * cover).round() as u8;
        }
    }

    fn fill(&mut self, [l, t, r, b]: [f32; 4], c: [u8; 3]) {
        for y in t.round() as i32..b.round() as i32 {
            for x in l.round() as i32..(r.round() as i32).max(l.round() as i32 + 1) {
                self.blend(x, y, c, 1.);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FONT: &[u8] = include_bytes!("../vendor/menu-font.ttf");

    /// The width inside the margins of a 16:9 screen.
    const ROOM: f32 = 1280. - 2. * MARGIN;

    fn run(panel: &mut Panel, start: Instant, frames: u32, interval: Duration, ticks: u32) {
        for i in 0..frames {
            for _ in 0..ticks {
                panel.tick();
            }
            panel.presented(start + interval * i, Some(interval / 2));
        }
    }

    #[test]
    fn full_speed_and_a_slow_game_read_differently() {
        let start = Instant::now();
        let mut panel = Panel::new(FONT, String::new()).unwrap();
        run(&mut panel, start, 60, STEP, 1);
        assert!(
            (panel.reading.fps - 59.83).abs() < 0.1,
            "{:?}",
            panel.reading
        );
        assert!((panel.reading.speed - 1.).abs() < 0.001);
        assert_eq!(panel.reading.work, Some(STEP / 2));

        // Half the frames at full speed is a skipped picture, not a slow game.
        panel.restart();
        run(&mut panel, start, 60, STEP * 2, 2);
        assert!((panel.reading.fps - 29.9).abs() < 0.1);
        assert!((panel.reading.speed - 1.).abs() < 0.001);

        panel.restart();
        run(&mut panel, start, 60, STEP * 2, 1);
        assert!((panel.reading.speed - 0.5).abs() < 0.001);
    }

    #[test]
    fn a_pause_is_not_a_slow_frame() {
        let start = Instant::now();
        let mut panel = Panel::new(FONT, String::new()).unwrap();
        run(&mut panel, start, 60, STEP, 1);
        panel.restart();
        run(&mut panel, start + Duration::from_secs(60), 60, STEP, 1);
        assert!(panel.intervals.iter().all(|i| *i == STEP));
        assert!((panel.reading.speed - 1.).abs() < 0.001);
    }

    #[test]
    fn each_row_adds_a_line_and_draws_on_it() {
        let mut panel = Panel::new(FONT, String::new()).unwrap();
        let (w, h) = panel.size(2., ROOM);
        let row = |value: &str| Row {
            label: "性能",
            value: value.into(),
            detail: String::new(),
        };
        panel.show(vec![row(""), row("显示")]);
        assert_eq!(panel.size(2., ROOM), (w, h + 4 * LINE as u32));
        let img = panel.paint(2., ROOM);
        // The second row's value ends at its column, the first row has none.
        let ink = |line: f32| {
            let (y, x) = ((98. + LINE * line - 5.) * 2., (COLUMN - 26.) * 2.);
            let at = (y as i32 * img.w + x as i32) as usize * 4;
            img.data[at..at + 50 * 4].iter().step_by(4).any(|v| *v > 90)
        };
        assert!(!ink(0.) && ink(1.));
        panel.stale = false;
        panel.show(vec![row(""), row("显示")]);
        assert!(!panel.stale, "nothing new to paint");
        panel.show(Vec::new());
        assert!(panel.stale && panel.size(2., ROOM) == (w, h));
    }

    #[test]
    fn a_long_driver_name_stays_inside_the_panel() {
        // This font has only Japanese and Chinese characters.
        let name = "性能显示".repeat(20);
        let mut panel = Panel::new(FONT, name).unwrap();
        assert!(!panel.legible());
        run(&mut panel, Instant::now(), 200, STEP, 1);
        for k in [0.5, 1., 1.5, 3.] {
            let img = panel.paint(k, ROOM);
            assert_eq!(panel.size(k, ROOM), (img.w as u32, img.h as u32));
            // Nothing but background may reach the right padding.
            for y in 0..img.h {
                let at = (y * img.w + img.w - (PAD * k / 2.) as i32) as usize * 4;
                assert!(img.data[at..at + 3].iter().all(|v| *v <= 22));
            }
            // The name itself is there, below the graph.
            let below = ((56. + GRAPH + 2.) * k) as usize * img.w as usize * 4;
            assert!(img.data[below..].iter().step_by(4).any(|v| *v > 90));
        }
    }

    #[test]
    fn every_reading_can_be_turned_off_in_both_layouts() {
        let row = Row {
            label: "性能",
            value: "显".into(),
            detail: String::new(),
        };
        for horizontal in [false, true] {
            let mut panel = Panel::new(FONT, "显示".into()).unwrap();
            run(&mut panel, Instant::now(), 200, STEP, 1);
            let mut on = Style {
                horizontal,
                ..Style::default()
            };
            panel.show(vec![row.clone()]);
            panel.style(on);
            let area = |panel: &Panel| {
                let (w, h) = panel.size(1., ROOM);
                assert_eq!(panel.paint(1., ROOM).data.len(), (w * h * 4) as usize);
                w * h
            };
            let mut last = area(&panel);
            type Turn = fn(&mut Style);
            let turns: [Turn; 5] = [
                |s| s.driver = false,
                |s| s.graph = false,
                |s| s.frame_time = false,
                |s| s.fps = false,
                |s| s.speed = false,
            ];
            for turn in turns {
                turn(&mut on);
                panel.stale = false;
                panel.style(on);
                assert!(panel.stale && area(&panel) < last, "{on:?}");
                last = area(&panel);
            }
            panel.show(Vec::new());
            assert_eq!(panel.size(1., ROOM), (0, 0));
        }
    }

    #[test]
    fn a_strip_wraps_before_it_leaves_a_narrow_screen() {
        let mut panel = Panel::new(FONT, "显示".repeat(20)).unwrap();
        panel.style(Style {
            horizontal: true,
            ..Style::default()
        });
        panel.show(vec![
            Row {
                label: "性能显示",
                value: "性能".into(),
                detail: "显示".into()
            };
            4
        ]);
        let mut lines = 0;
        for room in [ROOM, 700., 400.] {
            let (w, h) = panel.size(1., room);
            assert!(w as f32 <= room && h > lines, "{room} {w}");
            lines = h;
            panel.paint(1., room);
        }
    }
}
