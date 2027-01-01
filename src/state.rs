//! POMODORO's brain: the phase machine, the clock arithmetic and the drag geometry.
//!
//! Everything here is pure — no window, no disk, no clock. That is what lets the timer's
//! behaviour be tested without a GUI, and it is the same split the original has: the frame
//! loop (`app`) decides *when* a thing happens, this module decides *what* it means.

use crate::config::Config;

/// The panel, in points. Fixed: the plate hugs its content, so the size is part of the design.
pub const W: f32 = 244.0;
pub const H: f32 = 194.0;
/// The countdown bar. Shared by the layout and the painter so they cannot drift.
pub const BAR_W: f32 = 216.0;
pub const BAR_H: f32 = 10.0;

/// The resume click is the pause click with a room behind it and a little less pitch. Both
/// numbers stay small: the pair should read as one control in two moods, not two sounds.
/// Pitch is in cents and does not touch tempo, so the click keeps its snap.
pub const RESUME_PITCH_CENTS: f32 = -160.0;
/// Slower than the pause click, but well short of a drag: the sound sags a little, which is
/// what makes it read as settling down rather than as a different click.
pub const RESUME_TEMPO: f32 = 0.88;
pub const RESUME_WET: f32 = 0.28;

/// How much of a decorative animation clock burns per frame (~0.2 s at 60 fps).
pub const ANIM_STEP: f32 = 0.085;

/// Distance kept from the screen edges when the panel parks in a corner.
pub const MARGIN: f32 = 18.0;
/// How close a *released* corner has to be before it snaps, without a throw.
pub const SNAP: f32 = 72.0;
/// How far ahead a throw is extrapolated, in seconds of the release velocity.
pub const LOOKAHEAD: f32 = 0.22;
/// Release speed (points per second) below which a flick is just a nudge.
pub const THROW_MIN_SPEED: f32 = 520.0;
/// Seconds the glide into the corner takes.
pub const FLY_S: f32 = 0.13;
/// How visible the panel is when the pointer is somewhere else entirely.
pub const IDLE_PRESENCE: f32 = 0.34;

/// Where the cycle is.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Phase {
    /// Counting down a work interval.
    Work,
    /// The work interval is up: a break is owed.
    Due,
    /// Counting down an eye break.
    Break,
    /// The break is up and the panel is waiting: work does NOT start itself, so a break you
    /// never acknowledged cannot quietly turn into more work.
    BreakOver,
}

/// One input to the machine. The frame loop translates window, menu-bar and timer events
/// into these, so the transitions live in one place.
#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Frame,
    DragStart { x: f32, y: f32 },
    DragMove { x: f32, y: f32 },
    DragEnd,
    ToggleRun,
    StartBreak,
    EndBreak,
    Reset,
    /// Start the campaign at this index in `Config.campaigns`.
    Choose(u64),
    /// Drop the campaign and go back to the config's own cycle.
    DefaultMode,
    Quit,
}

