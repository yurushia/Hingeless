//! The keyboard and the controllers as the console's buttons.

use gilrs::{Axis, Button, EventType, Gilrs};
use winit::keyboard::KeyCode;
use zakuro_core::services::hid::{InputState, PadState};

/// how far a stick has to lean before it counts.
const DEADZONE: f32 = 0.15;

const KEYS: [(KeyCode, PadState); 12] = [
    (KeyCode::KeyX, PadState::A),
    (KeyCode::KeyZ, PadState::B),
    (KeyCode::KeyS, PadState::X),
    (KeyCode::KeyA, PadState::Y),
    (KeyCode::KeyQ, PadState::L),
    (KeyCode::KeyW, PadState::R),
    (KeyCode::Enter, PadState::START),
    (KeyCode::Backspace, PadState::SELECT),
    (KeyCode::ArrowUp, PadState::UP),
    (KeyCode::ArrowDown, PadState::DOWN),
    (KeyCode::ArrowLeft, PadState::LEFT),
    (KeyCode::ArrowRight, PadState::RIGHT),
];

/// the controllers' face buttons go by where they are, as on the console: A is the right one.
const PADS: [(Button, PadState); 12] = [
    (Button::East, PadState::A),
    (Button::South, PadState::B),
    (Button::North, PadState::X),
    (Button::West, PadState::Y),
    (Button::LeftTrigger, PadState::L),
    (Button::RightTrigger, PadState::R),
    (Button::Start, PadState::START),
    (Button::Select, PadState::SELECT),
    (Button::DPadUp, PadState::UP),
    (Button::DPadDown, PadState::DOWN),
    (Button::DPadLeft, PadState::LEFT),
    (Button::DPadRight, PadState::RIGHT),
];

pub struct Input {
    keys: PadState,
    /// none when the system has no way to ask for controllers.
    controllers: Option<Gilrs>,
}

impl Input {
    pub fn new() -> Input {
        let controllers = Gilrs::new().inspect_err(|error| log::warn!("controllers are not available, {error}")).ok();
        Input { keys: PadState::default(), controllers }
    }

    pub fn key(&mut self, key: KeyCode, pressed: bool) {
        if let Some((_, button)) = KEYS.iter().find(|(bound, _)| *bound == key) {
            self.keys.set(*button, pressed);
        }
    }

    /// lets go of the keys, whose releases go to another window.
    pub fn release(&mut self) {
        self.keys = PadState::default();
    }

    /// takes in what the controllers did, and says whether one asked for the bottom screen.
    pub fn poll(&mut self) -> bool {
        let mut asked = false;
        while let Some(event) = self.controllers.as_mut().and_then(Gilrs::next_event) {
            asked |= matches!(event.event, EventType::ButtonPressed(Button::RightThumb | Button::LeftTrigger2, _));
        }
        asked
    }

    pub fn state(&self, touch: Option<(u16, u16)>) -> InputState {
        let mut state = InputState { buttons: self.keys, touch, ..InputState::default() };
        for (_, pad) in self.controllers.iter().flat_map(Gilrs::gamepads) {
            for (bound, button) in PADS {
                if pad.is_pressed(bound) {
                    state.buttons.insert(button);
                }
            }
            let stick = |x, y| Some((pad.value(x), pad.value(y))).filter(|(x, y): &(f32, f32)| x.hypot(*y) > DEADZONE);
            if let Some((x, y)) = stick(Axis::LeftStickX, Axis::LeftStickY) {
                (state.circle_x, state.circle_y) = (x, y);
            }
            if let Some((x, y)) = stick(Axis::RightStickX, Axis::RightStickY) {
                (state.c_stick_x, state.c_stick_y) = (x, y);
            }
        }
        state
    }
}
