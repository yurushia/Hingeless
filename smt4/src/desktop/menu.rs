//! Deliberately outside the game loop. SDL keeps servicing the window, but
//! the guest, its audio queue and the mapper all stay on the same tick.
use super::*;
use crate::{
    settings::{self, Command, Exit},
    ui::Ui,
};

fn keyboard(key: Key, repeat: bool) -> Option<Command> {
    Some(match key {
        Key::Down | Key::S => Command::Next,
        Key::Up | Key::W => Command::Previous,
        Key::Left | Key::A => Command::Left,
        Key::Right | Key::D => Command::Right,
        Key::Return | Key::KpEnter if !repeat => Command::Confirm,
        Key::Escape | Key::F6 | Key::AcBack if !repeat => Command::Back,
        _ => return None,
    })
}
fn gamepad(button: Button, layout: crate::mods::Buttons) -> Option<Command> {
    // Keep the running profile until restart, even while editing Mods.
    let circle = layout == crate::mods::Buttons::Normal;
    Some(match button {
        Button::DPadDown => Command::Next,
        Button::DPadUp => Command::Previous,
        Button::DPadLeft => Command::Left,
        Button::DPadRight => Command::Right,
        Button::East if circle => Command::Confirm,
        Button::South if circle => Command::Back,
        Button::South => Command::Confirm,
        Button::East | Button::LeftStick => Command::Back,
        _ => return None,
    })
}
fn stick(axis: Axis, value: i16, held: &mut [bool; 2]) -> Option<Command> {
    let i = match axis {
        Axis::LeftX => 0,
        Axis::LeftY => 1,
        _ => return None,
    };
    if value.unsigned_abs() < 8000 {
        held[i] = false;
    }
    if value.unsigned_abs() < 17000 || held[i] {
        return None;
    }
    held[i] = true;
    Some(match (i, value > 0) {
        (0, false) => Command::Left,
        (0, true) => Command::Right,
        (_, false) => Command::Previous,
        (_, true) => Command::Next,
    })
}

impl Desktop {
    /// Silence the game and let go of every input before a menu opens.
    fn suspend(&mut self) -> Result<()> {
        self.fast_forward(false)?;
        if let Some(stream) = &self.audio {
            stream.pause()?;
            set_frequency(stream, 1.)?;
        }
        // Leave the queued samples intact. On return, refill a partial
        // buffer before the next callback, just as at initial startup.
        self.playback.suspend();
        self.inspect = false;
        self.peek = false;
        self.pointer = None;
        self.mouse_held = false;
        self.clicked = false;
        self.mapper = false;
        self.await_release = true;
        Ok(())
    }

