//! turns the camera in the field of Atlus' Shin Megami Tensei IV games all the way around, and tilts it, with the
//! right stick. a kit says where in the game's code and memory to find it.
//!
//! adapted from Masakado (MIT, see NOTICES.txt), whose free camera devberry-m made and the Android port
//! widened. the game orbits the player at a yaw angle, tests that position against the walls and eases the view
//! towards it. L and R add three degrees to the yaw for each logic step. this adds an analogue rate at the same
//! point, and a pitch through the height the game already adds on sloping ground. orbit, collision, easing and the
//! direction of walking stay the game's own.

use std::sync::{Mutex, MutexGuard, PoisonError};

use zakuro_aot::runtime::{mem_read32, mem_read8, mem_write32, mem_write8};
use zakuro_aot::{AotExecContext, OverrideFn};

use crate::services::hid::{InputState, PadState};

type Cpu = recomp_abi::Context;

/// where one build of a game has its camera.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Camera {
    /// "rev0" for a cartridge as it came, or "update 1" for that update, as patches have it.
    pub build: String,
    pub at: Rig,
}

/// the addresses. the first three are functions, the others data.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rig {
    /// controls in most of the field.
    pub control: u32,
    /// those of the smaller character controller, in dungeons.
    pub walk: u32,
    /// the placing of the camera that follows either.
    pub place: u32,
    /// the pointer to that character.
    pub walker: u32,
    pub follow: u32,
    pub scene: u32,
    pub lock: u32,
    pub options: u32,
    /// the chosen distance, in the options.
    pub zoom: u32,
    /// how much further on the camera's fields after the yaw are.
    #[serde(default)]
    pub extension: u32,
}

impl Rig {
    pub(crate) fn hooks(&self) -> [(u32, OverrideFn); 3] {
        [(self.control, control), (self.walk, walk), (self.place, place)]
    }
}

macro_rules! hook {
    ($name:ident, $step:ident, $at:ident) => {
        #[cfg(target_arch = "x86_64")]
        unsafe extern "sysv64" fn $name(ec: *mut AotExecContext, body: *const u8) {
            let rig = shared().rig;
            unsafe { rig.$step(ec, body, rig.$at) }
        }
        #[cfg(not(target_arch = "x86_64"))]
        unsafe extern "C" fn $name(ec: *mut AotExecContext, body: *const u8) {
            let rig = shared().rig;
            unsafe { rig.$step(ec, body, rig.$at) }
        }
    };
}
hook!(control, control_step, control);
hook!(walk, walk_step, walk);
hook!(place, place_step, place);

const YAW: u32 = 0x18;
const EYE: u32 = 0x4c;
const TARGET: u32 = 0x58;
const CENTERING: u32 = 0xb0;
const PRESET: u32 = 0xc4;
const TARGET_HEIGHT: u32 = 0xc8;
const EYE_HEIGHT: u32 = 0x108;
const DISTANCE: u32 = 0x188;
const SPECIAL: u32 = 0x208;
const L_R_SPEED: u32 = 0x20c;
const RAISE: u32 = 0x214;

/// Degrees a second at full deflection.
const TURN: f32 = 165.;
const TILT: f32 = 85.;
/// Vertical blanks the camera keeps its direction after the stick returns.
const REST: u32 = 120;
const DEAD: f32 = 0.18;
/// How far below and above the player the camera may go, in degrees.
const LOWEST: f32 = -45.;
const HIGHEST: f32 = 65.;

#[derive(Clone, Copy, Default)]
struct Request {
    active: bool,
    /// Degrees to turn and to look up that no logic step has used yet.
    turn: f32,
    tilt: f32,
    /// The player directs the camera, so the game must not.
    held: bool,
    pitch: f32,
    level: bool,
    /// Applied in this step, for the eased view.
    turned: f32,
}
impl Request {
    /// Without a request the hooks must not write guest memory, so that
    /// recordings and the shoulder mode play exactly as before.
    fn idle(&self) -> bool {
        !self.held && self.turn == 0. && self.tilt == 0. && self.pitch == 0.
    }
    fn settle(&mut self) {
        if self.level {
            self.pitch *= 0.75;
            if self.pitch.abs() < 0.05 {
                self.pitch = 0.;
            }
        }
    }
}