/// The whole panel, as the frame loop keeps it.
#[derive(Clone)]
pub struct State {
    pub cfg: Config,
    pub phase: Phase,
    /// The campaign being tracked; "default" is the plain 30/5 cycle.
    pub campaign: String,
    /// Length of the current work interval, minutes (campaign overrides the default).
    pub work_min: u64,
    pub running: bool,
    /// Milliseconds left in the current interval.
    pub left_ms: u64,
    /// Milliseconds the current interval started with, for the progress bar.
    pub total_ms: u64,
    /// Milliseconds the finished interval has been out. A parked interval keeps counting
    /// past zero, so the menu bar can say how long the break or session is exceeded.
    pub over_ms: u64,
    /// Clock reading at the previous frame, milliseconds.
    pub last_ms: u64,
    /// Animation clock, seconds.
    pub t: f32,
    /// 0..1 glow that spikes when an interval ends.
    pub pulse: f32,
    /// Decorative countdown clocks: 1 at the trigger, decaying to 0 in `tick`. `num_press`
    /// answers a pause/resume tap, `num_swap` a new duration.
    pub num_press: f32,
    pub num_swap: f32,
    /// 1 normally, 0 when the system asks for reduced motion — the lifts collapse to rest.
    pub motion: f32,
    /// What the menu bar last showed, so it is only touched when it changes.
    pub menu_mode: i32,
    pub menu_secs: i64,
    /// Whether the menu bar title was last drawn on the bright half of the blink.
    pub menu_blink: bool,
    /// A config problem worth showing instead of pretending all is well.
    pub warning: String,
    /// Where sessions are appended.
    pub log_path: String,
    /// Real seconds in a config "minute". 60 normally; `POMODORO_SPEED=5` runs a
    /// 30-minute interval in 30 seconds, which is how the cycle is demonstrated.
    pub secs_per_min: u64,
    /// Window placement while a drag is in flight.
    pub dragging: bool,
    pub win_x: f32,
    pub win_y: f32,
    /// Work area of the main screen in Cocoa bottom-left points, captured at startup, so the
    /// drag can snap to its corners without touching the window handle mid-gesture.
    pub area_x: f32,
    pub area_y: f32,
    pub area_w: f32,
    pub area_h: f32,
    /// Pointer position at the previous drag frame, for the release velocity.
    pub ptr_x: f32,
    pub ptr_y: f32,
    /// Smoothed release velocity, points per second, bottom-up like the origin.
    pub vel_x: f32,
    pub vel_y: f32,
    /// Pointer is over the panel.
    pub hovered: bool,
    /// 0..1 visibility, eased between `IDLE_PRESENCE` and 1: the panel sits back when nobody
    /// is pointing at it.
    pub presence: f32,
    /// Last glass step pushed to the host, so a fade does not re-set glass every frame.
    pub glass_step: i32,
    /// A throw in flight: glide from -> to over FLY_S.
    pub flying: bool,
    pub fly_t: f32,
    pub fly_from_x: f32,
    pub fly_from_y: f32,
    pub fly_to_x: f32,
    pub fly_to_y: f32,
}

impl Default for State {
    fn default() -> Self {
        State {
            cfg: Config::default(),
            phase: Phase::Work,
            campaign: "default".to_string(),
            work_min: 30,
            running: true,
            left_ms: 1_800_000,
            total_ms: 1_800_000,
            over_ms: 0,
            last_ms: 0,
            t: 0.0,
            pulse: 0.0,
            num_press: 0.0,
            num_swap: 0.0,
            motion: 1.0,
            menu_mode: -1,
            menu_secs: -1,
            menu_blink: false,
            warning: String::new(),
            log_path: String::new(),
            secs_per_min: 60,
            dragging: false,
            win_x: 0.0,
            win_y: 0.0,
            area_x: 0.0,
            area_y: 0.0,
            area_w: 0.0,
            area_h: 0.0,
            ptr_x: 0.0,
            ptr_y: 0.0,
            vel_x: 0.0,
            vel_y: 0.0,
            hovered: false,
            presence: IDLE_PRESENCE,
            glass_step: -1,
            flying: false,
            fly_t: 0.0,
            fly_from_x: 0.0,
            fly_from_y: 0.0,
            fly_to_x: 0.0,
            fly_to_y: 0.0,
        }
    }
}

/// Uppercase, because a machine plate does not do lower case.
pub fn up(s: &str) -> String {
    s.to_ascii_uppercase()
}

/// m:ss from a millisecond remainder, rounded up so the first frame of an interval reads as
/// its full length and the last one reads 0:00.
pub fn mmss(ms: u64) -> String {
    let total = (ms + 999) / 1000;
    let m = total / 60;
    let s = total % 60;
    format!("{m}:{s:02}")
}

/// Real milliseconds for a config length.
pub fn interval_ms(minutes: u64, secs_per_min: u64) -> u64 {
    minutes * secs_per_min * 1000
}

/// 0..1 through the current interval.
pub fn progress(s: &State) -> f32 {
    if s.total_ms == 0 {
        return 0.0;
    }
    let done = s.total_ms.saturating_sub(s.left_ms);
    let p = done as f32 / s.total_ms as f32;
    p.clamp(0.0, 1.0)
}

/// The phase's ink, in grayscale only: white to work, grey on a break, full white when due.
pub fn ink_rgb(s: &State) -> (u8, u8, u8) {
    match s.phase {
        Phase::Work => (236, 236, 236),
        Phase::Break => (170, 170, 170),
        Phase::Due => (250, 250, 250),
        Phase::BreakOver => (250, 250, 250),
    }
}

/// A refused config file, described in one line for the panel.
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigError {
    pub what: String,
}

