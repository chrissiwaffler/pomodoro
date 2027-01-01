//! Screen, pointer and platform preferences.
//!
//! A no-key panel is not guaranteed motion events, so hover is *sampled*: one AppKit call per
//! frame, no tracking areas to fight with.

use objc2_app_kit::{NSEvent, NSWorkspace};

/// Where the pointer is right now, in Cocoa bottom-left points.
pub fn mouse_location() -> Option<(f32, f32)> {
    let p = NSEvent::mouseLocation();
    Some((p.x as f32, p.y as f32))
}

/// Whether a mouse button is down anywhere, so a drag can end even if the release happened
/// outside the panel.
pub fn mouse_pressed() -> bool {
    NSEvent::pressedMouseButtons() != 0
}

/// Whether the system asks for reduced motion. Decorative animation collapses when it does.
pub fn reduce_motion() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}
