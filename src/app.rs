//! The frame loop and the bootstrap: one window, one timer, sixteen milliseconds at a time.
//!
//! Timer accuracy comes from wall-clock deltas, not frame counting, so a late frame or a
//! throttled Space never stretches an interval.

use std::time::Instant;

use gpui::{
    px, size, App, AppContext, Bounds, Context, TaskExt, WindowBounds, WindowKind, WindowOptions,
};

use crate::config;
use crate::native;
use crate::session;
use crate::state::{
    self, decay_anim, default_campaign, drag_step, ease_out, interval_ms, pointer_inside,
    throw_target, Phase, State, FLY_S, H, IDLE_PRESENCE, W,
};
use crate::ui::{Control, Panel};

/// Open the panel, wire the menu bar and run the loop until the user quits.
pub fn run() {
    let cfg_path = config::config_path();
    let (cfg, warning) = config::load_config(&cfg_path);
    let log_path = config::session_log_path();
    let speed = config::speed_env();
    let first = default_campaign(&cfg);

    let motion = if native::reduce_motion() { 0.0 } else { 1.0 };
    let st = State {
        cfg,
        campaign: first.name,
        work_min: first.minutes,
        left_ms: interval_ms(first.minutes, speed),
        total_ms: interval_ms(first.minutes, speed),
        log_path,
        warning,
        secs_per_min: speed,
        // Asked once: the setting changes at most while the app is not looking, and a restart
        // is a fair price for the panel to pick it up.
        motion,
        ..State::default()
    };

    gpui_platform::application().run(move |cx: &mut App| {
        let state = st.clone();
        let options = WindowOptions {
            // Headerless, transparent, never the key window: the panel is an ornament, not an
            // application surface. It is opened hidden so it can be dressed and parked before
            // anyone sees it — a window that appears at 0,0 and then jumps reads as a bug.
            titlebar: None,
            focus: false,
            show: false,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: gpui::WindowBackgroundAppearance::Transparent,
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: gpui::point(px(0.0), px(0.0)),
                size: size(px(W), px(H)),
            })),
            ..WindowOptions::default()
        };
        cx.open_window(options, move |_window, cx| cx.new(|_| Panel::new(state)))
            .detach_and_log_err(cx);
    });
}

/// One frame: advance the clock, fire a phase change, follow a drag, publish the menu bar.
///
/// This runs from the panel's `render`, which is the app's only per-frame hook; the extra
/// `on_next_frame` in `Panel::render` is what asks for the frame after this one.
pub fn tick(panel: &mut Panel, cx: &mut Context<Panel>) {
    let now = Instant::now();

    // The window exists by now, so this is the one place that can dress and park it. Doing it
    // here rather than in a spawned task keeps the ordering with the first frame obvious.
    if !panel.booted {
        panel.booted = true;
        native::install();
        native::polish();
        native::place_top_right();
        native::show();
        // A non-activating panel is exactly what App Nap throttles, and the countdown, the
        // hover sample and the menu polling all ride the frame loop. Keep the process awake
        // and give the frame source a watchdog.
        native::keep_awake();
        // The work area the drag snaps to, captured once: the window handle is then only read
        // for the live origin.
        if let Some((x, y, w, h)) = native::primary_visible() {
            panel.state.area_x = x;
            panel.state.area_y = y;
            panel.state.area_w = w;
            panel.state.area_h = h;
        }
    }

    // One beat per frame: the watchdog's only evidence that the frame source is alive.
    native::beat();

    let facts = Facts {
        pointer: native::mouse_location(),
        origin: native::panel_origin(),
        pressed: native::mouse_pressed(),
    };
    step(panel, &facts, now, cx);
}

/// What the loop learns about the pointer and the window each frame.
struct Facts {
    /// The pointer in Cocoa points (bottom-left origin).
    pointer: Option<(f32, f32)>,
    /// The panel's Cocoa origin.
    origin: Option<(f32, f32)>,
    /// Whether a mouse button is down anywhere.
    pressed: bool,
}