/// A distance in the game's camera that was shortened for a steep view.
#[derive(Clone, Copy)]
struct Closer {
    at: u32,
    usual: f32,
    written: f32,
}

/// what the hooks, which get nothing but the game's registers, share with the camera. one game runs at a time.
struct Shared {
    rig: Rig,
    request: Request,
    closer: Option<Closer>,
}

static SHARED: Mutex<Shared> = Mutex::new(Shared {
    rig: Rig { control: 0, walk: 0, place: 0, walker: 0, follow: 0, scene: 0, lock: 0, options: 0, zoom: 0, extension: 0 },
    request: Request { active: false, turn: 0., tilt: 0., held: false, pitch: 0., level: false, turned: 0. },
    closer: None,
});

fn shared() -> MutexGuard<'static, Shared> {
    SHARED.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
pub struct Orbit {
    turn: f32,
    tilt: f32,
    rest: u32,
    back_down: bool,
}
impl Orbit {
    /// the hooks keep their request for the whole process. a restarted game must not begin with the pitch of the
    /// one before.
    pub fn new(rig: Rig) -> Self {
        *shared() = Shared { rig, request: Request::default(), closer: None };
        Self::default()
    }

    /// looks straight ahead again, in a state of the game that was loaded.
    pub fn start_over(&mut self) {
        let mut shared = shared();
        (shared.request, shared.closer) = (Request::default(), None);
        *self = Self::default();
    }
    /// Once for each vertical blank, whether or not the game runs a step.
    pub fn update(&mut self, field: bool, input: &InputState) {
        let mut request = shared().request;
        request.active = field;
        // IV can finish centring within a single step when yaw is already
        // aligned. Catch the field press itself, excluding Back held across
        // a menu exit. Discard stick inertia so it cannot cancel levelling.
        let back = input.buttons.contains(PadState::B);
        request.level |= field && back && !self.back_down;
        if !field || back {
            request.turned = 0.;
            *self = Self {
                back_down: back,
                ..Self::default()
            };
            (request.turn, request.tilt, request.held) = (0., 0., false);
            shared().request = request;
            return;
        }
        self.back_down = false;
        let (x, y) = (input.c_stick_x, input.c_stick_y);
        let len = x.hypot(y);
        let gain = if len.is_finite() && len > DEAD {
            (len.min(1.) - DEAD) / (1. - DEAD) / len
        } else {
            0.
        };
        let (x, y) = if gain > 0. {
            (x * gain, y * gain)
        } else {
            (0., 0.)
        };
        // A short ramp takes the edge off a flick and off the release.
        self.turn = ease(self.turn, curve(x) * TURN);
        self.tilt = ease(self.tilt, curve(y) * TILT);
        let busy = self.turn != 0. || self.tilt != 0.;
        self.rest = if busy {
            REST
        } else {
            self.rest.saturating_sub(1)
        };
        // Four blanks without a step mean the field is not under control.
        let limit = |v: f32, rate: f32| v.clamp(-rate / 15., rate / 15.);
        request.turn = limit(request.turn + self.turn / 60., TURN);
        request.tilt = limit(request.tilt + self.tilt / 60., TILT);
        request.held = self.rest > 0;
        shared().request = request;
    }
}
/// Fine control near the centre, full speed at the rim.
fn curve(v: f32) -> f32 {
    let v = v.clamp(-1., 1.);
    v * (0.35 + 0.65 * v.abs())
}
fn ease(now: f32, goal: f32) -> f32 {
    let next = now + (goal - now) * 0.3;
    if (goal - next).abs() < 0.5 {
        goal
    } else {
        next
    }
}
fn wrap(degrees: f32) -> f32 {
    degrees.rem_euclid(360.)
}

