//! Follows what the game is showing, frame by frame, from the draws it makes.

use std::collections::{BTreeMap, BTreeSet};

use zakuro_core::services::hid::PadState;
use zakuro_gpu::Sprite;

use crate::kit::{Button, Moment, Kit};

/// frames a marker counts as there after the last picture with it, as the two screens change by turns.
const LINGER: u64 = 3;
/// frames after its button in which a latch's marker has to go away.
const LATCH_WITHIN: u64 = 24;
/// how long a tap on a tab lasts, and the least time from one to the next.
const TAP: u64 = 6;
/// frames from a tap in which its sounds start.
const TAP_HEARD: u64 = 24;
const TAP_AGAIN: u64 = 40;
/// frames a page has to have been up before its panels show, so its opening animation does not.
const PAGE_SETTLES: u64 = 4;

#[derive(Default)]
struct Seen {
    first: u64,
    last: u64,
    /// where it was in the last picture with it, more than once maybe.
    spans: Vec<[f32; 4]>,
}

#[derive(Default)]
pub struct Scene {
    frame: u64,
    seen: BTreeMap<String, Seen>,
    /// when a latch's button was last pressed with its marker there.
    armed: BTreeMap<String, u64>,
    latched: BTreeSet<String>,
    held: PadState,
    /// the moment that looks to be on, since when, and the one that counts.
    candidate: (Option<usize>, u64),
    moment: Option<usize>,
    tap: Option<((u16, u16), u64)>,
}

impl Scene {
    /// takes in a frame the game ran: what the pictures on its screens are made of, and the buttons held.
    pub fn frame(&mut self, kit: &Kit, sprites: &[&Sprite], buttons: PadState) {
        self.frame += 1;
        let now = self.frame;
        for (name, marker) in &kit.markers {
            let spans: Vec<_> = sprites.iter().filter(|sprite| marker.matches(sprite)).map(|sprite| sprite.span).collect();
            if spans.is_empty() {
                continue;
            }
            let there = self.there(name);
            let seen = self.seen.entry(name.clone()).or_default();
            if !there {
                seen.first = now;
            }
            seen.last = now;
            seen.spans = spans;
        }
        let pressed = buttons & !self.held;
        self.held = buttons;
        for (name, latch) in &kit.latches {
            let set = match latch.button {
                None => self.there(&latch.on),
                Some(button) => {
                    if self.there(&latch.on) && pressed.contains(pad(button)) {
                        self.armed.insert(name.clone(), now);
                    }
                    !self.there(&latch.on) && self.armed.get(name).is_some_and(|&at| now - at <= LATCH_WITHIN)
                }
            };
            let over = latch.until.as_ref().map_or(!self.there(&latch.during), |until| self.there(until));
            if over {
                self.latched.remove(name);
            } else if set && self.there(&latch.during) {
                self.latched.insert(name.clone());
            }
        }

        let found = kit.moments.iter().position(|moment| self.holds(moment));
        if self.candidate.0 != found {
            self.candidate = (found, now);
        }
        let after = found.map_or(0, |index| kit.moments[index].after as u64);
        if now - self.candidate.1 >= after {
            self.moment = found;
        } else if self.moment != found {
            // on its way to the next one, the last one's panels are out of date
            self.moment = None;
        }
        self.turn_page(kit);
    }

    fn holds(&self, moment: &Moment) -> bool {
        let is = |name: &String| self.latched.contains(name) || self.there(name);
        moment.when.iter().all(is) && (moment.any.is_empty() || moment.any.iter().any(is)) && !moment.unless.iter().any(is)
    }

    /// taps the tab of the page the moment wants, when another of the pages is up.
    fn turn_page(&mut self, kit: &Kit) {
        if self.tap.is_some_and(|(_, at)| self.frame - at < TAP_AGAIN) {
            return;
        }
        let Some(wanted) = self.moment.and_then(|index| kit.moments[index].page.as_ref()) else { return };
        let page = &kit.pages[wanted];
        let another = kit.pages.iter().any(|(name, page)| name != wanted && self.there(&page.marker));
        if another && !self.there(&page.marker) {
            self.tap = Some((page.tap, self.frame));
        }
    }

    pub fn there(&self, marker: &str) -> bool {
        self.seen.get(marker).is_some_and(|seen| seen.last + LINGER > self.frame)
    }

    /// where a marker is on its screen, everywhere it is.
    pub fn spans(&self, marker: &str) -> &[[f32; 4]] {
        self.seen.get(marker).filter(|_| self.there(marker)).map_or(&[], |seen| &seen.spans)
    }

    /// the moment on now, and none while its page is still on its way.
    pub fn moment<'a>(&self, kit: &'a Kit) -> Option<&'a Moment> {
        let moment = kit.moments.get(self.moment?)?;
        let ready = moment.page.as_ref().is_none_or(|page| {
            let marker = &kit.pages[page].marker;
            self.there(marker) && self.seen[marker].first + PAGE_SETTLES <= self.frame
        });
        ready.then_some(moment)
    }

    /// the sounds of a tap the player did not make.
    pub fn hushed<'a>(&self, kit: &'a Kit) -> &'a [u32] {
        let Some((spot, _)) = self.tap.filter(|(_, at)| self.frame - at < TAP_HEARD) else { return &[] };
        kit.pages.values().find(|page| page.tap == spot).map_or(&[], |page| &page.sounds)
    }

    /// the spot of the bottom screen being tapped for the player, to turn its page.
    pub fn tapping(&self) -> Option<(u16, u16)> {
        self.tap.filter(|(_, at)| self.frame - at < TAP).map(|(spot, _)| spot)
    }
}

fn pad(button: Button) -> PadState {
    match button {
        Button::A => PadState::A,
        Button::B => PadState::B,
        Button::X => PadState::X,
        Button::Y => PadState::Y,
    }
}
