//! Relative motion belongs to the field only. Never interpret an absolute
//! cursor position (including the warp on release) as a camera delta.
use sdl3::{
    event::{Event, WindowEvent},
    keyboard::Scancode as Key,
    mouse::{MouseButton, MouseUtil},
    video::Window,
};
use zakuro_core::services::hid::PadState as Pad;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    pub free_camera: bool,
    pub mouse_sensitivity: u16,
    pub invert_mouse_y: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            free_camera: true,
            mouse_sensitivity: 100,
            invert_mouse_y: false,
        }
    }
}
impl Settings {
    pub fn adjust(&mut self, direction: i32) {
        self.mouse_sensitivity =
            (self.mouse_sensitivity as i32 + 10 * direction).clamp(10, 300) as u16;
    }
    pub fn mode(self) -> &'static str {
        if self.free_camera {
            crate::i18n::CAMERA_FREE
        } else {
            crate::i18n::CAMERA_CLASSIC
        }
    }
    fn motion(self, (x, y): (f32, f32)) -> Motion {
        // 3000 relative counts per revolution at 100%. No viewport scaling.
        let gain = 0.0012 * self.mouse_sensitivity.clamp(10, 300) as f32;
        Motion {
            captured: true,
            yaw: x * gain,
            tilt: y * if self.invert_mouse_y { gain } else { -gain },
        }
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub captured: bool,
    pub yaw: f32,
    pub tilt: f32,
}

/// One per SDL window. Buttons are edge-triggered and span both possible
/// guest polling phases. Never carry a pulse into the next UI.
#[derive(Default)]
pub struct Capture {
    captured: bool,
    delta: (f32, f32),
    pressed: Pad,
    tail: Pad,
    blocked: bool,
    interact: bool,
    touch: bool,
}
impl Capture {
    /// Use E as an additional field action only on the original bindings.
    pub fn default_interact(confirm: Key, shoulder: Key) -> bool {
        confirm == Key::Return && shoulder == Key::E
    }
    pub fn owns_e(&self) -> bool {
        self.interact
    }

    pub fn release(&mut self, window: &Window, mouse: &MouseUtil) {
        if self.captured {
            mouse.set_relative_mouse_mode(window, false);
        }
        self.captured = false;
        self.clear();
    }
    fn clear(&mut self) {
        self.delta = (0., 0.);
        self.pressed = Pad::empty();
        self.tail = Pad::empty();
    }

    /// Call before pointer hit testing. A key held over an interaction
    /// must not turn into the right shoulder on the following menu.
    pub fn event(&mut self, event: &Event, default_e: bool) -> bool {
        // Touch-generated mouse events carry screen positions, not look
        // deltas. Keep pointer mode until a real mouse or keyboard takes over.
        match *event {
            Event::MouseMotion { which, .. }
            | Event::MouseButtonDown { which, .. }
            | Event::MouseButtonUp { which, .. } => {
                self.touch = which == u32::MAX; // SDL_TOUCH_MOUSEID
                if self.touch {
                    return false;
                }
            }
            Event::KeyDown { .. } => self.touch = false,
            _ => {}
        }
        match *event {
            Event::Window {
                win_event: WindowEvent::FocusLost | WindowEvent::FocusGained,
                ..
            } => {
                self.blocked = true;
                self.interact = false;
                self.clear();
            }
            Event::KeyDown {
                scancode: Some(Key::LAlt | Key::RAlt),
                ..
            } => {
                self.blocked = true;
                self.clear();
            }
            Event::KeyUp {
                scancode: Some(Key::E),
                ..
            } => self.interact = false,
            Event::KeyDown {
                scancode: Some(Key::E),
                repeat: false,
                ..
            } if default_e && !self.blocked => {
                self.interact = true;
                self.pressed |= Pad::A;
                return true;
            }
            Event::MouseMotion { xrel, yrel, .. } if self.captured => {
                if !self.blocked && xrel.is_finite() && yrel.is_finite() {
                    self.delta.0 += xrel;
                    self.delta.1 += yrel;
                }
                return true;
            }
            Event::MouseButtonDown {
                mouse_btn: button @ (MouseButton::Left | MouseButton::Right),
                ..
            } if self.captured || self.blocked => {
                if !self.blocked {
                    self.pressed |= if button == MouseButton::Left {
                        Pad::X
                    } else {
                        Pad::B
                    };
                }
                return true;
            }
            _ => {}
        }
        false
    }