unsafe fn float(cpu: &mut Cpu, at: u32) -> f32 {
    f32::from_bits(mem_read32(cpu, at))
}
unsafe fn store(cpu: &mut Cpu, at: u32, value: f32) {
    if value.is_finite() {
        mem_write32(cpu, at, value.to_bits());
    }
}
fn guest(pointer: u32) -> Option<u32> {
    (pointer & 3 == 0 && (0x100000..0x40000000).contains(&pointer)).then_some(pointer)
}
/// The game's own body of the hooked function. False if it unwound. A body
/// that only ran out of budget goes on later. Skipping the turn for it would
/// make the view stutter.
unsafe fn original(ec: *mut AotExecContext, body: *const u8, pc: u32) -> bool {
    let cpu = &mut (*ec).ctx;
    cpu.r[15] = pc;
    cpu.thumb = 0;
    if cpu.depth >= 2048 {
        cpu.exit = recomp_abi::EXIT_UNWIND;
        return false;
    }
    let enter: OverrideFn = std::mem::transmute((*ec).aot_enter_ptr);
    cpu.depth += 1;
    enter(ec, body);
    (*ec).ctx.depth -= 1;
    (*ec).ctx.exit != recomp_abi::EXIT_UNWIND
}

/// The height and distance that give the wanted pitch, and the pitch after the
/// limits. The game keeps the camera between two heights. A steeper view moves
/// it closer to the player at that height.
fn raise(pitch: f32, distance: f32, target: f32, eye: f32, slope: f32) -> (f32, f32, f32) {
    let level = eye + slope - target;
    let rest = level.atan2(distance).to_degrees();
    let angle = (rest + pitch).clamp(LOWEST.min(rest), HIGHEST.max(rest));
    let slant = angle.to_radians().tan();
    let wanted = distance * slant;
    let height = wanted.clamp((10. - target).min(level), (345. - target).max(level));
    let near = if height == wanted {
        distance
    } else {
        (height / slant).clamp(1., distance)
    };
    (height - (eye - target), near, angle - rest)
}
/// Give the game back the distance it had, unless it has set another.
unsafe fn step_back(cpu: &mut Cpu) {
    let closer = shared().closer.take();
    if let Some(c) = closer {
        if float(cpu, c.at) == c.written {
            store(cpu, c.at, c.usual);
        }
    }
}

impl Rig {
    unsafe fn control_step(&self, ec: *mut AotExecContext, body: *const u8, pc: u32) {
        let cpu = &mut (*ec).ctx;
        let camera = guest(mem_read32(cpu, self.follow + 4));
        let before = camera.map(|c| float(cpu, c + YAW));
        if !original(ec, body, pc) {
            return;
        }
        let cpu = &mut (*ec).ctx;
        let (Some(camera), Some(before)) = (camera, before) else {
            return;
        };
        let mut request = shared().request;
        if request.idle() {
            return;
        }
        let (turn, tilt) = (request.turn, request.tilt);
        (request.turn, request.tilt, request.turned) = (0., 0., 0.);
        let centering = mem_read8(cpu, camera + self.extension + CENTERING) != 0;
        // Centring brings the view back level too.
        request.level = (request.level || centering) && tilt == 0.;
        request.settle();
        // The states in which the game reads L and R itself.
        let free = mem_read8(cpu, self.lock) == 0
            && mem_read8(cpu, self.scene + 0x18) == 0
            && mem_read32(cpu, self.scene + 0x1c) == 0;
        if request.active && free && !centering {
            let mut yaw = float(cpu, camera + YAW);
            if request.held && float(cpu, camera + self.extension + L_R_SPEED) == 0. {
                // Drop the turn towards the way the player is walking.
                yaw = before;
                mem_write8(cpu, self.follow, 0);
                mem_write32(cpu, self.follow + 8, 0);
            }
            request.turned = -turn;
            request.pitch = (request.pitch - tilt).clamp(-90., 90.);
            store(cpu, camera + YAW, wrap(yaw - turn));
        }
        shared().request = request;
    }

