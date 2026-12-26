//! The Android app's native half: Java owns the launcher, the menus and the window, this runs the game.
#![cfg(target_os = "android")]

mod audio;
mod driver;
mod game;
mod log_file;
mod manage;

use std::panic::{catch_unwind, AssertUnwindSafe};

use jni::objects::{JClass, JFloatArray, JObject, JObjectArray, JString};
use jni::sys::{jboolean, jfloat, jint, jstring};
use jni::JNIEnv;

fn text(env: &mut JNIEnv, string: &JString) -> String {
    env.get_string(string).map(Into::into).unwrap_or_default()
}

fn answer(env: &mut JNIEnv, text: &str) -> jstring {
    env.new_string(text).map_or(std::ptr::null_mut(), |string| string.into_raw())
}

/// a panic must not cross into Java, which would end the app with no word of why.
fn guarded<T>(otherwise: T, work: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or(otherwise)
}

/// writes the log to a file too, one the player can send.
#[no_mangle]
pub extern "system" fn Java_app_onescreen_Native_log(mut env: JNIEnv, _: JClass, path: JString) {
    let path = text(&mut env, &path);
    guarded((), || log_file::start(&path));
}

/// starts the game with settings, names and values in turn. it waits for a window.
#[no_mangle]
pub extern "system" fn Java_app_onescreen_Native_start(mut env: JNIEnv, _: JClass, settings: JObjectArray) {
    let mut words = Vec::new();
    for at in 0..env.get_array_length(&settings).unwrap_or(0) {
        if let Ok(word) = env.get_object_array_element(&settings, at) {
            words.push(text(&mut env, &JString::from(word)));
        }
    }
    guarded((), || game::start(&words));
}

/// takes new settings, some of which wait for a restart.
#[no_mangle]
pub extern "system" fn Java_app_onescreen_Native_configure(mut env: JNIEnv, _: JClass, settings: JObjectArray) {
    let mut words = Vec::new();
    for at in 0..env.get_array_length(&settings).unwrap_or(0) {
        if let Ok(word) = env.get_object_array_element(&settings, at) {
            words.push(text(&mut env, &JString::from(word)));
        }
    }
    guarded((), || game::configure(&words));
}

/// the window to draw in, or null for the one that is going away, which is let go of before this returns.
#[no_mangle]
pub extern "system" fn Java_app_onescreen_Native_surface(env: JNIEnv, _: JClass, surface: JObject) {
    let window = if surface.is_null() {
        None
    } else {
        // SAFETY: Java hands over a live Surface, and the window made from it holds its own reference
        unsafe { ndk::native_window::NativeWindow::from_surface(env.get_native_interface(), surface.as_raw()) }
    };
    guarded((), || game::window(window));
}

#[no_mangle]
pub extern "system" fn Java_app_onescreen_Native_input(_: JNIEnv, _: JClass, buttons: jint, left_x: jfloat, left_y: jfloat, right_x: jfloat, right_y: jfloat) {
    guarded((), || game::pad(buttons as u32, [left_x, left_y], [right_x, right_y]));
}

/// a finger on the window, in its pixels, or off it.
#[no_mangle]
pub extern "system" fn Java_app_onescreen_Native_touch(_: JNIEnv, _: JClass, x: jfloat, y: jfloat, down: jboolean) {
    guarded((), || game::touch((down != 0).then_some((x, y))));
}

/// one of game::Command by its number.
#[no_mangle]
pub extern "system" fn Java_app_onescreen_Native_command(_: JNIEnv, _: JClass, command: jint) {
    guarded((), || game::command(command));
}

/// "starting", "running", "ended", or "failed" and why on the lines after it.
#[no_mangle]
pub extern "system" fn Java_app_onescreen_Native_state(mut env: JNIEnv, _: JClass) -> jstring {
    let state = guarded(String::new(), game::state);
    answer(&mut env, &state)
}

/// what the last command came to, once, or an empty text.
#[no_mangle]
pub extern "system" fn Java_app_onescreen_Native_notice(mut env: JNIEnv, _: JClass) -> jstring {
    let notice = guarded(String::new(), game::notice);
    answer(&mut env, &notice)
}

/// fills out with frames a second, the speed in percent and the milliseconds a frame took to make, and frames with
/// the last times between two pictures, and returns how many of those there are.
#[no_mangle]
pub extern "system" fn Java_app_onescreen_Native_stats(env: JNIEnv, _: JClass, out: JFloatArray, frames: JFloatArray) -> jint {
    let (now, times) = guarded(Default::default(), game::stats);
    let room = env.get_array_length(&frames).unwrap_or(0).max(0) as usize;
    let times = &times[times.len().saturating_sub(room)..];
    let _ = env.set_float_array_region(&out, 0, &now);
    let _ = env.set_float_array_region(&frames, 0, times);
    times.len() as jint
}

/// asks about games, mods and texture packs. request and answer are JSON, see manage.rs.
#[no_mangle]
pub extern "system" fn Java_app_onescreen_Native_ask(mut env: JNIEnv, _: JClass, request: JString) -> jstring {
    let request = text(&mut env, &request);
    let reply = guarded(r#"{"error":"Hingeless stopped working on this. The log says more."}"#.to_owned(), || manage::ask(&request));
    answer(&mut env, &reply)
}

/// files unpacked by the install that is running.
#[no_mangle]
pub extern "system" fn Java_app_onescreen_Native_progress(_: JNIEnv, _: JClass) -> jint {
    manage::PROGRESS.files.load(std::sync::atomic::Ordering::Relaxed) as jint
}

#[no_mangle]
pub extern "system" fn Java_app_onescreen_Native_cancel(_: JNIEnv, _: JClass) {
    manage::PROGRESS.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
}