    /// Decide once per poll, after all focus, overlay and device events.
    pub fn finish(
        &mut self,
        window: &Window,
        mouse: &MouseUtil,
        settings: Settings,
        available: bool,
        attack: bool,
    ) -> (Motion, Pad) {
        let blocked = std::mem::take(&mut self.blocked);
        let enabled = settings.free_camera
            && available
            && !self.touch
            && !blocked
            && window.has_input_focus();
        if !enabled {
            self.release(window, mouse);
            return Default::default();
        }
        if !self.captured {
            // SDL flushes pending motion when entering relative mode.
            mouse.set_relative_mouse_mode(window, true);
            self.captured = mouse.relative_mouse_mode(window);
            // E can be the very first keyboard event after a pad action.
            self.delta = (0., 0.);
            self.tail = Pad::empty();
        }
        if !self.captured {
            self.clear();
            return Default::default();
        }
        self.sample(settings, attack)
    }

    fn sample(&mut self, settings: Settings, attack: bool) -> (Motion, Pad) {
        let mut buttons = self.tail | self.pressed;
        self.tail = std::mem::take(&mut self.pressed);
        if !attack {
            buttons.remove(Pad::X);
            self.tail.remove(Pad::X);
        }
        (settings.motion(std::mem::take(&mut self.delta)), buttons)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clicks_span_a_guest_poll_but_stop_at_modals() {
        let mut c = Capture {
            captured: true,
            ..Default::default()
        };
        let settings = Settings::default();
        let press = |mouse_btn| Event::MouseButtonDown {
            timestamp: 0,
            window_id: 0,
            which: 0,
            mouse_btn,
            clicks: 1,
            x: 1.,
            y: 1.,
        };
        assert!(c.event(&press(MouseButton::Left), false));
        assert_eq!(c.sample(settings, true).1, Pad::X);
        assert_eq!(c.sample(settings, true).1, Pad::X);
        assert!(c.sample(settings, true).1.is_empty());
        c.event(&press(MouseButton::Left), false);
        assert!(c.sample(settings, false).1.is_empty());
        assert!(c.sample(settings, true).1.is_empty());
        c.event(&press(MouseButton::Right), false);
        assert_eq!(c.sample(settings, true).1, Pad::B);
        c.event(
            &Event::Window {
                timestamp: 0,
                window_id: 0,
                win_event: WindowEvent::FocusLost,
            },
            false,
        );
        c.event(&press(MouseButton::Left), false);
        assert!(c.sample(settings, true).1.is_empty());
    }
    #[test]
    fn touch_taps_do_not_attack_in_a_captured_window() {
        let mut c = Capture {
            captured: true,
            ..Default::default()
        };
        assert!(!c.event(
            &Event::MouseButtonDown {
                timestamp: 0,
                window_id: 0,
                which: u32::MAX,
                mouse_btn: MouseButton::Left,
                clicks: 1,
                x: 90.,
                y: 100.
            },
            false
        ));
        assert!(c.touch && c.pressed.is_empty());
    }
    #[test]
    fn interaction_leaves_custom_bindings_alone() {
        assert!(Capture::default_interact(Key::Return, Key::E));
        assert!(!Capture::default_interact(Key::Return, Key::F));
        assert!(!Capture::default_interact(Key::X, Key::E));
    }
    #[test]
    fn counts_have_no_threshold_or_frame_dependence() {
        let mut s = Settings::default();
        let small = s.motion((0.5, 0.25));
        assert!(small.yaw > 0. && small.tilt < 0.);
        assert_eq!(s.motion((32., 16.)).yaw, small.yaw * 64.);
        s.invert_mouse_y = true;
        s.mouse_sensitivity = 200;
        assert_eq!(s.motion((0.5, 0.25)).tilt, -2. * small.tilt);
        assert_eq!(s.motion((0., 0.)).yaw, 0.);
    }
}
