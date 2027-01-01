//! Window surgery: turn the window GPUI opened into a floating HUD that never takes the
//! keyboard and never activates the app, and give it native glass behind the plate.
//!
//! The rules that matter, learned the hard way in the original:
//!
//! * `NonactivatingPanel` on an `NSPanel` is what stops a click from activating the app.
//! * `canBecomeKeyWindow = NO` is what stops it from taking the keyboard — and a *view* in a
//!   non-key window still receives `mouseDown`, so buttons keep working.
//! * `orderFrontRegardless` shows the window without activating anything.
//! * A shadow is not ours: its inner ring hugs the window edge and reads as a border the panel
//!   never draws, so it is turned off.

use std::cell::RefCell;
use std::ffi::CStr;

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{ffi, sel, Message};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSApplication, NSApplicationActivationPolicy, NSColor, NSPanel,
    NSScreen, NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState,
    NSVisualEffectView, NSWindowCollectionBehavior, NSWindowOrderingMode, NSWindowStyleMask,
    NSFloatingWindowLevel,
};
use objc2_foundation::{MainThreadMarker, NSPoint};

use crate::state::{H, MARGIN, W};

thread_local! {
    static PANEL: RefCell<Option<Retained<NSPanel>>> = const { RefCell::new(None) };
    static GLASS: RefCell<Option<Retained<NSVisualEffectView>>> = const { RefCell::new(None) };
}

fn any<T: Message + ?Sized>(o: &T) -> &AnyObject {
    unsafe { &*(o as *const T as *const AnyObject) }
}

fn class_name(obj: &AnyObject) -> String {
    unsafe {
        let cls: &AnyClass = obj.class();
        CStr::from_ptr(ffi::class_getName(cls as *const AnyClass))
            .to_string_lossy()
            .into_owned()
    }
}

/// GPUI creates panels as `GPUIPanel` (an `NSPanel` subclass). Finding it by class keeps this
/// from depending on how many windows the app has.
fn find_panel() -> Option<Retained<NSPanel>> {
    let mtm = MainThreadMarker::new()?;
    let app = NSApplication::sharedApplication(mtm);
    let windows = app.windows();
    let mut found = None;
    for window in windows.iter() {
        if class_name(any(&*window)) == "GPUIPanel" {
            let cast: Retained<NSPanel> = unsafe { Retained::cast_unchecked(window.clone()) };
            found = Some(cast);
            break;
        }
    }
    found
}

fn with<T>(f: impl FnOnce(&NSPanel) -> T) -> Option<T> {
    PANEL.with(|cell| {
        if cell.borrow().is_none() {
            *cell.borrow_mut() = find_panel();
        }
        let borrow = cell.borrow();
        borrow.as_ref().map(|p| f(p))
    })
}

/// Nothing here may be focusable: `NO` for both, patched onto the *existing* class, because the
/// class is what AppKit asks and GPUI has already registered it.
unsafe extern "C-unwind" fn imp_no(
    _this: *mut AnyObject,
    _sel: objc2::runtime::Sel,
) -> objc2::runtime::Bool {
    objc2::runtime::Bool::NO
}

/// One-time dressing of the panel. Safe to call more than once.
pub fn polish() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    // No Dock icon, no app menu, no Cmd-Tab entry: the countdown lives in the menu bar, so the
    // app has no business being an activatable application at all.
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    let Some(panel): Option<Retained<NSPanel>> = with(|p| {
        unsafe {
            // Replace, do not extend: GPUI opens this window as a titled one, and a titled
            // window is drawn with the system's rounded corner radius. A borderless
            // non-activating panel is a square plate, which is the whole look.
            let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
            p.setStyleMask(style);
            p.setLevel(NSFloatingWindowLevel);
            p.setCollectionBehavior(
                NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::FullScreenAuxiliary
                    | NSWindowCollectionBehavior::Stationary,
            );
            // The last line at the window edge is the panel's own shadow, so it is turned off.
            p.setHasShadow(false);
            p.setOpaque(false);
            p.setBackgroundColor(Some(&NSColor::clearColor()));
            p.setBecomesKeyOnlyIfNeeded(true);
            p.setWorksWhenModal(false);
            p.setExcludedFromWindowsMenu(true);
            p.setReleasedWhenClosed(false);
            p.setHidesOnDeactivate(false);
            p.setMovable(false);
            p.setAcceptsMouseMovedEvents(true);

            // Patch the class so AppKit never asks this window to take focus. Mouse events are
            // unaffected: a view in a non-key window still receives them.
            let cls: &AnyClass = any(&*p).class();
            let cls_ptr = cls as *const AnyClass as *mut AnyClass;
            for name in [sel!(canBecomeKeyWindow), sel!(canBecomeMainWindow)] {
                let method = ffi::class_getInstanceMethod(cls_ptr, name);
                if !method.is_null() {
                    let types = ffi::method_getTypeEncoding(method);
                    let _ = ffi::class_replaceMethod(cls_ptr, name, imp_no_imp(), types);
                }
            }
        }
        unsafe { Retained::retain(p as *const NSPanel as *mut NSPanel).unwrap() }
    }) else {
        return;
    };

    // Native glass behind the plate, so the desktop stays visible through the panel.
    let glass = NSVisualEffectView::new(mtm);
    glass.setMaterial(NSVisualEffectMaterial::UnderWindowBackground);
    glass.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
    glass.setState(NSVisualEffectState::Active);
    glass.setAlphaValue(0.0);
    if let Some(content) = panel.contentView() {
        let bounds = content.bounds();
        glass.setFrame(bounds);
        glass.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        content.addSubview_positioned_relativeTo(&glass, NSWindowOrderingMode::Below, None);
    }
    GLASS.with(|c| *c.borrow_mut() = Some(glass));

    // The first click on a window that is not key is normally swallowed by AppKit: it would only
    // activate the window, and this panel never activates. `acceptsFirstMouse: YES` hands that
    // click to the view instead, which is what makes a background HUD's buttons work at all.
    if let Some(content) = panel.contentView() {
        patch_accepts_first_mouse(&content, 0);
    }

    PANEL.with(|c| *c.borrow_mut() = Some(panel));
}