    unsafe fn walk_step(&self, ec: *mut AotExecContext, body: *const u8, pc: u32) {
        if !original(ec, body, pc) {
            return;
        }
        let cpu = &mut (*ec).ctx;
        let (Some(camera), Some(walker)) = (
            guest(mem_read32(cpu, self.follow + 4)),
            guest(mem_read32(cpu, self.walker)),
        ) else {
            return;
        };
        let mut request = shared().request;
        if request.idle() {
            return;
        }
        let (turn, tilt) = (request.turn, request.tilt);
        (request.turn, request.tilt, request.turned) = (0., 0., 0.);
        request.level &= tilt == 0.;
        request.settle();
        let free =
            mem_read8(cpu, self.scene + 0x18) == 0 && mem_read32(cpu, self.scene + 0x1c) == 0;
        if request.active && free && mem_read8(cpu, camera + self.extension + CENTERING) == 0 {
            let yaw = wrap(float(cpu, camera + YAW) - turn);
            request.turned = -turn;
            request.pitch = (request.pitch - tilt).clamp(-90., 90.);
            store(cpu, camera + YAW, yaw);
            store(cpu, walker + 0x50, yaw);
        }
        shared().request = request;
    }

    unsafe fn place_step(&self, ec: *mut AotExecContext, body: *const u8, pc: u32) {
        let cpu = &mut (*ec).ctx;
        step_back(cpu);
        let mut request = shared().request;
        if !request.active || (request.pitch == 0. && request.turned == 0.) {
            original(ec, body, pc);
            return;
        }
        if let Some(camera) = guest(mem_read32(cpu, self.follow + 4)) {
            let fields = camera + self.extension;
            let ordinary = mem_read32(cpu, camera) == 0
                && mem_read32(cpu, fields + SPECIAL) == u32::MAX
                && mem_read32(cpu, fields + 0xac) == 0;
            if ordinary && request.pitch != 0. {
                // One of three distances, as chosen with the directional buttons.
                let zoom = guest(mem_read32(cpu, self.options + 4))
                    .map_or(0, |base| u32::from(mem_read8(cpu, base + self.zoom)));
                let index = mem_read32(cpu, fields + PRESET)
                    .saturating_add(zoom)
                    .min(10);
                let at = fields + index * 4;
                let (target, eye, distance) = (
                    float(cpu, at + TARGET_HEIGHT),
                    float(cpu, at + EYE_HEIGHT),
                    float(cpu, at + DISTANCE),
                );
                if distance > 1. {
                    let slope = float(cpu, fields + RAISE);
                    let (height, near, pitch) = raise(request.pitch, distance, target, eye, slope);
                    request.pitch = pitch;
                    store(cpu, fields + RAISE, height);
                    if near < distance {
                        store(cpu, at + DISTANCE, near);
                        shared().closer = Some(Closer { at: at + DISTANCE, usual: distance, written: near });
                    }
                }
            }
            if ordinary && request.turned != 0. {
                // Carry the eased view round at once: easing is for the walls
                // and the player's steps, and would make the stick feel late.
                let (x, z) = (
                    float(cpu, fields + EYE) - float(cpu, fields + TARGET),
                    float(cpu, fields + EYE + 8) - float(cpu, fields + TARGET + 8),
                );
                let (sin, cos) = request.turned.to_radians().sin_cos();
                let (cx, cz) = (float(cpu, fields + TARGET), float(cpu, fields + TARGET + 8));
                // The eye lies at -(sin yaw, cos yaw) from the player.
                store(cpu, fields + EYE, cx + x * cos + z * sin);
                store(cpu, fields + EYE + 8, cz + z * cos - x * sin);
            }
        }
        request.turned = 0.;
        shared().request = request;
        original(ec, body, pc);
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    /// the tests share the request, and would get into each other's way.
    fn alone() -> MutexGuard<'static, ()> {
        static ALONE: Mutex<()> = Mutex::new(());
        ALONE.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn axes(x: f32, y: f32) -> InputState {
        InputState {
            c_stick_x: x,
            c_stick_y: y,
            ..Default::default()
        }
    }

    fn turned(x: f32, y: f32) -> (f32, f32) {
        shared().request = Request::default();
        let mut stick = Orbit::default();
        let mut sum = (0., 0.);
        for _ in 0..90 {
            // One logic step for two blanks.
            for _ in 0..2 {
                stick.update(true, &axes(x, y));
            }
            let mut request = shared().request;
            sum = (sum.0 + request.turn, sum.1 + request.tilt);
            (request.turn, request.tilt) = (0., 0.);
            shared().request = request;
        }
        sum
    }
    #[test]
    fn speed_follows_the_stick() {
        let _alone = alone();
        let full = (turned(1., 0.).0, turned(0., 1.).1);
        assert!((full.0 / 3. - TURN).abs() < 5. && (full.1 / 3. - TILT).abs() < 5.);
        let half = turned(0.5, 0.);
        assert!(half.0 > 0.1 * full.0 && half.0 < 0.5 * full.0 && half.1 == 0.);
        assert_eq!(turned(0.1, -0.1), (0., 0.));
        assert!(shared().request.idle());
    }
    #[test]
    fn the_player_keeps_the_view_for_a_while() {
        let _alone = alone();
        shared().request = Request::default();
        let mut stick = Orbit::default();
        for _ in 0..30 {
            stick.update(true, &axes(1., 0.));
        }
        let mut blanks = 0;
        loop {
            stick.update(true, &axes(0., 0.));
            if !shared().request.held {
                break;
            }
            blanks += 1;
        }
        assert!((REST..REST + 40).contains(&blanks));
        // Nothing piles up while the game takes no step.
        assert!(shared().request.turn <= TURN / 15.);
    }
    #[test]
    fn a_new_session_starts_level() {
        let _alone = alone();
        shared().request = Request { pitch: 30., held: true, ..Default::default() };
        Orbit::new(Rig::default());
        assert!(shared().request.idle());
    }
    #[test]
    fn field_press_levels_pitch_without_a_yaw_step_or_stick_tail() {
        let _alone = alone();
        let mut stick = Orbit::new(Rig::default());
        for pitch in [-28., 30.] {
            shared().request = Request {
                pitch,
                ..Default::default()
            };
            stick.update(true, &axes(0., 1.));
            let press = InputState {
                buttons: PadState::B,
                ..Default::default()
            };
            stick.update(true, &press);
            stick.update(true, &InputState::default());
            let mut r = shared().request;
            assert!(r.level && !r.held && r.tilt == 0.);
            r.settle();
            assert!(r.pitch.abs() < pitch.abs() && r.pitch != 0.);
            for _ in 0..30 {
                r.settle();
            }
            assert!(r.idle());
        }
    }

    #[test]
    fn holding_back_from_a_menu_does_not_level_the_field() {
        let _alone = alone();
        let mut stick = Orbit::new(Rig::default());
        shared().request = Request {
            pitch: 24.,
            ..Default::default()
        };
        let press = InputState {
            buttons: PadState::B,
            ..Default::default()
        };
        stick.update(false, &press);
        stick.update(true, &press);
        assert!(!shared().request.level);
        stick.update(true, &InputState::default());
        stick.update(true, &press);
        assert!(shared().request.level);
    }

    #[test]
    fn a_steep_view_moves_closer_within_the_heights_of_the_game() {
        for distance in [420., 380., 150.] {
            let (height, near, _) = raise(0., distance, 150., 170., 0.);
            assert!(height.abs() < 0.01 && near == distance);
            let mut last = f32::MAX;
            for step in -90..=90 {
                let (height, near, pitch) = raise(step as f32, distance, 150., 170., 0.);
                let eye = 170. + height;
                assert!((9.9..=345.1).contains(&eye) && (1. ..=distance).contains(&near));
                // The view keeps the pitch that was asked for.
                let angle = (eye - 150.).atan2(near).to_degrees();
                assert!((LOWEST - 0.1..=HIGHEST + 0.1).contains(&angle));
                let rest = 20f32.atan2(distance).to_degrees();
                assert!((angle - rest - pitch).abs() < 0.1);
                // No jump where the height reaches its limit.
                assert!(last == f32::MAX || (near - last).abs() < 25.);
                last = near;
                // A stored pitch gives itself back.
                assert!((raise(pitch, distance, 150., 170., 0.).2 - pitch).abs() < 0.01);
            }
        }
    }
}