    #[cfg(not(target_os = "android"))]
    pub fn pause_menu(
        &mut self,
        ui: &mut Ui,
        o: &Options,
        s: &mut zakuro_core::System,
    ) -> Result<Exit> {
        self.suspend()?;
        let mut menu = settings::Menu::new(self.prefs, s.gpu.shows_directly());
        menu.scan_mods(&o.data);
        menu.manager.data = o.data.clone();
        menu.manager.safe = o.safe_mode;
        menu.manager.load_addons();
        menu.manager.textures.live = self.live_textures.clone();
        menu.manager.mods = self.mod_selection.clone();
        if let Some(path) = self.texture_drop.take() {
            menu.mods_page = menu.manager.choose(path);
            if menu.mods_page {
                menu.index = menu.rows().len() - 1;
            }
        } else if menu.manager.mods.failure().is_some()
            || o.manage_mods && s.recompiled_instructions == 0
        {
            menu.mods_page = true;
            if menu.manager.mods.failure().is_some() {
                menu.manager.page = crate::manager::Page::Recovery;
            }
        }
        let creator = self.canvas.texture_creator();
        let mut tex = creator.create_texture_streaming(PixelFormat::RGBA32, 1280, 720)?;
        tex.set_scale_mode(sdl3::render::ScaleMode::Linear);
        let mut pix = tiny_skia::Pixmap::new(1280, 720).unwrap();
        let mut dirty = true;
        let mut held = [false; 2];
        let mut shown = None;
        log::debug!("Settings opened");
        loop {
            menu.manager.textures.hd_off = !menu.prefs.mods.hd;
            menu.manager.poll_file();
            menu.manager.poll_textures();
            if let Some(kind) = menu.manager.textures.picker.take() {
                let pattern = if kind == crate::manager::Picker::Folder {
                    ""
                } else {
                    "zip"
                };
                match crate::setup::pick_file(&mut self.events, "Texture Pack", pattern) {
                    Ok(Some(path)) => menu.manager.import_textures(path),
                    Err(e) => menu.manager.notice = e.to_string(),
                    Ok(None) => (),
                }
                dirty = true;
            }
            dirty |= std::mem::take(&mut menu.manager.dirty);
            let size = self.canvas.output_size()?;
            if dirty || shown != Some(size) {
                if dirty {
                    let pad = if menu.editor.is_some() {
                        self.pads.legends()
                    } else {
                        self.gamepad()
                    };
                    ui.pause_page(&mut pix, &menu, o, pad);
                    tex.update(None, pix.data(), 1280 * 4)?;
                    dirty = false;
                }
                self.canvas.set_draw_color(Color::RGB(0, 0, 0));
                self.canvas.clear();
                self.canvas
                    .copy(&tex, None, viewport(size, crate::projection::WIDE))?;
                if crate::developer_env("DUMP_MENU").is_some() {
                    let name = if let Some(b) = &menu.backups {
                        format!("backup-{}-{}-{}", b.row, b.confirm, b.replace)
                    } else if let Some(e) = &menu.editor {
                        format!("control-{}-{}-{}", e.row, e.pad, e.waiting)
                    } else if menu.manager.active() {
                        format!("pack-{:?}-{}", menu.manager.page, menu.manager.row)
                    } else if menu.mods_page {
                        format!("mods-{}", menu.index)
                    } else if menu.confirm {
                        "quit".into()
                    } else {
                        format!("row-{}", menu.index)
                    };
                    self.capture = Some(o.data.join(format!("menu-{name}.ppm")));
                    self.read_capture()?;
                }
                self.canvas.present();
                shown = Some(size);
            }
            if std::mem::take(&mut menu.manager.picker) {
                match crate::setup::pick_file(&mut self.events, "Masakado mods", "zip;7z") {
                    Ok(Some(path)) => {
                        menu.manager.choose(path);
                    }
                    Ok(None) => (),
                    Err(e) => menu.manager.notice = e.to_string(),
                }
                dirty = true;
                continue;
            }
            if std::mem::take(&mut menu.manager.apply_extra) {
                let archive = menu.manager.archive.as_ref().ok_or("Missing add-on")?;
                menu.manager.notice = crate::i18n::READING.into();
                ui.pause_page(&mut pix, &menu, o, self.gamepad());
                tex.update(None, pix.data(), 1280 * 4)?;
                self.canvas
                    .copy(&tex, None, viewport(size, crate::projection::WIDE))?;
                self.canvas.present();
                let result = std::thread::scope(|scope| {
                    let prefs = menu.prefs;
                    let old = self.prefs;
                    let dir = &o.data;
                    let job = scope
                        .spawn(move || archive.apply(dir, prefs, old).map_err(|e| e.to_string()));
                    while !job.is_finished() {
                        self.events.pump_events();
                        std::thread::sleep(std::time::Duration::from_millis(35));
                    }
                    job.join()
                        .unwrap_or_else(|_| Err("Installer failed".into()))
                });
                menu.manager.notice.clear();
                match result {
                    Ok(()) => return Ok(Exit::Restart),
                    Err(e) => {
                        menu.manager.notice = e;
                        menu.manager.row = 0;
                    }
                }
                dirty = true;
                continue;
            }
            let Some(event) = self.events.wait_event_timeout_ms(100) else {
                continue;
            };
            self.keyboard_active = keyboard_active(&event, self.keyboard_active);
            if let Some(id) = controller(&event) {
                self.pads.used(id);
            }
            // Consume the capture before interpreting host shortcuts, including
            // F10. A held key must not bind itself on auto-repeat.
            if let Some(e) = menu.editor.as_mut().filter(|e| e.waiting) {
                let (key, button) = match event {
                    Event::KeyDown { repeat: true, .. } => continue,
                    Event::KeyDown {
                        scancode: Some(key),
                        repeat: false,
                        ..
                    } => (Some(key), None),
                    Event::GamepadButtonDown { button, .. } => (None, Some(button)),
                    _ => (None, None),
                };
                if key.is_some() || button.is_some() {
                    e.capture(&mut menu.prefs.bindings, key, button);
                    dirty = true;
                    continue;
                }
            }
            let cmd = match event {
                Event::DropFile { filename, .. }
                    if menu.editor.is_none() && menu.backups.is_none() && !menu.confirm =>
                {
                    if menu.manager.choose(filename.into()) {
                        menu.mods_page = true;
                        menu.index = menu.rows().len() - 1;
                    }
                    continue;
                }
                Event::Quit { .. }
                | Event::KeyDown {
                    scancode: Some(Key::F10),
                    ..
                } => return Ok(Exit::Quit),
                Event::KeyDown {
                    scancode: Some(key),
                    repeat,
                    ..
                } => keyboard(key, repeat),
                Event::MouseButtonDown {
                    mouse_btn: sdl3::mouse::MouseButton::Left,
                    x,
                    y,
                    ..
                } => {
                    let r = viewport(self.canvas.window().size(), crate::projection::WIDE);
                    let x = ((x - r.x) * 1280. / r.w) as i32;
                    let y = ((y - r.y) * 720. / r.h) as i32;
                    if let Some(b) = &menu.backups {
                        b.click(x, y)
                    } else if let Some(editor) = &menu.editor {
                        editor.click(x, y)
                    } else {
                        settings::click(x, y, menu.confirm)
                    }
                }
                Event::GamepadAdded { .. } | Event::GamepadRemoved { .. } => {
                    self.pads.connect();
                    held = [false; 2];
                    dirty = true;
                    None
                }
                Event::GamepadButtonDown { button, .. } => gamepad(button, o.prefs.mods.buttons),
                Event::GamepadAxisMotion { axis, value, .. } => stick(axis, value, &mut held),
                Event::Window { .. } => {
                    shown = None;
                    None
                }
                _ => None,
            };
            let Some(cmd) = cmd else {
                continue;
            };
            dirty = true;
            let dismiss_error = menu.error && cmd == Command::Back;
            let was_controls = menu.editor.is_some();
            let exit = if let Some(browser) = &mut menu.backups {
                use crate::saves::browser::Action;
                match browser.apply(&o.saves, cmd) {
                    Action::Close => {
                        menu.backups = None;
                        continue;
                    }
                    Action::Stay => continue,
                    Action::Restart(name) => Some(Exit::Restore(name)),
                }
            } else {
                let mut exit = menu.apply(cmd);
                if let Some(addon) = menu.manager.remove.take() {
                    match addon.uninstall(&o.data, menu.prefs, self.prefs) {
                        Ok(()) => return Ok(Exit::Restart),
                        Err(e) => {
                            menu.manager.notice = e.to_string();
                            menu.manager.row = 0;
                            continue;
                        }
                    }
                }
                if std::mem::take(&mut menu.manager.apply_packages) {
                    let mut proposed = o.clone();
                    proposed.prefs = menu.prefs;
                    match menu.manager.mods.apply(&proposed) {
                        Ok(batch) => {
                            menu.manager.pending = Some(batch);
                            exit = Some(Exit::Restart);
                        }
                        Err(e) => {
                            menu.manager.notice = e.to_string();
                            menu.manager.page = crate::manager::Page::Packages;
                            menu.manager.row = 0;
                        }
                    }
                }
                if let Some(b) = &mut menu.backups {
                    b.open(&o.saves);
                }
                exit
            };
            let Some(exit) = exit else {
                if !was_controls && matches!(event, Event::GamepadButtonDown { .. }) {
                    if let Some(editor) = &mut menu.editor {
                        editor.pad = true;
                    }
                }
                continue;
            };
            let mut pending = menu.manager.pending.take();
            if !dismiss_error && !o.safe_mode {
                let mut next = menu.prefs;
                if pending.is_some() && menu.manager.textures.confirmed_hd {
                    next.mods.hd = true;
                }
                let mods_changed = pending.is_some();
                let saved = next
                    .save_in(self.prefs, &o.data, pending.as_mut())
                    .and_then(|_| pending.take().map_or(Ok(()), |batch| batch.finish()));
                if let Err(e) = saved {
                    log::warn!("Settings were not saved: {e}");
                    menu.backups = None;
                    if mods_changed {
                        drop(pending);
                        // Preserve the staged package selection for a retry. A
                        // failed texture import must reopen the old library.
                        if matches!(menu.manager.page, crate::manager::Page::Textures(_)) {
                            menu.manager.close_textures();
                            menu.manager.page = crate::manager::Page::Mods;
                            menu.manager.open_textures();
                        } else {
                            menu.manager.page = crate::manager::Page::Packages;
                            menu.manager.row = 0;
                        }
                        menu.manager.notice = crate::i18n::COULD_NOT_WRITE_SETTINGS.into();
                    } else {
                        menu.error = true;
                    }
                    continue;
                }
            } else {
                menu.prefs = self.prefs;
            }
            menu.manager.close_textures();
            if !matches!(exit, Exit::Resume) {
                return Ok(exit);
            }
            break;
        }
        if self.prefs.window != menu.prefs.window {
            if let Err(e) = self
                .canvas
                .window_mut()
                .set_fullscreen(menu.prefs.fullscreen())
            {
                log::warn!("Display change failed: {e}");
            }
        }
        self.adopt(menu.prefs, ui, s)?;
        self.resume();
        Ok(Exit::Resume)
    }