/// The four "parked" origins of a `w` x `h` panel inside a work area, in Cocoa bottom-left
/// points: top-left, top-right, bottom-left, bottom-right.
pub fn corners(area: (f32, f32, f32, f32), w: f32, h: f32) -> [(f32, f32); 4] {
    let (ax, ay, aw, ah) = area;
    let xl = ax + MARGIN;
    let xr = ax + aw - w - MARGIN;
    let yb = ay + MARGIN;
    let yt = ay + ah - h - MARGIN;
    [(xl, yt), (xr, yt), (xl, yb), (xr, yb)]
}

/// Nearest corner to a point, with its squared distance.
fn nearest_corner(px: f32, py: f32, spots: [(f32, f32); 4]) -> ((f32, f32), f32) {
    let mut best = spots[0];
    let mut best_d = 1.0e18_f32;
    for spot in spots {
        let dx = px - spot.0;
        let dy = py - spot.1;
        let d = dx * dx + dy * dy;
        if d <= best_d {
            best_d = d;
            best = spot;
        }
    }
    (best, best_d)
}

/// Where a release should park the panel. Dragging itself is free; this only runs when the
/// pointer lets go, so a small pull away from a corner is never fought.
///
/// A release counts as a throw when the *extrapolated* origin (release velocity times
/// `LOOKAHEAD`) lands near a corner, which is what makes a fast flick across the screen park
/// the panel in that corner. A slow release near a corner still snaps, but only within `SNAP`.
pub fn throw_target(
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    area: (f32, f32, f32, f32),
    w: f32,
    h: f32,
) -> Option<(f32, f32)> {
    let spots = corners(area, w, h);
    let (_, rest_d) = nearest_corner(x, y, spots);
    if rest_d <= SNAP * SNAP {
        let (c, _) = nearest_corner(x, y, spots);
        return Some(c);
    }
    // A throw is about direction, not distance: a flick across the screen would have to
    // extrapolate for a second to physically reach the corner. So pick the corner the
    // extrapolated point is closest to, and commit when the release is fast AND actually
    // heading that way (dot product of velocity with the corner direction).
    let px = x + vx * LOOKAHEAD;
    let py = y + vy * LOOKAHEAD;
    let (c, _) = nearest_corner(px, py, spots);
    let speed = vx.hypot(vy);
    let toward = (c.0 - x) * vx + (c.1 - y) * vy;
    if speed >= THROW_MIN_SPEED && toward > 0.0 {
        return Some(c);
    }
    None
}

/// Is the pointer inside a panel whose bottom-left origin is (ox, oy)?
pub fn pointer_inside(mx: f32, my: f32, ox: f32, oy: f32, w: f32, h: f32) -> bool {
    mx >= ox && mx <= ox + w && my >= oy && my <= oy + h
}

/// The scene-space (window-relative) pointer that [`drag_step`] expects, from the pointer and the
/// panel's origin in Cocoa screen points.
///
/// This is the inverse of what `drag_step` undoes, and it has to stay that way: that function
/// rebuilds the pointer as `origin + scene_x` across and `origin_y - scene_y` up, so the two
/// coordinates here are `pointer - origin` and `origin - pointer`. Passing a y measured down from
/// the window's top edge instead made every first drag frame report a jump of a whole panel
/// height, which is exactly the "it leaps down when I click it" bug.
pub fn scene_from_screen(origin_x: f32, origin_y: f32, px: f32, py: f32) -> (f32, f32) {
    (px - origin_x, origin_y - py)
}

/// One drag frame in screen space.
///
/// Drag events carry window-relative coordinates, and the coordinate frame travels with the
/// window, so the raw delta collapses to zero the moment the window catches up (the panel then
/// springs back — the "resistance"). Screen space is invariant: `origin + x` and `origin - y`
/// (the y axis flips, the scene runs down and the origin runs up) reconstruct where the pointer
/// actually is. Returns the new origin plus the pointer's new screen position and the frame's
/// travel.
pub fn drag_step(
    origin_x: f32,
    origin_y: f32,
    scene_x: f32,
    scene_y: f32,
    ptr_x: f32,
    ptr_y: f32,
) -> (f32, f32, f32, f32, f32, f32) {
    let sx = origin_x + scene_x;
    let sy = origin_y - scene_y;
    let mx = sx - ptr_x;
    let my = sy - ptr_y;
    (origin_x + mx, origin_y + my, sx, sy, mx, my)
}

