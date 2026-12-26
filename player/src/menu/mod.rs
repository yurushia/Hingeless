//! Menus that Hingeless draws itself, from what the game has in its memory, in place of pieces of the bottom screen.
//! Each game needs a reader of its own (smt4). What it reads is a Menu, and sheet draws that for any game.

mod sheet;
mod smt4;

use std::sync::Arc;

use image::RgbaImage;
use zakuro_core::memory::Memory;
use zakuro_core::services::hid::{InputState, PadState};
use zakuro_fs::Title;
use zakuro_gpu::{Hidden, Overlay, Viewport};

use sheet::Sheet;

/// what a menu lies over.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Over {
    /// a page of its own.
    #[default]
    Page,
    /// a fight, which has to stay in sight.
    Fight,
    /// a scene or a talk, with nothing but something to choose from.
    Scene,
}

/// what a menu shows, whichever game it is from.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Menu {
    pub over: Over,
    /// what the game itself writes on the top screen is left out, as all of it is here.
    pub whole: bool,
    /// the game has a line of news along the foot of the top screen, which stays free.
    pub raised: bool,
    /// at the right, without the party, as something is told at the left.
    pub aside: bool,
    /// the numbers of whom the page is about, at the left.
    pub about: Option<About>,
    pub grid: Option<Grid>,
    pub map: Option<Map>,
    pub saves: Vec<Save>,
    /// in place of the party: parts of lines, and whether the game marks them.
    pub text: Vec<Vec<(String, bool)>>,
    /// a second list beside the first one.
    pub beside: Option<List>,
    /// over all else, a question or an order to sort by. it has the cursor.
    pub popup: Option<List>,
    /// what there is to spend, and its name.
    pub money: Option<(u32, &'static str)>,
    pub title: String,
    pub rows: Vec<Row>,
    /// the row under the cursor, of those here.
    pub row: usize,
    /// how many come before the first one here, and how many there are at all.
    pub first: usize,
    pub total: usize,
    pub help: String,
    pub party: Vec<Member>,
    /// the enemies to choose from: whose face each has, none where one fell, and whether it is chosen.
    pub targets: Vec<(Option<u16>, bool)>,
    /// the buttons that do something, and what.
    pub keys: Vec<(char, &'static str)>,
    /// the game has its rows side by side, so that left and right move between them.
    pub sideways: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct List {
    pub title: String,
    pub rows: Vec<Row>,
    pub row: usize,
}

impl List {
    pub fn of<T: Into<String>>(title: &str, rows: impl IntoIterator<Item = T>, row: usize) -> List {
        List { title: title.into(), rows: rows.into_iter().map(Row::named).collect(), row }
    }
}

/// somebody's sheet.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct About {
    pub member: Member,
    /// a demon's race.
    pub kind: String,
    /// experience to the next level.
    pub next: Option<u32>,
    /// against each element, empty where there is nothing to say.
    pub resists: Vec<(&'static str, &'static str)>,
    /// each with what it would be with the thing under the cursor.
    pub stats: Vec<(&'static str, u32, u32)>,
    /// the one under the cursor.
    pub stat: Option<usize>,
}

/// the floor around the player, over the scene.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Map {
    /// which of the game's pictures its pieces are from.
    sheet: u32,
    pieces: Vec<smt4::Piece>,
    seen: smt4::Seen,
    /// half as large.
    small: bool,
    /// on the bottom screen. none while another floor is shown.
    player: Option<[i32; 2]>,
    /// where the player looks, in degrees.
    heading: u16,
}

/// people as cards, four in a row.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Grid {
    pub cells: Vec<Option<Cell>>,
    /// the first row is the party, and those below it are the ones in stock.
    pub party: bool,
    pub chosen: Option<usize>,
    /// one picked before, whose new place is chosen now.
    pub source: Option<usize>,
    /// how many rows come before the first one here.
    pub first: usize,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cell {
    pub member: Member,
    /// in place of the level.
    pub note: String,
    pub dim: bool,
}

/// a saved game, none of it where nothing is saved.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Save {
    pub name: String,
    pub level: u16,
    pub place: String,
    pub time: String,
    pub faces: Vec<u16>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    pub text: String,
    /// at the right, a price or a number.
    pub detail: String,
    /// before that, whose it is.
    pub owner: String,
    pub dim: bool,
}

impl Row {
    pub fn named(text: impl Into<String>) -> Row {
        Row { text: text.into(), ..Row::default() }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Member {
    pub face: u16,
    pub name: String,
    pub level: u16,
    pub hp: [u16; 2],
    pub mp: [u16; 2],
    /// shown in place of the level, and whether it is a good thing.
    pub condition: Option<(&'static str, bool)>,
    /// whose turn it is, or on whom the thing goes that is being chosen.
    pub lit: bool,
    pub hits: Vec<Hit>,
}

/// a number or a word that says how somebody was just hit or healed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hit {
    pub text: String,
    pub good: bool,
    /// 1 at first, and 0 once it is gone.
    pub fade: f32,
}

/// what a reader found.
#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    Menu(Menu),
    /// the game is on its way from one page to the next. the last one stays up.
    Between,
    /// a page there is no reader for yet.
    Unread,
    Nothing,
}

/// how long a page stays up while the game is between two of them. some take 40 frames.
const BETWEEN: u32 = 60;

/// how long nothing has to be found on what the kit has pieces for, until it may show them. on the way from one page to
/// another nothing is found for a moment too, and they would flash up.
const LOST: u32 = 90;

type Read = fn(&Memory, Option<&str>) -> Found;

pub struct Menus {
    read: Read,
    now: Option<Menu>,
    between: u32,
    /// for how long nothing was found on what the kit has pieces for.
    lost: u32,
    sheet: Sheet,
}

impl Menus {
    /// for a game there is a reader for.
    pub fn new(program_id: u64, title: Arc<Title>) -> Option<Menus> {
        let read: Read = match program_id {
            smt4::USA => smt4::read,
            _ => return None,
        };
        Some(Menus { read, now: None, between: 0, lost: 0, sheet: Sheet::new(smt4::Art::new(title)) })
    }

