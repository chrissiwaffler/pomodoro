//! The platform layer: the menu bar item, the sounds, and the surgery that turns GPUI's window
//! into a floating panel that never takes focus.
//!
//! Everything here is deliberately dumb — the GUI keeps no Cocoa types and the platform keeps
//! no timer state, so the two can be reasoned about separately.

#[cfg(target_os = "macos")]
mod audio;
#[cfg(target_os = "macos")]
mod panel;
#[cfg(target_os = "macos")]
mod status;
#[cfg(target_os = "macos")]
mod system;
#[cfg(target_os = "macos")]
mod watchdog;

/// The menu bar's pending click, cleared by the read.
pub const ACTION_NONE: i32 = 0;
pub const ACTION_PAUSE: i32 = 1;
pub const ACTION_BREAK: i32 = 2;
pub const ACTION_RESET: i32 = 3;
pub const ACTION_QUIT: i32 = 4;

#[cfg(target_os = "macos")]
pub fn install() -> bool {
    status::install()
}
#[cfg(target_os = "macos")]
pub fn take_action() -> i32 {
    status::take_action()
}
#[cfg(target_os = "macos")]
pub fn set_clock(mode: i32, seconds: i64, blink_on: bool) {
    status::set_clock(mode, seconds, blink_on)
}
#[cfg(target_os = "macos")]
pub fn play_code(code: i32, rate: f32) {
    audio::play_code(code, rate)
}
#[cfg(target_os = "macos")]
pub fn play_code_fx(code: i32, pitch: f32, rate: f32, wet: f32) {
    audio::play_code_fx(code, pitch, rate, wet)
}
#[cfg(target_os = "macos")]
pub fn polish() {
    panel::polish()
}
#[cfg(target_os = "macos")]
pub fn place_top_right() {
    panel::place_top_right()
}
#[cfg(target_os = "macos")]
pub fn show() {
    panel::show()
}
#[cfg(target_os = "macos")]
pub fn panel_origin() -> Option<(f32, f32)> {
    panel::panel_origin()
}
#[cfg(target_os = "macos")]
pub fn set_origin(x: f32, y: f32) {
    panel::set_origin(x, y)
}
#[cfg(target_os = "macos")]
pub fn set_glass(presence: f32) {
    panel::set_glass(presence)
}
#[cfg(target_os = "macos")]
pub fn primary_visible() -> Option<(f32, f32, f32, f32)> {
    panel::primary_visible()
}
#[cfg(target_os = "macos")]
pub fn mouse_location() -> Option<(f32, f32)> {
    system::mouse_location()
}
#[cfg(target_os = "macos")]
pub fn mouse_pressed() -> bool {
    system::mouse_pressed()
}
#[cfg(target_os = "macos")]
pub fn reduce_motion() -> bool {
    system::reduce_motion()
}
#[cfg(target_os = "macos")]
pub fn keep_awake() {
    watchdog::install()
}
#[cfg(target_os = "macos")]
pub fn beat() {
    watchdog::beat()
}
#[cfg(target_os = "macos")]
pub fn nudge_if_stalled() {
    watchdog::nudge_if_stalled()
}

// ---------------------------------------------------------------------------
// Elsewhere: the timer still runs, it just cannot speak to a menu bar.
// ---------------------------------------------------------------------------

#[cfg(not(target_os = "macos"))]
mod elsewhere {
    pub fn install() -> bool {
        false
    }
    pub fn take_action() -> i32 {
        0
    }
    pub fn set_clock(_mode: i32, _secs: i64, _blink: bool) {}
    pub fn play_code(_code: i32, _rate: f32) {}
    pub fn play_code_fx(_code: i32, _pitch: f32, _rate: f32, _wet: f32) {}
    pub fn polish() {}
    pub fn place_top_right() {}
    pub fn show() {}
    pub fn panel_origin() -> Option<(f32, f32)> {
        None
    }
    pub fn set_origin(_x: f32, _y: f32) {}
    pub fn set_glass(_presence: f32) {}
    pub fn primary_visible() -> Option<(f32, f32, f32, f32)> {
        None
    }
    pub fn mouse_location() -> Option<(f32, f32)> {
        None
    }
    pub fn mouse_pressed() -> bool {
        false
    }
    pub fn reduce_motion() -> bool {
        false
    }
    pub fn keep_awake() {}
    pub fn beat() {}
    pub fn nudge_if_stalled() {}
}

#[cfg(not(target_os = "macos"))]
pub use elsewhere::*;