    /// Apply every preference that does not need a restart.
    fn adopt(
        &mut self,
        next: settings::Settings,
        ui: &mut Ui,
        s: &mut zakuro_core::System,
    ) -> Result<()> {
        if self.prefs.interpolation != next.interpolation {
            s.set_interpolation(next.interpolation);
        }
        self.prefs = next;
        self.show_performance()?;
        ui.bindings(self.prefs.bindings);
        if let Some(stream) = &self.audio {
            stream.set_gain(self.prefs.gain())?;
        }
        Ok(())
    }

    fn resume(&mut self) {
        self.configure_pacing(self.unpaced);
        self.deadline = Instant::now() + self.playback.lead;
        log::debug!("Resuming with preferences {:?}", self.prefs);
    }

    /// Show the Android menu over the game. It edits settings.toml and the
    /// profile through manage.rs, then GameMenu.java answers with one of these keys.
    #[cfg(target_os = "android")]
    pub fn pause_menu(
        &mut self,
        ui: &mut Ui,
        o: &Options,
        s: &mut zakuro_core::System,
    ) -> Result<Exit> {
        self.suspend()?;
        // F5 only ever comes from the closing menu. The shortcut sends F6, which
        // can arrive again before the menu shows.
        // SAFETY: SDL forwards the number to its activity.
        if !unsafe { sdl3::sys::system::SDL_SendAndroidMessage(0x8000, 0) } {
            return Err(sdl3::get_error().into());
        }
        let answer = loop {
            match self.events.wait_event() {
                Event::Quit { .. } => return Ok(Exit::Quit),
                Event::GamepadAdded { .. } | Event::GamepadRemoved { .. } => self.pads.connect(),
                Event::KeyDown {
                    scancode: Some(key @ (Key::F5 | Key::F9 | Key::F10)),
                    ..
                } => break key,
                _ => (),
            }
        };
        let mut next = settings::Settings::load(&o.data).unwrap_or_else(|e| {
            log::warn!("Cannot load settings: {e}");
            self.prefs
        });
        next.mods = next.mods.available(&o.data);
        next.bindings = next.bindings.with_buttons(o.prefs.mods.buttons.name());
        next.interpolation &= s.gpu.shows_directly();
        self.adopt(next, ui, s)?;
        self.pads.reload(&o.data);
        self.resume();
        Ok(match answer {
            Key::F9 => crate::manage::restoring().map_or(Exit::Restart, Exit::Restore),
            Key::F10 => Exit::Quit,
            _ => Exit::Resume,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stick_requires_recentering_and_confirm_cannot_repeat() {
        let mut held = [false; 2];
        assert_eq!(stick(Axis::LeftY, 24000, &mut held), Some(Command::Next));
        assert_eq!(stick(Axis::LeftY, 27000, &mut held), None);
        assert_eq!(stick(Axis::LeftY, -400, &mut held), None);
        assert_eq!(
            stick(Axis::LeftY, -27000, &mut held),
            Some(Command::Previous)
        );
        use crate::mods::Buttons::*;
        assert_eq!(gamepad(Button::South, Default), Some(Command::Confirm));
        assert_eq!(gamepad(Button::East, Normal), Some(Command::Confirm));
        assert_eq!(gamepad(Button::South, Normal), Some(Command::Back));
        assert_eq!(gamepad(Button::South, Flipped), Some(Command::Confirm));
        assert_eq!(gamepad(Button::East, Flipped), Some(Command::Back));
        assert_eq!(gamepad(Button::LeftStick, Default), Some(Command::Back));
        assert_eq!(keyboard(Key::Return, true), None);
        assert_eq!(keyboard(Key::Escape, true), None);
    }
    #[test]
    fn intentional_pause_rearms_the_buffer_without_counting_a_starvation() {
        let mut p = Playback::default();
        p.playing = true;
        p.starved = 1;
        p.callback_frames = 850;
        p.low = true;
        p.ratio_ppm = 5000;
        p.lead = STEP;
        let target = p.target();
        assert!(p.ratio(target * 2) > 1.);
        p.suspend();
        assert_eq!(p.target(), target);
        assert_eq!(p.starved, 1);
        assert!(!p.playing && !p.low);
        assert_eq!(p.ratio(target), 1.);
        assert_eq!(p.lead, Duration::ZERO);
    }
}