    /// reads what the game shows after a frame. moment is what the kit takes it for.
    pub fn frame(&mut self, memory: &Memory, moment: Option<&str>) {
        let found = (self.read)(memory, moment);
        self.lost = match found {
            Found::Unread => LOST,
            Found::Nothing if moment.is_some() => self.lost + 1,
            Found::Between if self.between >= BETWEEN => self.lost + 1,
            _ => 0,
        };
        let next = match found {
            Found::Menu(mut menu) => {
                // the game forgets whom a page is about while it asks something over it
                if let Some(old) = self.now.as_mut().filter(|_| menu.popup.is_some() && menu.about.is_none() && menu.aside) {
                    menu.about = old.about.take();
                }
                Some(menu)
            }
            Found::Between if self.between < BETWEEN => {
                self.between += 1;
                // a page on its way in has the game's own boxes left out already
                self.now.get_or_insert_with(|| Menu { over: Over::Scene, whole: true, ..Menu::default() });
                return self.sheet.tick(self.now.as_ref());
            }
            _ => None,
        };
        self.between = 0;
        self.now = next;
        self.sheet.tick(self.now.as_ref());
    }

    pub fn start_over(&mut self) {
        self.now = None;
    }

    /// the kit's pieces of the bottom screen are for what there is no reader for.
    pub fn needs_pieces(&self) -> bool {
        self.now.is_none() && self.lost >= LOST
    }

    /// the menu has all that the game writes on the top screen, which can be left out.
    pub fn whole(&self) -> bool {
        self.now.as_ref().is_some_and(|menu| menu.whole)
    }

    /// what is left out then.
    pub fn boxes(&self) -> Vec<Hidden> {
        smt4::boxes()
    }

    /// up and down go along rows that the game itself has side by side.
    pub fn steer(&self, input: &mut InputState) {
        if !self.now.as_ref().is_some_and(|menu| menu.sideways) {
            return;
        }
        for (from, to) in [(PadState::UP, PadState::LEFT), (PadState::DOWN, PadState::RIGHT)] {
            if input.buttons.contains(from) {
                input.buttons.remove(from);
                input.buttons.insert(to);
            }
        }
        if input.circle_y.abs() > input.circle_x.abs() {
            (input.circle_x, input.circle_y) = (-input.circle_y, 0.0);
        }
    }

    /// for a presenter to draw over the top screen, which is at place in the window.
    pub fn overlay(&mut self, place: Viewport) -> Overlay {
        match &self.now {
            Some(menu) => self.sheet.overlay(menu, place),
            None => Overlay::default(),
        }
    }

    /// draws them onto a picture of the top screen, as the window shows them.
    pub fn onto(&mut self, picture: &mut RgbaImage) {
        if let Some(menu) = &self.now {
            self.sheet.onto(menu, picture);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_do_not_flash_up_on_the_way_between_pages() {
        let mut menus = Menus { read: |_, moment| if moment == Some("fusion") { Found::Unread } else { Found::Nothing }, now: None, between: 0, lost: 0, sheet: Sheet::new(smt4::Art::default()) };
        let memory = Memory::new(false, 0x8000);
        let mut after = |moment, frames| {
            (0..frames).for_each(|_| menus.frame(&memory, moment));
            menus.needs_pieces()
        };
        assert!(!after(Some("menu"), LOST - 1));
        assert!(!after(None, 1) && !after(Some("menu"), LOST - 1));
        assert!(after(Some("menu"), 1));
        assert!(!after(None, 1) && after(Some("fusion"), 1));
    }

    #[test]
    fn up_and_down_go_sideways_only_where_the_game_does() {
        let pressed = |sideways| {
            let art = smt4::Art::default();
            let menus = Menus { read: |_, _| Found::Nothing, now: Some(Menu { sideways, ..Menu::default() }), between: 0, lost: 0, sheet: Sheet::new(art) };
            let mut input = InputState { buttons: PadState::DOWN | PadState::A, circle_y: 0.9, circle_x: 0.1, ..InputState::default() };
            menus.steer(&mut input);
            (input.buttons, input.circle_x, input.circle_y)
        };
        assert_eq!(pressed(true), (PadState::RIGHT | PadState::A, -0.9, 0.0));
        assert_eq!(pressed(false), (PadState::DOWN | PadState::A, 0.1, 0.9));
    }
}