/// Ease-out over the glide: fast off the release, settling into the corner.
pub fn ease_out(t: f32) -> f32 {
    let u = t.clamp(0.0, 1.0);
    let inv = 1.0 - u;
    1.0 - inv * inv * inv
}

/// One frame of a decorative clock: linear, and never negative.
pub fn decay_anim(v: f32) -> f32 {
    (v - ANIM_STEP).max(0.0)
}

/// How the countdown presents mid-animation, as (scale, ink). `press` answers a pause/resume
/// tap: a small dip that reads as the number taking the press. `swap` is a new duration:
/// slightly small and dim, growing and brightening into place. `motion` is 1 normally and 0
/// when the system asks for reduced motion, which flattens both to rest.
pub fn countdown_fx(press: f32, swap: f32, motion: f32) -> (f32, f32) {
    // Squared, so the strongest moment is the tap itself and what follows is a short tail.
    let p = press * press * motion;
    let q = swap * swap * motion;
    let scale = (1.0 - 0.035 * p) * (0.94 + 0.06 * (1.0 - q));
    let ink = (1.0 - 0.16 * p) * (0.45 + 0.55 * (1.0 - q));
    (scale, ink)
}

/// The default campaign is the config's own work length, named "default".
pub fn default_campaign(cfg: &Config) -> crate::config::Campaign {
    crate::config::Campaign {
        name: "default".to_string(),
        minutes: cfg.work_min,
        from_file: false,
    }
}

/// Start a work interval afresh: `minutes` long, running, from a full bar.
pub fn begin_work(s: &mut State, minutes: u64) {
    s.phase = Phase::Work;
    s.work_min = minutes;
    s.total_ms = interval_ms(minutes, s.secs_per_min);
    s.left_ms = s.total_ms;
    s.over_ms = 0;
    s.running = true;
    s.pulse = 1.0;
    // Every new duration arrives through here, so the countdown's arrival animation only needs
    // one trigger rather than one per caller.
    s.num_swap = 1.0;
}

/// Leave any campaign and restart the config's own work interval.
pub fn choose_default(s: &mut State) {
    let minutes = s.cfg.work_min;
    s.campaign = "default".to_string();
    begin_work(s, minutes);
}

/// Start the eye break.
pub fn begin_break(s: &mut State) {
    s.phase = Phase::Break;
    s.total_ms = interval_ms(s.cfg.break_min, s.secs_per_min);
    s.left_ms = s.total_ms;
    s.over_ms = 0;
    s.running = true;
    s.pulse = 1.0;
    s.num_swap = 1.0;
}

/// An interval reached zero. It stops advancing itself: both a finished work interval and a
/// finished break park waiting for a click, so time passing can never resume work on its own.
/// Returns true only for the call that landed it, so the caller alerts exactly once — and the
/// interval is always stopped, because a zero-length interval left running would land again on
/// every frame and replay the sound. The countdown itself does not freeze here: `over_ms`
/// keeps counting past zero while parked, which is how the menu bar shows how long the
/// break or session is already exceeded.
pub fn land_interval(s: &mut State) -> bool {
    let landed = match s.phase {
        Phase::Work => {
            s.phase = Phase::Due;
            true
        }
        Phase::Break => {
            s.phase = Phase::BreakOver;
            true
        }
        // Already parked: nothing was counting.
        Phase::Due => false,
        Phase::BreakOver => false,
    };
    if landed {
        s.left_ms = 0;
        s.over_ms = 0;
        s.pulse = 1.0;
        s.num_swap = 1.0;
    }
    s.running = false;
    landed
}

/// True while an interval is up and only a click moves the panel on.
pub fn waiting_on_click(s: &State) -> bool {
    matches!(s.phase, Phase::Due | Phase::BreakOver)
}

/// Whole seconds the menu bar countdown should show: what is left while an interval runs,
/// and how long the finished interval is already exceeded — negative while parked, so the
/// countdown keeps counting past zero instead of freezing at 0:00.
pub fn clock_secs(s: &State) -> i64 {
    if waiting_on_click(s) {
        let over = s.over_ms / 1000;
        -(over as i64)
    } else {
        let secs = s.left_ms / 1000;
        secs as i64
    }
}