unsafe extern "C-unwind" fn imp_yes(
    _this: *mut AnyObject,
    _sel: objc2::runtime::Sel,
    _event: *mut AnyObject,
) -> objc2::runtime::Bool {
    objc2::runtime::Bool::YES
}

fn imp_yes_imp() -> objc2::runtime::Imp {
    unsafe { std::mem::transmute::<_, objc2::runtime::Imp>(imp_yes as unsafe extern "C-unwind" fn(_, _, _) -> _) }
}

fn imp_no_imp() -> objc2::runtime::Imp {
    unsafe { std::mem::transmute::<_, objc2::runtime::Imp>(imp_no as unsafe extern "C-unwind" fn(_, _) -> _) }
}

/// Walk the panel's view tree and teach every class in it to accept the first mouse click.
///
/// It is applied per class (deduplicated by walking the same tree) because AppKit asks the
/// view under the cursor, and GPUI's tree has more than one.
fn patch_accepts_first_mouse(view: &objc2_app_kit::NSView, depth: usize) {
    if depth > 8 {
        return;
    }
    unsafe {
        let cls: &AnyClass = any(view).class();
        let cls_ptr = cls as *const AnyClass as *mut AnyClass;
        let name = sel!(acceptsFirstMouse:);
        let method = ffi::class_getInstanceMethod(cls_ptr, name);
        if method.is_null() {
            ffi::class_addMethod(cls_ptr, name, imp_yes_imp(), c"B@:@".as_ptr());
        } else {
            let types = ffi::method_getTypeEncoding(method);
            let _ = ffi::class_replaceMethod(cls_ptr, name, imp_yes_imp(), types);
        }
        for sub in view.subviews().iter() {
            patch_accepts_first_mouse(&sub, depth + 1);
        }
    }
}

/// Fade the glass. It is a native layer behind the plate, so it has to drop away faster than
/// the content for the idle panel to read as gone — hence `presence` squared, passed in.
pub fn set_glass(presence: f32) {
    let p = presence.clamp(0.0, 1.0);
    GLASS.with(|cell| {
        if let Some(glass) = cell.borrow().as_ref() {
            // 0.46 glass + 0.40 frost + 0.62 tint in the original; one alpha over a frosted
            // backing view carries the same weight.
            glass.setAlphaValue((0.62 * p) as f64);
        }
    });
}

/// The panel's bottom-left origin, in Cocoa points.
pub fn panel_origin() -> Option<(f32, f32)> {
    with(|p| {
        let frame = p.frame();
        (frame.origin.x as f32, frame.origin.y as f32)
    })
}

/// Move the panel to a bottom-left origin, in Cocoa points.
pub fn set_origin(x: f32, y: f32) {
    with(|p| {
        p.setFrameOrigin(NSPoint::new(x as f64, y as f64));
    });
}

/// The main screen's work area: the display carrying the menu bar.
pub fn primary_visible() -> Option<(f32, f32, f32, f32)> {
    let mtm = MainThreadMarker::new()?;
    let screens = NSScreen::screens(mtm);
    // screens[0] is the primary display, always; +mainScreen+ follows the key window.
    let first = screens.iter().next()?;
    let v = first.visibleFrame();
    if v.size.width <= 0.0 || v.size.height <= 0.0 {
        return None;
    }
    Some((
        v.origin.x as f32,
        v.origin.y as f32,
        v.size.width as f32,
        v.size.height as f32,
    ))
}

/// Park the panel top-right on the main screen, a margin off both edges.
pub fn place_top_right() {
    let area = primary_visible().unwrap_or((0.0, 0.0, 0.0, 0.0));
    let (ax, ay, aw, ah) = area;
    let (w, h) = (W, H);
    if aw <= 0.0 || ah <= 0.0 {
        return;
    }
    let x = ax + aw - w - MARGIN;
    let y = ay + ah - h - MARGIN;
    set_origin(x, y);
}

/// Show the panel without activating the app.
pub fn show() {
    with(|p| {
        p.orderFrontRegardless();
        p.displayIfNeeded();
    });
}

/// Force AppKit to re-evaluate this window's occlusion state, which is what makes the platform
/// layer rebuild a display link that was bound to a display which has since slept or been
/// disconnected.
///
/// Ordering out and back in is the only lever an app has here: the link is rebuilt in
/// `windowDidChangeOcclusionState:`, and AppKit posts that when visibility changes. It never
/// activates anything — `orderFrontRegardless` is the same call the panel boots with — and it is
/// only ever reached by the watchdog after several seconds without a frame, so a healthy panel
/// never flickers.
pub fn revive() {
    with(|p| {
        p.orderOut(None);
        p.orderFrontRegardless();
        p.displayIfNeeded();
    });
}