fn step(panel: &mut Panel, facts: &Facts, now: Instant, cx: &mut Context<Panel>) {
    let dt_ms: u64 = match panel.last_frame {
        Some(prev) => now.duration_since(prev).as_millis() as u64,
        None => 0,
    };
    panel.last_frame = Some(now);

    // A press on the plate (not on a button) starts a window drag.
    if panel.begin_drag {
        panel.begin_drag = false;
        panel.drag_moved = false;
        let s = &mut panel.state;
        s.dragging = true;
        s.flying = false;
        s.vel_x = 0.0;
        s.vel_y = 0.0;
        // Anchor the drag on the pointer's true screen position. Zero is not a valid anchor
        // (it is inside every screen's work area), so it doubles as "not set yet".
        s.ptr_x = 0.0;
        s.ptr_y = 0.0;
    }

    let s = &mut panel.state;

    // Decorative clocks, stepped by a fixed amount per frame, so an animation always finishes
    // even if no further click arrives.
    s.t += 0.016;
    if s.pulse > 0.0 {
        s.pulse = (s.pulse - 0.012).max(0.0);
    }
    s.num_press = decay_anim(s.num_press);
    s.num_swap = decay_anim(s.num_swap);

    // Hover is sampled, not listened for: a no-key panel is not guaranteed motion events, so
    // each frame asks AppKit where the pointer is and tests it against the panel rect.
    if let (Some(at), Some(origin)) = (facts.pointer, facts.origin) {
        s.hovered = pointer_inside(at.0, at.1, origin.0, origin.1, W, H);
    }

    // Presence: 1 while the pointer is on the panel, idle otherwise, eased so the panel
    // breathes back instead of snapping.
    let target = if s.hovered || s.dragging { 1.0 } else { IDLE_PRESENCE };
    s.presence += (target - s.presence) * 0.18;
    if (target - s.presence).abs() < 0.004 {
        s.presence = target;
    }

    // The glass is a native layer, so it fades on its own coarse grid; ten steps over a fade is
    // enough to read as one motion without re-setting it every frame.
    let glass_step = (s.presence * 10.0) as i32;
    if glass_step != s.glass_step {
        s.glass_step = glass_step;
        // Square the falloff: the glass edge is a hard boundary against the desktop, so it has
        // to drop away much faster than the content.
        native::set_glass(s.presence * s.presence);
    }

    // A drag: the pointer's travel in screen space, applied 1:1 to the window. Scene
    // coordinates travel with the window, so the step is rebuilt around what the pointer is
    // actually doing; a raw local delta collapses to zero once the window catches up.
    if s.dragging {
        if let (Some(at), Some(origin)) = (facts.pointer, facts.origin) {
            if s.ptr_x == 0.0 && s.ptr_y == 0.0 {
                s.win_x = origin.0;
                s.win_y = origin.1;
                s.ptr_x = at.0;
                s.ptr_y = at.1;
            }
            let (local_x, local_y) = state::scene_from_screen(origin.0, origin.1, at.0, at.1);
            let (nx, ny, sx, sy, mx, my) =
                drag_step(origin.0, origin.1, local_x, local_y, s.ptr_x, s.ptr_y);
            if mx.abs() > 0.5 || my.abs() > 0.5 {
                native::set_origin(nx, ny);
                panel.drag_moved = true;
            }
            s.ptr_x = sx;
            s.ptr_y = sy;
            // Velocity for the throw, points per second at ~60 fps, smoothed so one jittery
            // frame cannot fling the panel.
            s.vel_x += (mx * 60.0 - s.vel_x) * 0.45;
            s.vel_y += (my * 60.0 - s.vel_y) * 0.45;
        }
        if !facts.pressed {
            s.dragging = false;
            if let Some((ox, oy)) = facts.origin {
                let area = (s.area_x, s.area_y, s.area_w, s.area_h);
                match throw_target(ox, oy, s.vel_x, s.vel_y, area, W, H) {
                    Some((tx, ty)) => {
                        s.flying = true;
                        s.fly_t = 0.0;
                        s.fly_from_x = ox;
                        s.fly_from_y = oy;
                        s.fly_to_x = tx;
                        s.fly_to_y = ty;
                    }
                    None => s.flying = false,
                }
            }
        }
    }

    // A throw in flight: glide into the corner with a short ease-out, then stay there.
    if s.flying {
        s.fly_t += 0.016 / FLY_S;
        let done = s.fly_t >= 1.0;
        let e = ease_out(s.fly_t);
        let fx = s.fly_from_x + (s.fly_to_x - s.fly_from_x) * e;
        let fy = s.fly_from_y + (s.fly_to_y - s.fly_from_y) * e;
        native::set_origin(fx, fy);
        if done {
            s.flying = false;
            s.fly_t = 0.0;
            s.vel_x = 0.0;
            s.vel_y = 0.0;
        }
    }

    // The countdown itself, from wall-clock deltas so a late frame cannot stretch an interval.
    if s.running {
        let left = s.left_ms;
        if left > dt_ms {
            s.left_ms = left - dt_ms;
        } else {
            s.left_ms = 0;
            // Whichever interval ran out, the panel stops and asks. Time passing never starts
            // work: only a click does.
            let finished_work = s.phase == Phase::Work;
            if state::land_interval(s) {
                if finished_work {
                    let problem = session::log_session(s);
                    if !problem.is_empty() {
                        s.warning = problem;
                    }
                }
                crate::sound::play(&s.cfg.sound);
            }
        }
    }

    // A parked interval keeps counting past zero: the break or session that is already out
    // keeps ticking, so the menu bar can say how long it is exceeded. It is wall time, so a
    // laptop that slept wakes up still in debt.
    if state::waiting_on_click(s) {
        s.over_ms += dt_ms;
    }

    publish_clock(s);
    poll_menu(panel, cx);
}

/// Push the countdown to the menu bar only when the visible second changes.
fn publish_clock(s: &mut State) {
    let mode: i32 = match s.phase {
        Phase::Work => 0,
        Phase::Break => 1,
        // A finished break wants the same attention a finished work interval does.
        Phase::Due | Phase::BreakOver => 2,
    };
    let secs = state::clock_secs(s);
    // The blink is derived from the animation clock rather than from a timer of its own: the
    // loop already runs every frame, and a due break only needs a colour to flip.
    let blink_on = mode != 2 || ((s.t * 1.6667) as i32) % 2 == 0;
    if mode == s.menu_mode && secs == s.menu_secs && blink_on == s.menu_blink {
        return;
    }
    native::set_clock(mode, secs, blink_on);
    s.menu_mode = mode;
    s.menu_secs = secs;
    s.menu_blink = blink_on;
}

/// Drain the menu bar's one pending click.
fn poll_menu(panel: &mut Panel, cx: &mut Context<Panel>) {
    let control = match native::take_action() {
        native::ACTION_PAUSE => Some(Control::ToggleRun),
        native::ACTION_BREAK => Some(Control::StartBreak),
        native::ACTION_RESET => Some(Control::Reset),
        native::ACTION_QUIT => {
            panel.quit = true;
            // The flag alone never exits: ask the platform to quit now, or the
            // menu bar's Quit item would appear to do nothing.
            cx.quit();
            None
        }
        _ => None,
    };
    if let Some(control) = control {
        if let Some(chime) = panel.clicked(control) {
            crate::sound::play_chime(chime, &panel.state.cfg);
        }
        cx.notify();
    }
}