/// The big number the plate shows. While an interval runs it is the countdown, `m:ss` rounded
/// up so the first frame reads as the full length; once the interval has landed and is waiting
/// on a click it is the overtime, `+m:ss`, counting **up** so the plate never freezes at 0:00
/// while the menu bar is still counting. Overtime floors to whole seconds — the debt is what is
/// already gone, so `+0:00` on the landing frame and `+0:01` only after a full second passed —
/// which also keeps the plate and the menu bar saying the same number.
pub fn clock_text(s: &State) -> String {
    if waiting_on_click(s) {
        let over = s.over_ms / 1000;
        format!("+{}:{:02}", over / 60, over % 60)
    } else {
        mmss(s.left_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        Config::default()
    }

    #[test]
    fn the_countdown_rounds_up_so_an_interval_opens_at_its_full_length() {
        assert_eq!(mmss(30 * 60_000), "30:00");
        assert_eq!(mmss(29 * 60_000), "29:00");
        assert_eq!(mmss(61_000), "1:01");
        assert_eq!(mmss(1_000), "0:01");
        assert_eq!(mmss(0), "0:00");
    }

    #[test]
    fn interval_lengths_follow_the_speed_knob() {
        assert_eq!(interval_ms(30, 1), 30_000);
        assert_eq!(interval_ms(5, 60), 300_000);
    }

    #[test]
    fn progress_runs_from_nothing_done_to_all_done() {
        let mut s = State {
            cfg: cfg(),
            work_min: 30,
            secs_per_min: 1,
            left_ms: 30_000,
            total_ms: 30_000,
            ..State::default()
        };
        assert_eq!(progress(&s), 0.0);
        s.left_ms = 15_000;
        let p = progress(&s);
        assert!(p > 0.49 && p < 0.51);
    }

    #[test]
    fn starting_a_break_switches_the_phase_and_loads_the_break_length() {
        let mut s = State {
            cfg: cfg(),
            work_min: 30,
            secs_per_min: 1,
            total_ms: 30_000,
            left_ms: 0,
            ..State::default()
        };
        begin_break(&mut s);
        assert_eq!(s.phase, Phase::Break);
        assert_eq!(s.total_ms, 5_000);
        assert_eq!(s.left_ms, 5_000);
        assert!(s.running);
        begin_work(&mut s, 45);
        assert_eq!(s.phase, Phase::Work);
        assert_eq!(s.work_min, 45);
        assert_eq!(s.total_ms, 45_000);
        assert_eq!(s.left_ms, 45_000);
    }

    #[test]
    fn leaving_a_campaign_returns_to_the_configs_own_cycle() {
        let mut s = State {
            cfg: cfg(),
            work_min: 90,
            secs_per_min: 1,
            campaign: "deep".to_string(),
            total_ms: 90_000,
            left_ms: 40_000,
            ..State::default()
        };
        choose_default(&mut s);
        assert_eq!(s.campaign, "default");
        assert_eq!(s.work_min, 30);
        assert_eq!(s.total_ms, 30_000);
        assert_eq!(s.left_ms, 30_000);
        assert_eq!(s.phase, Phase::Work);
        assert!(s.running);
    }

    #[test]
    fn the_four_parked_origins_sit_a_margin_inside_the_work_area() {
        let area = (0.0, 0.0, 1728.0, 1092.0);
        let c = corners(area, 244.0, 194.0);
        assert_eq!(c[0], (18.0, 880.0)); // top-left
        assert_eq!(c[1], (1466.0, 880.0)); // top-right
        assert_eq!(c[2], (18.0, 18.0)); // bottom-left
        assert_eq!(c[3], (1466.0, 18.0)); // bottom-right
    }

    #[test]
    fn a_slow_release_near_a_corner_snaps_and_the_middle_never_does() {
        let area = (0.0, 0.0, 1728.0, 1092.0);
        let br = throw_target(1430.0, 40.0, 0.0, 0.0, area, 244.0, 194.0);
        assert_eq!(br, Some((1466.0, 18.0)));
        assert_eq!(throw_target(700.0, 500.0, 0.0, 0.0, area, 244.0, 194.0), None);
    }

    #[test]
    fn a_throw_extrapolates_into_the_corner_it_is_heading_for() {
        let area = (0.0, 0.0, 1728.0, 1092.0);
        // Middle of the screen, flicked hard down and right: lands bottom-right even though
        // the release point is nowhere near a corner.
        assert_eq!(
            throw_target(900.0, 500.0, 900.0, -900.0, area, 244.0, 194.0),
            Some((1466.0, 18.0))
        );
        // A gentle drift in open space must not teleport it anywhere.
        assert_eq!(throw_target(900.0, 500.0, 60.0, -60.0, area, 244.0, 194.0), None);
    }

    #[test]
    fn the_glide_eases_out_and_lands_exactly() {
        assert_eq!(ease_out(0.0), 0.0);
        assert_eq!(ease_out(1.0), 1.0);
        let mid = ease_out(0.5);
        assert!(mid > 0.5 && mid < 1.0);
    }

    #[test]
    fn a_drag_step_follows_the_pointer_one_to_one_and_does_not_rubber_band() {
        // Grab at window (120,60) of a panel at (1466,872): pointer sits at 1586,812.
        let (nx, ny, sx, sy, mx, my) = drag_step(1466.0, 872.0, 120.0, 60.0, 1586.0, 812.0);
        assert_eq!((mx, my, nx, ny, sx, sy), (0.0, 0.0, 1466.0, 872.0, 1586.0, 812.0));

        // The pointer moves +20 right: the panel follows by exactly 20.
        let (nx2, _, sx2, _, mx2, _) = drag_step(1466.0, 872.0, 140.0, 60.0, 1586.0, 812.0);
        assert_eq!((mx2, nx2, sx2), (20.0, 1486.0, 1606.0));

        // Now the window has caught up, so the scene coordinate shrinks back to 120 while the
        // pointer has not moved. The step must be zero — this is the case that used to yank the
        // panel back to where it started.
        let (nx3, ny3, _, _, mx3, my3) = drag_step(1486.0, 872.0, 120.0, 60.0, 1606.0, 812.0);
        assert_eq!((mx3, my3, nx3, ny3), (0.0, 0.0, 1486.0, 872.0));
    }

    #[test]
    fn hover_is_decided_by_the_pointer_being_inside_the_panel_rect() {
        // Panel parked at 1466,51 (Cocoa origin), 244 x 194.
        assert!(pointer_inside(1580.0, 140.0, 1466.0, 51.0, 244.0, 194.0));
        assert!(pointer_inside(1466.0, 51.0, 1466.0, 51.0, 244.0, 194.0)); // corner
        assert!(pointer_inside(1710.0, 245.0, 1466.0, 51.0, 244.0, 194.0)); // opposite corner
        assert!(!pointer_inside(1400.0, 140.0, 1466.0, 51.0, 244.0, 194.0)); // left of it
        assert!(!pointer_inside(1580.0, 300.0, 1466.0, 51.0, 244.0, 194.0)); // above it
    }

    #[test]
    fn a_click_that_does_not_move_moves_the_panel_by_nothing() {
        // The bug this pins: the scene point was measured down from the panel's top edge instead
        // of up from its origin, so the very first frame of every press reported a travel of one
        // panel height — clicking the panel made it leap down the screen.
        let (ox, oy) = (1466.0, 872.0);
        let (px, py) = (1580.0, 900.0); // a point inside the panel
        let (sx, sy) = scene_from_screen(ox, oy, px, py);
        let (nx, ny, back_x, back_y, mx, my) = drag_step(ox, oy, sx, sy, px, py);
        assert_eq!((mx, my), (0.0, 0.0), "a press alone must not move the panel");
        assert_eq!((nx, ny), (ox, oy));
        // It is the inverse of drag_step: the pointer comes back exactly.
        assert_eq!((back_x, back_y), (px, py));
    }

    #[test]
    fn a_press_then_a_move_then_the_window_catching_up_is_one_to_one() {
        let (ox, oy) = (1466.0, 872.0);
        let (p0x, p0y) = (1580.0, 900.0);

        // Frame 1, the press.
        let (sx, sy) = scene_from_screen(ox, oy, p0x, p0y);
        assert_eq!(drag_step(ox, oy, sx, sy, p0x, p0y).4, 0.0);
        assert_eq!(drag_step(ox, oy, sx, sy, p0x, p0y).5, 0.0);

        // Frame 2, the pointer has moved +20 right and +15 up while the window has not.
        let (p1x, p1y) = (p0x + 20.0, p0y + 15.0);
        let (sx1, sy1) = scene_from_screen(ox, oy, p1x, p1y);
        let (nx, ny, _, _, mx, my) = drag_step(ox, oy, sx1, sy1, p0x, p0y);
        assert_eq!((mx, my), (20.0, 15.0), "the panel follows the pointer exactly");
        assert_eq!((nx, ny), (ox + 20.0, oy + 15.0));

        // Frame 3, the window has caught up, so the scene point shrinks back while the pointer
        // has not moved: the step must be zero rather than rubber-banding the panel.
        let (sx2, sy2) = scene_from_screen(nx, ny, p1x, p1y);
        let (_, _, _, _, mx2, my2) = drag_step(nx, ny, sx2, sy2, p1x, p1y);
        assert_eq!((mx2, my2), (0.0, 0.0));
    }

    #[test]
    fn the_countdown_is_at_rest_when_neither_clock_is_running() {
        let (scale, ink) = countdown_fx(0.0, 0.0, 1.0);
        assert!((scale - 1.0).abs() < 0.0001);
        assert!((ink - 1.0).abs() < 0.0001);
    }

    #[test]
    fn a_press_dips_the_countdown_without_resizing_the_panel() {
        let (scale, ink) = countdown_fx(1.0, 0.0, 1.0);
        // Subtle on purpose: a dip big enough to notice is still under 5% of the type size, so
        // the presentation scale can never reach a neighbouring row.
        assert!(scale < 1.0);
        assert!(scale > 0.95);
        assert!(ink < 1.0);
        assert!(ink > 0.8);
    }

    #[test]
    fn a_new_duration_starts_small_and_dim_then_settles() {
        let (s0, i0) = countdown_fx(0.0, 1.0, 1.0);
        let (s1, i1) = countdown_fx(0.0, 0.5, 1.0);
        let (s2, i2) = countdown_fx(0.0, 0.0, 1.0);
        assert!(s0 < s1 && s1 < s2);
        assert!(i0 < i1 && i1 < i2);
        assert!(s0 > 0.9);
    }

    #[test]
    fn reduced_motion_flattens_both_animations_to_rest() {
        for (press, swap) in [(1.0, 0.0), (0.0, 1.0)] {
            let (scale, ink) = countdown_fx(press, swap, 0.0);
            assert!((scale - 1.0).abs() < 0.0001);
            assert!((ink - 1.0).abs() < 0.0001);
        }
    }

    #[test]
    fn an_animation_clock_decays_to_zero_and_never_goes_negative() {
        let mut v = 1.0_f32;
        for _ in 0..40 {
            v = decay_anim(v);
            assert!(v >= 0.0);
        }
        assert_eq!(v, 0.0);
        // A settle takes a handful of frames, not a blink and not a second.
        assert!(decay_anim(1.0) < 1.0);
        assert_eq!(decay_anim(0.0), 0.0);
    }

    #[test]
    fn a_finished_break_waits_for_a_click_instead_of_starting_work() {
        let mut s = State {
            cfg: cfg(),
            ..State::default()
        };
        begin_break(&mut s);
        assert!(s.running);
        assert_eq!(s.phase, Phase::Break);
        // The break runs out.
        assert!(land_interval(&mut s));
        // The whole point: it does NOT become work on its own.
        assert_ne!(s.phase, Phase::Work);
        assert_eq!(s.phase, Phase::BreakOver);
        assert!(!s.running);
        assert_eq!(s.left_ms, 0);
        // And it stops there rather than landing again on the next frame.
        assert!(!land_interval(&mut s));
        assert_eq!(s.phase, Phase::BreakOver);
    }

    #[test]
    fn a_finished_work_interval_waits_for_a_click_too() {
        let mut s = State {
            cfg: cfg(),
            ..State::default()
        };
        assert!(land_interval(&mut s));
        assert_eq!(s.phase, Phase::Due);
        assert!(!s.running);
        assert!(!land_interval(&mut s));
    }

    #[test]
    fn only_the_parked_phases_wait_on_a_click() {
        let mut s = State {
            cfg: cfg(),
            ..State::default()
        };
        assert!(!waiting_on_click(&s)); // Work
        begin_break(&mut s);
        assert!(!waiting_on_click(&s)); // Break
        land_interval(&mut s);
        assert!(waiting_on_click(&s)); // BreakOver
        begin_work(&mut s, 30);
        land_interval(&mut s);
        assert!(waiting_on_click(&s)); // Due
    }

    #[test]
    fn ending_a_finished_break_starts_work_on_the_click_not_before() {
        let mut s = State {
            cfg: cfg(),
            ..State::default()
        };
        begin_break(&mut s);
        land_interval(&mut s);
        // Clicking BACK TO WORK is begin_work, the same call the handler makes.
        begin_work(&mut s, 30);
        assert_eq!(s.phase, Phase::Work);
        assert!(s.running);
        assert_eq!(s.left_ms, s.total_ms);
    }

    #[test]
    fn the_resume_click_sits_lower_and_wetter_than_the_pause_click() {
        // Lower, not higher: the pair is meant to read as the same click settling down.
        assert!(RESUME_PITCH_CENTS < 0.0);
        // A few semitones at most — past that it stops being the same sound.
        assert!(RESUME_PITCH_CENTS > -500.0);
        assert!((0.0..=1.0).contains(&RESUME_WET));
        assert!(RESUME_WET > 0.0);
        // Slower than the pause click, but nowhere near a drag.
        assert!(RESUME_TEMPO < 1.0);
        assert!(RESUME_TEMPO > 0.7);
    }

    #[test]
    fn a_parked_interval_keeps_counting_past_zero_in_the_menu_bar_clock() {
        let mut s = State {
            cfg: cfg(),
            ..State::default()
        };
        begin_break(&mut s);
        land_interval(&mut s);
        assert_eq!(s.phase, Phase::BreakOver);
        // Freshly landed: nothing exceeded yet, and the clock says so.
        assert_eq!(clock_secs(&s), 0);
        s.over_ms = 65_000;
        assert_eq!(clock_secs(&s), -65);
        s.over_ms = 125_000;
        assert_eq!(clock_secs(&s), -125);
        // The same while a finished work interval waits for its break click.
        begin_work(&mut s, 30);
        land_interval(&mut s);
        assert_eq!(s.phase, Phase::Due);
        s.over_ms = 1_500;
        assert_eq!(clock_secs(&s), -1);
        // Starting anything clears the debt: a new interval counts down again.
        begin_work(&mut s, 30);
        s.left_ms = 30_000;
        assert_eq!(clock_secs(&s), 30);
    }

    #[test]
    fn the_plate_says_how_long_the_interval_is_exceeded_and_counts_it_up() {
        let mut s = State {
            cfg: cfg(),
            ..State::default()
        };
        begin_break(&mut s);
        assert_eq!(clock_text(&s), "5:00"); // still counting down, unchanged
        land_interval(&mut s);
        assert_eq!(s.phase, Phase::BreakOver);
        // The landing frame owes nothing yet, and says so with a plus: the number is overtime
        // now, and it never reads as a countdown that stopped.
        assert_eq!(clock_text(&s), "+0:00");
        // Whole seconds elapsed: a debt clock does not round the first instant up to +0:01.
        s.over_ms = 999;
        assert_eq!(clock_text(&s), "+0:00");
        s.over_ms = 1_000;
        assert_eq!(clock_text(&s), "+0:01");
        s.over_ms = 65_000;
        assert_eq!(clock_text(&s), "+1:05");
        // Past an hour it keeps counting in minutes; the menu bar does the same, so the two
        // readings never disagree.
        s.over_ms = 3_723_000;
        assert_eq!(clock_text(&s), "+62:03");
        // A finished work interval parked on its break click counts up the same way.
        begin_work(&mut s, 30);
        land_interval(&mut s);
        assert_eq!(s.phase, Phase::Due);
        assert_eq!(clock_text(&s), "+0:00");
        s.over_ms = 12_000;
        assert_eq!(clock_text(&s), "+0:12");
        // Starting anything clears the debt and the plate counts down again.
        begin_work(&mut s, 30);
        assert_eq!(clock_text(&s), "30:00");
        s.running = false;
        s.left_ms = 1_799_500;
        assert_eq!(clock_text(&s), "30:00"); // a paused interval is not overtime
    }

    #[test]
    fn the_plate_and_the_menu_bar_never_disagree_about_overtime() {
        let mut s = State {
            cfg: cfg(),
            ..State::default()
        };
        begin_work(&mut s, 30);
        land_interval(&mut s);
        for over in [0_u64, 999, 1_000, 59_999, 60_000, 3_599_000, 3_600_000] {
            s.over_ms = over;
            // The menu bar shows the same debt as a negative count; the plate shows it as +m:ss.
            let secs = clock_secs(&s);
            assert!(secs <= 0);
            assert_eq!(clock_text(&s), format!("+{}:{:02}", (-secs) / 60, (-secs) % 60));
        }
    }
}
