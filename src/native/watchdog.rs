//! Keeping the panel's frame source alive.
//!
//! The countdown, the pointer sample and the menu bar polling all run from the frame loop,
//! because `render` is the app's only per-frame hook. That makes a dead frame source worse than
//! a frozen picture: nothing moves, the panel ignores clicks, and a menu bar action is posted
//! but never drained — the app looks crashed while its run loop is perfectly healthy.
//!
//! macOS provides exactly that failure, and GPUI's own macOS backend documents it: a
//! `CADisplayLink` can stay bound to a display object that slept or was disconnected, report
//! itself unpaused and never fire again. AppKit only rebinds the link when the window's display
//! ID changes or its occlusion state is recalculated, so a panel that lives on a display which
//! sleeps can stop drawing for good. GPUI already rebuilds the link when AppKit reports an
//! occlusion change; what is missing is anything that *causes* one afterwards.
//!
//! So this module does two things, both on the main thread:
//!
//! * **Forbids App Nap** for the life of the process. A background, non-activating panel is
//!   exactly what App Nap throttles, and a timer that stops ticking is useless.
//! * **Watches the frame counter.** The frame loop beats it; a repeating `NSTimer` (which rides
//!   the run loop, not the display link) notices when it has stopped moving and re-orders the
//!   panel, which makes AppKit recalculate occlusion, which makes GPUI rebuild the link.
//!
//! The watchdog only ever acts on a stall of several seconds, so an ordinary pause — a modal
//! menu, a moment with no events — never triggers it.

use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_foundation::{MainThreadMarker, NSActivityOptions, NSProcessInfo, NSTimer};

use super::panel;

/// Frames drawn so far. One relaxed increment per frame is cheap enough to run unconditionally,
/// and it is the only thing the watchdog needs to tell "drawing" from "dead".
static FRAMES: AtomicU64 = AtomicU64::new(0);

/// Seconds between watchdog looks. Small enough to notice quickly, large enough to be free.
const CHECK_S: f64 = 3.0;
/// How long the frame counter may stand still before the watchdog revives the window. Well past
/// a slow frame or a modal menu, so a healthy app never sees it.
const STALL_S: u64 = 6;
/// Looks to wait after a revive that did not help. A link that cannot be rebuilt must not blink
/// the panel on every stall, but it must not be given up on either: once a minute is a fair
/// reminder that the frame source is still gone, and it costs nothing when the revive works.
const RETRY_CHECKS: u64 = 20;

thread_local! {
    /// The App Nap exemption. Held for the life of the process: letting it drop would let the
    /// system throttle the app again.
    static ACTIVITY: RefCell<Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>> =
        const { RefCell::new(None) };
    /// The repeating check timer, so it is not collected while the run loop owns it.
    static TIMER: RefCell<Option<Retained<NSTimer>>> = const { RefCell::new(None) };
}

/// Count one drawn frame. Called from the frame loop.
pub fn beat() {
    FRAMES.fetch_add(1, Ordering::Relaxed);
}

/// Ask the system not to nap this process, and start the frame watchdog. Idempotent.
pub fn install() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };

    ACTIVITY.with(|cell| {
        if cell.borrow().is_some() {
            return;
        }
        let info = NSProcessInfo::processInfo();
        // User initiated *allowing idle system sleep*: the countdown stays accurate and the
        // panel keeps drawing, but the machine is still allowed to sleep, which is what a timer
        // you are not looking at should permit.
        let token = info.beginActivityWithOptions_reason(
            NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
            objc2_foundation::ns_string!("pomodoro countdown and floating panel"),
        );
        *cell.borrow_mut() = Some(token);
    });

    let _ = mtm;
    TIMER.with(|cell| {
        if cell.borrow().is_some() {
            return;
        }

        let block = RcBlock::new(move |_timer: std::ptr::NonNull<NSTimer>| {
            check();
        });
        let timer = unsafe {
            NSTimer::scheduledTimerWithTimeInterval_repeats_block(CHECK_S, true, &block)
        };
        *cell.borrow_mut() = Some(timer);
    });
}

/// One watchdog look: has the frame loop moved since the last one?
fn check() {
    thread_local! {
        /// (frames seen, looks in a row without progress, looks left before the next revive).
        static LAST: RefCell<(u64, u64, u64)> = const { RefCell::new((0, 0, 0)) };
    }

    let now = FRAMES.load(Ordering::Relaxed);
    let stalled = LAST.with(|cell| {
        let mut last = cell.borrow_mut();
        let (seen, still, cooldown) = *last;
        // The counter moved: the frame loop is alive and the watchdog is not needed.
        if now != seen {
            *last = (now, 0, cooldown.saturating_sub(1));
            return false;
        }
        if cooldown > 0 {
            *last = (seen, still, cooldown - 1);
            return false;
        }
        let still = still + 1;
        *last = (seen, still, 0);
        still * (CHECK_S as u64) >= STALL_S
    });

    if stalled {
        LAST.with(|cell| {
            let mut last = cell.borrow_mut();
            last.1 = 0;
            last.2 = RETRY_CHECKS;
        });
        panel::revive();
    }
}
