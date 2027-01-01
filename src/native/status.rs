//! The menu bar item: an `NSStatusItem` whose title is the remaining time.
//!
//! The shim is deliberately dumb — it holds no Rust state machine types and posts plain
//! integers that the frame loop polls once per frame.

use std::cell::RefCell;
use std::sync::atomic::{AtomicI64, Ordering};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{define_class, msg_send, sel, AllocAnyThread, MainThreadOnly, Message};
use objc2_app_kit::{
    NSColor, NSFont, NSFontWeightMedium, NSForegroundColorAttributeName, NSMenu, NSMenuItem,
    NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::{ns_string, MainThreadMarker, NSAttributedString, NSDictionary, NSString};

use super::{ACTION_BREAK, ACTION_PAUSE, ACTION_QUIT, ACTION_RESET};

/// The pending menu click, cleared by the read.
static PENDING: AtomicI64 = AtomicI64::new(0);

thread_local! {
    static ITEM: RefCell<Option<Retained<NSStatusItem>>> = const { RefCell::new(None) };
    static TARGET: RefCell<Option<Retained<MenuTarget>>> = const { RefCell::new(None) };
}

/// The object the menu items point at: one selector, distinguished by the sender's tag.
struct MenuTargetIvars;

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "PomodoroMenuTarget"]
    #[ivars = MenuTargetIvars]
    struct MenuTarget;

    impl MenuTarget {
        #[unsafe(method(pick:))]
        fn pick(&self, sender: &AnyObject) {
            let tag: i64 = unsafe { msg_send![sender, tag] };
            PENDING.store(tag, Ordering::SeqCst);
        }
    }
);

impl MenuTarget {
    fn new() -> Retained<Self> {
        let this = Self::alloc().set_ivars(MenuTargetIvars);
        unsafe { msg_send![super(this), init] }
    }
}

fn any<T: Message + ?Sized>(o: &T) -> &AnyObject {
    unsafe { &*(o as *const T as *const AnyObject) }
}

fn font() -> Retained<NSFont> {
    unsafe {
        NSFont::monospacedDigitSystemFontOfSize_weight(12.0, NSFontWeightMedium)
    }
}

/// "MM:SS" for a remaining second count, clamped at zero. Negative counts past zero as
/// "-M:SS": a finished interval keeps counting, so the bar says how long it is exceeded.
fn clock(seconds: i64) -> String {
    if seconds < 0 {
        let over = -seconds;
        format!("-{}:{:02}", over / 60, over % 60)
    } else {
        let left = seconds.max(0);
        format!("{}:{:02}", left / 60, left % 60)
    }
}

/// Build the attributed title: monochrome, and dimmed on the off beat of a blink.
fn title(text: &str, blink_on: bool) -> Retained<NSAttributedString> {
    let color = if blink_on {
        NSColor::labelColor()
    } else {
        NSColor::tertiaryLabelColor()
    };
    let font = font();
    let attrs: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::from_slices(
        &[
            unsafe { NSForegroundColorAttributeName },
            unsafe { objc2_app_kit::NSFontAttributeName },
        ],
        &[any(&*color), any(&*font)],
    );
    unsafe { NSAttributedString::new_with_attributes(&NSString::from_str(text), &attrs) }
}

fn render(text: &str, blink_on: bool) {
    ITEM.with(|cell| {
        if let Some(item) = cell.borrow().as_ref() {
            if let Some(button) = item.button(unsafe { MainThreadMarker::new_unchecked() }) {
                button.setAttributedTitle(&title(text, blink_on));
            }
        }
    });
}

/// Install the status item. Idempotent: a second call is a no-op.
pub fn install() -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    if ITEM.with(|c| c.borrow().is_some()) {
        return true;
    }
    let target = MenuTarget::new();
    TARGET.with(|c| *c.borrow_mut() = Some(target.clone()));

    let bar = NSStatusBar::systemStatusBar();
    let item = bar.statusItemWithLength(NSVariableStatusItemLength);
    let Some(button) = item.button(mtm) else {
        return false;
    };
    button.setToolTip(Some(ns_string!("Pomodoro")));
    button.setAttributedTitle(&title("0:00", true));

    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);
    for (label, tag, key) in [
        ("Pause / Resume", ACTION_PAUSE, ""),
        ("Start eye break", ACTION_BREAK, ""),
        ("Reset interval", ACTION_RESET, ""),
    ] {
        unsafe {
            let mi = NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(label),
                Some(sel!(pick:)),
                &NSString::from_str(key),
            );
            mi.setTag(tag as isize);
            mi.setTarget(Some(any(&*target)));
            menu.addItem(&mi);
        }
    }
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    unsafe {
        let quit = NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str("Quit Pomodoro"),
            Some(sel!(pick:)),
            &NSString::from_str("q"),
        );
        quit.setTag(ACTION_QUIT as isize);
        quit.setTarget(Some(any(&*target)));
        menu.addItem(&quit);
    }
    item.setMenu(Some(&menu));
    let _ = &button;
    ITEM.with(|c| *c.borrow_mut() = Some(item));
    true
}

/// Publish the countdown: `mode` picks the look, `seconds` is what is left.
///
/// `mode`: 0 working, 1 on a break, 2 the interval is over. A due break blinks between two
/// greys; while the interval is fresh it shows the owed-break word, and once it has been out
/// for a second the countdown keeps counting past zero instead, still blinking.
pub fn set_clock(mode: i32, seconds: i64, blink_on: bool) {
    let text = if mode == 2 {
        // The owed-break word while the interval is fresh; once it has been out for a
        // second the countdown keeps counting past zero instead, still blinking.
        if seconds < 0 {
            clock(seconds)
        } else {
            "BREAK".to_string()
        }
    } else {
        clock(seconds)
    };
    render(&text, if mode == 2 { blink_on } else { true });
}

/// Returns the pending action and clears it.
pub fn take_action() -> i32 {
    PENDING.swap(0, Ordering::SeqCst) as i32
}
