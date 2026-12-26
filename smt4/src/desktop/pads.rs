//! Every connected controller plays. A handheld lists its own buttons next to
//! things like a headset remote, and only use tells which one is the gamepad.
use super::Legends;
use sdl3::{
    gamepad::{Axis, Button, Gamepad},
    joystick::JoystickId,
    sys::joystick as raw,
};
use std::path::Path;

/// What the controller setup in the Android menus recorded for one controller.
struct Setup {
    vendor: u16,
    product: u16,
    name: String,
    mapping: String,
}

fn load(data: &Path) -> Vec<Setup> {
    std::fs::read_to_string(data.join("controllers.txt")).map_or_else(|_| vec![], |s| parse(&s))
}

/// One controller per line: `vendor:product:name`, a tab, then SDL's mapping.
fn parse(text: &str) -> Vec<Setup> {
    text.lines()
        .filter_map(|line| {
            let (id, mapping) = line.split_once('\t')?;
            let mut id = id.splitn(3, ':');
            let mut number = || u16::from_str_radix(id.next()?, 16).ok();
            Some(Setup {
                vendor: number()?,
                product: number()?,
                name: id.next()?.into(),
                mapping: mapping.into(),
            })
        })
        .collect()
}

impl Setup {
    /// SDL renames controllers it knows, but keeps their numbers. Built-in
    /// controls often have no numbers.
    fn matches(&self, vendor: u16, product: u16, name: &str) -> bool {
        (self.vendor, self.product) == (vendor, product)
            && ((vendor, product) != (0, 0)
                || self.name.split_whitespace().eq(name.split_whitespace()))
    }
}

/// Two controllers can share their numbers. The name tells them apart, unless
/// SDL changed it. Then the setup made last counts.
fn choose<'a>(setups: &'a [Setup], vendor: u16, product: u16, name: &str) -> Option<&'a Setup> {
    setups
        .iter()
        .filter(|s| s.matches(vendor, product, name))
        .max_by_key(|s| s.name.split_whitespace().eq(name.split_whitespace()))
}

struct Pad {
    id: JoystickId,
    device: Gamepad,
    configured: bool,
}

pub struct Pads {
    system: Option<(sdl3::JoystickSubsystem, sdl3::GamepadSubsystem)>,
    setups: Vec<Setup>,
    /// Each controller met so far, with SDL's own mapping for it.
    seen: Vec<(JoystickId, Option<String>)>,
    open: Vec<Pad>,
    /// The one used last. Its labels are the ones on screen.
    current: Option<JoystickId>,
}

impl Pads {
    pub fn new(sdl: &sdl3::Sdl, data: &Path) -> Self {
        Self::with_setups(sdl, load(data))
    }

