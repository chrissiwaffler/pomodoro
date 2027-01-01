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
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_foundation::{MainThreadMarker, NSActivityOptions, NSProcessInfo, NSTimer};

use super::panel;

/// Frames drawn so far. One relaxed increment per frame is cheap enough to run unconditionally,
/// and it is the only thing the watchdog needs to tell "drawing" from "dead".
static FRAMES: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// When the last frame was drawn, for the on-demand stall probe a click runs.
    static LAST_BEAT: std::cell::Cell<Instant> = std::cell::Cell::new(Instant::now());
}

/// How long a gap between frames means "the frame source died" rather than "a slow frame".
const STALE_MS: u64 = 600;

/// Seconds between watchdog looks. A second is free and notices a stall while the user is still
/// wondering why the click did nothing.
const CHECK_S: f64 = 1.0;
/// How long the frame counter may stand still before the watchdog revives the window. Well past
/// a slow frame or a modal menu, so a healthy app never sees it.
const STALL_S: u64 = 2;
/// Looks to wait after a revive that did not help. A link that cannot be rebuilt must not blink
/// the panel on every stall, but it must not be given up on either: once a minute is a fair
/// reminder that the frame source is still gone, and it costs nothing when the revive works.
const RETRY_CHECKS: u64 = 60;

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
    LAST_BEAT.with(|c| c.set(Instant::now()));
}

/// Has no frame been drawn for long enough that the source has to be dead?
///
/// The frame loop beats about sixty times a second, so a third of a second of silence is not a
/// slow frame — it is a stopped one.
pub fn stale() -> bool {
    LAST_BEAT.with(|c| c.get().elapsed() > Duration::from_millis(STALE_MS))
}

/// A click is the best moment to ask whether the panel is still drawing: if it is not, the state
/// change the click just made would stay invisible until the next watchdog look. Reviving here
/// makes the panel answer immediately instead of a second later.
pub fn nudge_if_stalled() {
    if stale() {
        revive_and_log("click");
    }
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
        static LAST: RefCell<Stall> = const { RefCell::new(Stall::new()) };
    }

    let now = FRAMES.load(Ordering::Relaxed);
    let stalled = LAST.with(|cell| {
        let mut last = cell.borrow_mut();
        let (revive, next) = look(now, *last);
        *last = next;
        revive
    });

    if stalled {
        revive_and_log("idle");
    }
}

/// Revive the frame source and leave one line behind, because this is the kind of failure that is
/// invisible after the fact: the app looks healthy, and only the gap in the log shows it happened.
fn revive_and_log(reason: &str) {
    panel::revive();
    let line = format!(
        "{} revive ({reason}): no frame for over {} ms\n",
        crate::session::rfc3339_now(),
        STALE_MS
    );
    if let Ok(home) = std::env::var("HOME") {
        let path = format!("{home}/Library/Logs/Pomodoro.log");
        if let Some(dir) = std::path::Path::new(&path).parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            use std::io::Write;
            let _ = f.write_all(line.as_bytes());
        }
    }
}

/// What the watchdog remembers between looks: the frame count it last saw, how many looks in a
/// row found it unchanged, and how many looks are left before another revive is allowed.
#[derive(Copy, Clone, Debug)]
struct Stall {
    seen: u64,
    still: u64,
    cooldown: u64,
}

impl Stall {
    const fn new() -> Self {
        Stall {
            seen: 0,
            still: 0,
            cooldown: 0,
        }
    }
}

/// One look, as pure arithmetic: `(should revive, next state)`.
///
/// A moved counter is the whole point — it means the frame loop is alive, so the watchdog stays
/// out of the way and any backoff decays. A frozen counter counts looks until the stall is long
/// enough to act on, then arms the backoff so a link that cannot be rebuilt does not blink the
/// panel on every look.
fn look(now: u64, state: Stall) -> (bool, Stall) {
    let Stall {
        seen,
        still,
        cooldown,
    } = state;

    if now != seen {
        return (
            false,
            Stall {
                seen: now,
                still: 0,
                cooldown: cooldown.saturating_sub(1),
            },
        );
    }
    if cooldown > 0 {
        return (
            false,
            Stall {
                seen,
                still,
                cooldown: cooldown - 1,
            },
        );
    }

    let still = still + 1;
    let stale = still * CHECK_S as u64 >= STALL_S;
    (
        stale,
        Stall {
            seen,
            still: if stale { 0 } else { still },
            cooldown: if stale { RETRY_CHECKS } else { 0 },
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moving_frame_counter_never_triggers_a_revive() {
        let mut state = Stall::new();
        for now in 0..200 {
            let (revive, next) = look(now, state);
            assert!(!revive, "a live frame loop must never be revived");
            state = next;
        }
    }

    #[test]
    fn a_frozen_frame_counter_revives_only_once_the_stall_is_long_enough() {
        let mut state = Stall::new();
        // Prime it with a live frame, then freeze the counter.
        let (_, next) = look(500, state);
        state = next;

        let mut revives = 0;
        for look_no in 1..=(STALL_S / CHECK_S as u64) {
            let (revive, next) = look(500, state);
            state = next;
            if look_no * CHECK_S as u64 >= STALL_S {
                assert!(revive, "the stall is long enough, so it must act");
                revives += 1;
            } else {
                assert!(!revive, "too early: a slow frame is not a dead one");
            }
        }
        assert_eq!(revives, 1);
    }

    #[test]
    fn a_revive_that_does_not_help_backs_off_instead_of_blinking() {
        let mut state = Stall::new();
        let (_, next) = look(1, state);
        state = next;
        // Drive it to the first revive.
        loop {
            let (revive, next) = look(1, state);
            state = next;
            if revive {
                break;
            }
        }
        // Still frozen: the next looks must stay quiet while the backoff runs.
        for _ in 0..RETRY_CHECKS {
            let (revive, next) = look(1, state);
            state = next;
            assert!(!revive, "the backoff must suppress repeated revives");
        }
        // And once the backoff is spent, it tries again rather than giving up.
        let mut revived_again = false;
        for _ in 0..=(STALL_S / CHECK_S as u64) + 1 {
            let (revive, next) = look(1, state);
            state = next;
            revived_again |= revive;
        }
        assert!(revived_again, "a permanent stall must keep being retried");
    }

    #[test]
    fn frames_coming_back_clear_the_stall() {
        let mut state = Stall::new();
        let (_, next) = look(7, state);
        state = next;
        // Nearly stalled, then a frame arrives.
        for _ in 0..(STALL_S / CHECK_S as u64) - 1 {
            let (revive, next) = look(7, state);
            state = next;
            assert!(!revive);
        }
        let (revive, next) = look(8, state);
        assert!(!revive);
        assert_eq!(next.still, 0, "progress resets the stall count");
    }
}