    /// Read the controller setups again, after a visit to the Android menu.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn reload(&mut self, data: &Path) {
        self.replace(load(data));
    }

    fn replace(&mut self, setups: Vec<Setup>) {
        self.setups = setups;
        self.open.clear();
        for (id, original) in std::mem::take(&mut self.seen) {
            if let (Some((_, gamepads)), Some(original)) = (&mut self.system, original) {
                // A disconnected controller has no mapping to restore.
                let _ = gamepads.set_mapping(id, &original);
            }
        }
        self.connect();
    }

    fn with_setups(sdl: &sdl3::Sdl, setups: Vec<Setup>) -> Self {
        let system = sdl.joystick().and_then(|j| Ok((j, sdl.gamepad()?)));
        let mut pads = Self {
            system: system
                .map_err(|e| log::warn!("Controllers unavailable: {e}"))
                .ok(),
            setups,
            seen: vec![],
            open: vec![],
            current: None,
        };
        pads.connect();
        pads
    }

    pub fn connect(&mut self) {
        let Some((joysticks, gamepads)) = &mut self.system else {
            return;
        };
        self.open.retain(|p| p.device.connected());
        for id in joysticks.joysticks().unwrap_or_default() {
            // SAFETY: SDL accepts any ID here and returns 0 or null for a stale one.
            let (vendor, product, name): (u16, u16, String) = unsafe {
                let name = raw::SDL_GetJoystickNameForID(id.into());
                (
                    raw::SDL_GetJoystickVendorForID(id.into()),
                    raw::SDL_GetJoystickProductForID(id.into()),
                    if name.is_null() {
                        String::new()
                    } else {
                        std::ffi::CStr::from_ptr(name)
                            .to_string_lossy()
                            .into_owned()
                    },
                )
            };
            let setup = choose(&self.setups, vendor, product, &name);
            if !self.seen.iter().any(|(seen, _)| *seen == id) {
                self.seen.push((id, gamepads.mapping_for_id(id)));
                // Also turns a device SDL does not recognize into a gamepad.
                if let Some(setup) = setup {
                    let mapping = format!("*,*,{}", setup.mapping);
                    if let Err(e) = gamepads.set_mapping(id, &mapping) {
                        log::warn!("The setup for {name} was not applied: {e:?}");
                    }
                }
                println!(
                    "controller={name} id={vendor:04x}:{product:04x} gamepad={} setup={}",
                    gamepads.is_gamepad(id),
                    setup.is_some()
                );
            }
            if gamepads.is_gamepad(id) && !self.open.iter().any(|p| p.id == id) {
                match gamepads.open(id) {
                    Ok(device) => self.open.push(Pad {
                        id,
                        device,
                        configured: setup.is_some(),
                    }),
                    Err(e) => log::warn!("Cannot open {name}: {e}"),
                }
            }
        }
    }

    /// Call for each controller event, so the labels follow the one in use.
    pub fn used(&mut self, id: JoystickId) {
        self.current = Some(id);
    }

    pub fn legends(&self) -> Option<Legends> {
        let pad = self
            .open
            .iter()
            .find(|p| Some(p.id) == self.current)
            .or_else(|| self.open.iter().find(|p| p.device.has_axis(Axis::LeftX)))
            .or(self.open.first())?;
        // The setup asked for each button by the name the game gives it.
        Some(if pad.configured {
            Legends(["A", "B", "Y", "X"])
        } else {
            Legends::read(&pad.device)
        })
    }

    pub fn button(&self, button: Button) -> bool {
        self.open.iter().any(|p| p.device.button(button))
    }

    /// The controller pushed furthest wins, so an idle one never holds back another.
    pub fn axis(&self, axis: Axis) -> f32 {
        self.open
            .iter()
            .map(|p| p.device.axis(axis) as f32 / 32768.)
            .fold(0., |a, b| if b.abs() > a.abs() { b } else { a })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdl3::sys::{gamepad::*, init::*, joystick::*};

    #[test]
    fn a_setup_only_applies_to_its_own_controller() {
        let setups = parse(
            "045e:028e:X-Box 360 pad\ta:b1,b:b0,\n0000:0000:Odin  Controller\ta:b0,\nbroken\n",
        );
        assert_eq!(setups.len(), 2);
        assert_eq!(setups[0].mapping, "a:b1,b:b0,");
        assert!(setups[0].matches(0x45e, 0x28e, "Xbox 360 Controller"));
        assert!(!setups[0].matches(0, 0, "X-Box 360 pad"));
        assert!(setups[1].matches(0, 0, "Odin Controller"));
        assert!(!setups[1].matches(0, 0, "gpio-keys"));
    }

    #[test]
    fn controllers_with_the_same_numbers_keep_their_own_setups() {
        let setups = parse("045e:028e:Built-in\tfirst\n045e:028e:Bluetooth  pad\tsecond\n");
        let mapping = |name| &choose(&setups, 0x45e, 0x28e, name).unwrap().mapping;
        assert_eq!(mapping("Built-in"), "first");
        assert_eq!(mapping("Bluetooth pad"), "second");
        // SDL's own name for both.
        assert_eq!(mapping("Xbox 360 Controller"), "second");
        assert!(choose(&setups, 1, 2, "Built-in").is_none());
    }

    /// The Thor's failure: a device without sticks comes first in SDL's list.
    #[test]
    fn a_remote_listed_first_does_not_hide_the_gamepad() {
        let attach = |name: &std::ffi::CStr, axes: u16, buttons: u16| unsafe {
            let mut desc: SDL_VirtualJoystickDesc = std::mem::zeroed();
            desc.version = std::mem::size_of::<SDL_VirtualJoystickDesc>() as u32;
            desc.r#type = SDL_JOYSTICK_TYPE_GAMEPAD.0 as u16;
            desc.naxes = axes;
            desc.nbuttons = buttons;
            desc.name = name.as_ptr();
            SDL_AttachVirtualJoystick(&desc)
        };
        sdl3::hint::set("SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", "1");
        assert!(unsafe { SDL_InitSubSystem(SDL_INIT_GAMEPAD) });
        let ids = [attach(c"remote", 0, 1), attach(c"built-in", 6, 15)];
        assert!(ids.iter().all(|id| id.0 != 0), "{}", sdl3::get_error());
        let sdl = sdl3::init().unwrap();
        let setup = parse("0000:0000:built-in\ta:b3,b:b1,y:b0,leftx:a0,\n");
        let mut pads = Pads::with_setups(&sdl, setup);
        // Before any input, the labels already belong to the one with sticks.
        assert!(pads.legends() == Some(Legends(["A", "B", "Y", "X"])));
        let raw = unsafe { SDL_GetJoystickFromID(ids[1]) };
        unsafe {
            assert!(SDL_SetJoystickVirtualButton(raw, 3, true));
            assert!(SDL_SetJoystickVirtualAxis(raw, 0, -30000));
            SDL_UpdateGamepads();
        }
        assert!(pads.button(Button::South), "the setup's own button for A");
        assert!(!pads.button(Button::North));
        assert!(pads.axis(Axis::LeftX) < -0.9);
        pads.used(JoystickId::from(ids[0]));
        assert!(pads.legends() == Some(Legends::default()));
        // Removing the setup brings back SDL's own mapping.
        pads.replace(vec![]);
        unsafe {
            let raw = SDL_GetJoystickFromID(ids[1]);
            assert!(SDL_SetJoystickVirtualButton(raw, 3, true));
            SDL_UpdateGamepads();
        }
        pads.used(JoystickId::from(ids[1]));
        assert!(pads.button(Button::North) && !pads.button(Button::South));
        assert!(pads.legends() == Some(Legends::default()));
        drop(pads);
        unsafe {
            for id in ids {
                SDL_DetachVirtualJoystick(id);
            }
            SDL_QuitSubSystem(SDL_INIT_GAMEPAD);
        }
    }
}
