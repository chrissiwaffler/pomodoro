//! The panel: what it looks like, and how a click maps to a message.
//!
//! The look is industrial techno brutalism, in monochrome: a near-black plate with square
//! corners, one hairline border, uppercase labels and hairline rules. No hue anywhere — every
//! value is a grey, in the panel and in the menu bar alike.

use gpui::{
    canvas, div, hsla, point, px, size, AnyElement, App, BorderStyle, Bounds, ClickEvent, Context,
    Corners, Div, Edges, Font, FontFeatures, FontStyle, FontWeight, Hsla, InteractiveElement,
    IntoElement, MouseButton, MouseDownEvent, PaintQuad, ParentElement, Render, SharedString,
    Stateful, StatefulInteractiveElement, Styled, TextAlign, TextRun, WeakEntity, Window,
};

use crate::state::{countdown_fx, ink_rgb, mmss, progress, up, Phase, State, ANIM_H, ANIM_W, BAR_H, BAR_W, H, W};

/// The face the panel is set in. The original's `FACE_MONO` is the system monospaced font, and
/// the captured window measures 30 pt of advance at 50 pt — 0.6 em, the SF Mono metric — with
/// round colon dots, which Menlo does not have.
const FACE_MONO: &str = "SF Mono";

/// The clock's own line box, so the settle animation has a fixed slot to scale inside. It is
/// layout-stable on purpose: nothing under the number may reflow while it animates.
const CLOCK_H: f32 = 60.0;

/// One actionable control.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Control {
    ToggleRun,
    StartBreak,
    EndBreak,
    Reset,
    DefaultChip,
    Campaign(usize),
}

impl Control {
    fn id(self) -> &'static str {
        match self {
            Control::ToggleRun => "run",
            Control::StartBreak => "brk",
            Control::EndBreak => "back",
            Control::Reset => "rst",
            Control::DefaultChip => "c-def",
            Control::Campaign(i) => match i {
                0 => "c0",
                1 => "c1",
                2 => "c2",
                3 => "c3",
                4 => "c4",
                5 => "c5",
                6 => "c6",
                _ => "c7",
            },
        }
    }
}

/// Which of the three looks a control uses.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ButtonKind {
    /// A full button: dark fill, hairline, bright label.
    Solid,
    /// A chip at rest: no fill, dim label, hairline.
    Link,
    /// A chip that is the current mode: inverted, black on white.
    On,
}

/// The sound a click owes, decided by the transition rather than by the view.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Chime {
    /// A pause: the click, dry.
    Pause,
    /// Running again: the same click, lower and in a room.
    Resume,
    /// A break starts.
    BreakStart,
    /// Work resumes.
    Work,
    /// The timer was sent back to a full interval.
    Reset,
    /// A campaign chip or DEFAULT was picked.
    Mode,
}

/// The whole panel.
pub struct Panel {
    pub state: State,
    /// The control the pointer is over, for the hover fill.
    pub hover: Option<Control>,
    /// The control being pressed, for the pressed fill.
    pub press: Option<Control>,
    /// Set when the quit key or the menu bar asks for the app to go away.
    pub quit: bool,
    /// A press that turned into a drag must not also fire the click underneath it.
    pub drag_moved: bool,
    /// A press landed on the plate rather than on a button: start a window drag.
    pub begin_drag: bool,
    /// Wall clock of the previous frame, for the countdown's delta.
    pub last_frame: Option<std::time::Instant>,
    /// The window has been dressed, parked and shown.
    pub booted: bool,
}

impl Panel {
    pub fn new(state: State) -> Self {
        Panel {
            state,
            hover: None,
            press: None,
            quit: false,
            drag_moved: false,
            begin_drag: false,
            last_frame: None,
            booted: false,
        }
    }

    /// One control was clicked: the transition happens here, and the sound it owes comes back
    /// as a [`Chime`] for the caller to play.
    ///
    /// Splitting the two is what makes the click semantics testable without a window, a
    /// speaker or a run loop.
    pub fn clicked(&mut self, control: Control) -> Option<Chime> {
        let s = &mut self.state;
        match control {
            Control::ToggleRun => {
                let chime = if s.running {
                    Chime::Pause
                } else {
                    // One toggle, so a click must always answer — but not the same way twice.
                    Chime::Resume
                };
                s.num_press = 1.0;
                s.running = !s.running;
                Some(chime)
            }
            Control::StartBreak => {
                if s.phase == Phase::Break {
                    return None;
                }
                crate::state::begin_break(s);
                Some(Chime::BreakStart)
            }
            Control::EndBreak => {
                let len = s.work_min;
                crate::state::begin_work(s, len);
                Some(Chime::Work)
            }
            Control::Reset => {
                let len = s.work_min;
                crate::state::begin_work(s, len);
                s.running = false;
                Some(Chime::Reset)
            }
            Control::DefaultChip => {
                crate::state::choose_default(s);
                Some(Chime::Mode)
            }
            Control::Campaign(i) => {
                let c = s.cfg.campaigns.get(i)?;
                let name = c.name.clone();
                let minutes = c.minutes;
                s.campaign = name;
                crate::state::begin_work(s, minutes);
                Some(Chime::Mode)
            }
        }
    }
}

/// Every colour the panel draws, already faded by presence.
///
/// A container-wide opacity is inert on this kind of layer, so the fade is done on each colour
/// instead — including the plate, which fades faster than the content (`presence` squared), and
/// the hairline, which is not drawn at all below 0.75.
struct Palette {
    ink_hi: Hsla,
    ink_mid: Hsla,
    ink_lo: Hsla,
    edge: Hsla,
    frame: Hsla,
    frame_w: f32,
    plate: Hsla,
    presence: f32,
}

/// A grey at `v`, scaled in alpha by `a`.
fn grey(v: u8, a: f32) -> Hsla {
    hsla(0.0, 0.0, v as f32 / 255.0, a)
}

impl Palette {
    fn new(s: &State) -> Self {
        let p = s.presence;
        Palette {
            ink_hi: grey(246, p),
            ink_mid: grey(188, p),
            ink_lo: grey(152, p),
            edge: grey(84, p),
            frame: grey(84, p),
            // Measured on the captured window: a 1 pt stroke of ANY alpha leaves a lighter band
            // than the plate it frames, so the outline is not drawn at all unless the panel is
            // awake.
            frame_w: if p > 0.75 { 1.0 } else { 0.0 },
            // The plate fades faster than the content: a faint filled rectangle still shows a
            // hard seam against the desktop, so at idle the panel is floating type with no box.
            plate: grey(5, 0.55 * p * p),
            presence: p,
        }
    }
}

/// A filled rectangle, in panel-local coordinates.
fn quad(window: &mut Window, origin: gpui::Point<gpui::Pixels>, x: f32, y: f32, w: f32, h: f32, color: Hsla) {
    window.paint_quad(PaintQuad {
        bounds: Bounds::new(
            point(origin.x + px(x), origin.y + px(y)),
            size(px(w), px(h)),
        ),
        corner_radii: Corners::default(),
        background: color.into(),
        border_widths: Edges::all(px(0.0)),
        border_color: color,
        border_style: BorderStyle::Solid,
    });
}

/// A hard rectangle outline, four butt-capped lines. The pulse animation is these, expanding:
/// no curves, no easing, nothing soft.
fn box_stroke(
    window: &mut Window,
    origin: gpui::Point<gpui::Pixels>,
    cx: f32,
    cy: f32,
    hw: f32,
    hh: f32,
    w: f32,
    color: Hsla,
) {
    quad(window, origin, cx - hw, cy - hh - w / 2.0, hw * 2.0, w, color);
    quad(window, origin, cx - hw, cy + hh - w / 2.0, hw * 2.0, w, color);
    quad(window, origin, cx - hw - w / 2.0, cy - hh, w, hh * 2.0, color);
    quad(window, origin, cx + hw - w / 2.0, cy - hh, w, hh * 2.0, color);
}

/// The countdown as a segmented meter: 24 hard blocks, lit ones in the phase's ink, the rest a
/// dim rail. Reads like a machine gauge, not a progress bar.
fn paint_bar(s: &State, window: &mut Window, origin: gpui::Point<gpui::Pixels>) {
    const N: usize = 24;
    const GAP: f32 = 3.0;
    let seg = (BAR_W - GAP * (N - 1) as f32) / N as f32;
    let p = progress(s);
    // Ceil, so the first block lights on the first frame and the last one only goes out when
    // the interval really is over.
    let lit = (p * N as f32).ceil();
    let (cr, cg, cb) = ink_rgb(s);
    let phase_grey = ((cr as u16 + cg as u16 + cb as u16) / 3) as u8;
    for i in 0..N {
        let x0 = i as f32 * (seg + GAP);
        let on = (i as f32) < lit;
        let block = if on { grey(phase_grey, 1.0) } else { grey(62, 1.0) };
        quad(window, origin, x0 + 0.5, 0.0, seg - 1.0, BAR_H, block);
    }
}

/// The animation when the work interval is over: rectangles snapping outward and fading, plus a
/// fixed centre frame. Nothing rotates, nothing glows.
fn paint_rings(s: &State, window: &mut Window, origin: gpui::Point<gpui::Pixels>) {
    let (cr, cg, cb) = ink_rgb(s);
    let g = ((cr as u16 + cg as u16 + cb as u16) / 3) as u8;
    let cx = ANIM_W * 0.5;
    let cy = ANIM_H * 0.5;
    for i in 0..3 {
        let phase = s.t * 0.55 + i as f32 * 0.3333;
        let u = phase.rem_euclid(1.0);
        let hw = 8.0 + u * (ANIM_W * 0.5 - 12.0);
        let hh = 6.0 + u * (ANIM_H * 0.5 - 10.0);
        let alpha = (1.0 - u) * (1.0 - u) * 0.85;
        box_stroke(
            window,
            origin,
            cx,
            cy,
            hw,
            hh,
            1.0 + 2.0 * (1.0 - u),
            grey(g, alpha * s.presence),
        );
    }
    box_stroke(window, origin, cx, cy, 9.0, 7.0, 2.0, grey(g, 0.8 * s.presence));
}

/// The one text run every label uses: the panel's face, no decoration.
fn run(len: usize, color: Hsla) -> TextRun {
    TextRun {
        len,
        font: Font {
            family: FACE_MONO.into(),
            features: FontFeatures::default(),
            fallbacks: None,
            weight: FontWeight::NORMAL,
            style: FontStyle::Normal,
        },
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    }
}

impl Panel {
    /// The label row that replaces the clock while an interval is parked.
    fn label_row(&self, text: &str, color: Hsla) -> Div {
        div()
            .text_size(px(11.0))
            .line_height(px(13.0))
            .font_family(FACE_MONO)
            .text_color(color)
            .child(text.to_string())
    }

    /// The small uppercase line the panel uses for everything secondary.
    fn micro(&self, text: String, color: Hsla) -> Div {
        div()
            .text_size(px(9.0))
            .line_height(px(11.0))
            .font_family(FACE_MONO)
            .text_color(color)
            .child(text)
    }

    /// One button, wired for hover, press and click. The fill is decided here rather than by a
    /// stylesheet, because the panel has exactly three looks and they differ only in colour.
    fn button(
        &self,
        control: Control,
        label: String,
        kind: ButtonKind,
        pal: &Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let hovered = self.hover == Some(control);
        let pressed = self.press == Some(control);
        let (size_pt, pad_x, pad_y) = match kind {
            ButtonKind::Solid => (10.0, 10.0, 6.0),
            ButtonKind::Link | ButtonKind::On => (9.0, 6.0, 5.0),
        };
        let (bg, color, border) = match kind {
            ButtonKind::Solid => {
                let bg = if pressed {
                    grey(210, pal.presence)
                } else if hovered {
                    grey(32, pal.presence)
                } else {
                    grey(13, 0.95 * pal.presence)
                };
                let color = if pressed { grey(0, pal.presence) } else { pal.ink_hi };
                (bg, color, pal.edge)
            }
            ButtonKind::Link => {
                let bg = if pressed {
                    grey(120, pal.presence)
                } else if hovered {
                    grey(26, pal.presence)
                } else {
                    hsla(0.0, 0.0, 0.0, 0.0)
                };
                let color = if pressed { grey(0, pal.presence) } else { pal.ink_lo };
                (bg, color, pal.edge)
            }
            ButtonKind::On => {
                let bg = if pressed {
                    grey(150, pal.presence)
                } else if hovered {
                    grey(255, pal.presence)
                } else {
                    pal.ink_hi
                };
                (bg, grey(0, pal.presence), pal.ink_hi)
            }
        };

        let weak: WeakEntity<Panel> = cx.weak_entity();
        let weak_press = cx.weak_entity();
        let weak_release = cx.weak_entity();

        div()
            .id(control.id())
            .flex()
            .items_center()
            .justify_center()
            .bg(bg)
            .border_1()
            .border_color(border)
            .pt(px(pad_y))
            .pb(px(pad_y))
            .pl(px(pad_x))
            .pr(px(pad_x))
            .text_size(px(size_pt))
            .line_height(px(size_pt))
            .font_family(FACE_MONO)
            .text_color(color)
            .on_hover(move |hovered, _window, cx: &mut App| {
                weak.update(cx, |panel, cx| {
                    panel.hover = if *hovered { Some(control) } else { None };
                    cx.notify();
                })
                .ok();
            })
            .on_mouse_down(MouseButton::Left, move |_ev: &MouseDownEvent, _window, cx: &mut App| {
                // Reaching for a button must never pick the window up.
                cx.stop_propagation();
                weak_press
                    .update(cx, |panel, cx| {
                        panel.press = Some(control);
                        cx.notify();
                    })
                    .ok();
            })
            .on_click(move |_ev: &ClickEvent, _window, cx: &mut App| {
                cx.stop_propagation();
                weak_release
                    .update(cx, |panel, cx| {
                        panel.press = None;
                        if !panel.drag_moved {
                            if let Some(chime) = panel.clicked(control) {
                                crate::sound::play_chime(chime, &panel.state.cfg);
                            }
                            // A click whose effect never appears looks like a dead app: if the
                            // frame source stopped, revive it now rather than at the next
                            // watchdog look.
                            crate::native::nudge_if_stalled();
                        }
                        cx.notify();
                    })
                    .ok();
            })
            .child(label)
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The simulation runs here: `render` is the app's only per-frame hook.
        crate::app::tick(self, cx);

        // Keep the frame chain alive: every frame the panel asks for the next one, so the
        // countdown, the hover sample and both animation decays all get to run even when
        // nothing is typed at the app.
        let view = window.current_view();
        window.on_next_frame(move |_window, cx| {
            cx.notify(view);
        });

        let pal = Palette::new(&self.state);
        let s = self.state.clone();

        let top = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .w_full()
            .gap(px(6.0))
            .child(self.micro(format!("// {} {}M", up(&s.campaign), s.work_min), pal.ink_lo))
            .child(self.micro(up(&s.cfg.goal), pal.ink_lo));

        let rule_color = grey(92, pal.presence);
        let rule = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                quad(window, bounds.origin, 0.0, 1.0, BAR_W, 1.0, rule_color);
            },
        )
        .w(px(BAR_W))
        .h(px(2.0));

        let clock_s = s.clone();
        let clock = canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                let text: SharedString = mmss(clock_s.left_ms).into();
                let (scale, ink) = countdown_fx(clock_s.num_press, clock_s.num_swap, clock_s.motion);
                let color = grey(246, ink * clock_s.presence);
                let size = 50.0 * scale;
                let line = window.text_system().shape_line(
                    text.clone(),
                    px(size),
                    &[run(text.len(), color)],
                    None,
                );
                let font = Font {
                    family: FACE_MONO.into(),
                    features: FontFeatures::default(),
                    fallbacks: None,
                    weight: FontWeight::NORMAL,
                    style: FontStyle::Normal,
                };
                let ts = window.text_system();
                let font_id = ts.resolve_font(&font);
                let line_h = ts.ascent(font_id, px(size)) + ts.descent(font_id, px(size));
                let x = (px(BAR_W) - line.width()) / 2.0;
                // GPUI centres the glyph box inside the line box; the original's engine put the
                // baseline a touch lower. Measured off both windows at full presence, the
                // difference is 1.5 pt — small, but the clock is the biggest thing on the plate.
                let y = (px(CLOCK_H) - line_h) / 2.0 + px(1.5);
                let _ = line.paint(
                    point(bounds.origin.x + x, bounds.origin.y + y),
                    line_h,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            },
        )
        .w(px(BAR_W))
        .h(px(CLOCK_H));

        let bar_s = s.clone();
        let bar = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| paint_bar(&bar_s, window, bounds.origin),
        )
        .w(px(BAR_W))
        .h(px(BAR_H));

        let rings_s = s.clone();
        let rings = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| paint_rings(&rings_s, window, bounds.origin),
        )
        .w(px(ANIM_W))
        .h(px(ANIM_H));

        let mut body: Vec<AnyElement> = Vec::new();
        match s.phase {
            Phase::Due => {
                body.push(self.label_row("TIME FOR YOUR EYES", pal.ink_mid).into_any_element());
                body.push(rings.into_any_element());
                body.push(self.micro("LOOK 20 FT AWAY".to_string(), pal.ink_lo).into_any_element());
                body.push(
                    self.button(
                        Control::StartBreak,
                        format!("START {}M BREAK", s.cfg.break_min),
                        ButtonKind::Solid,
                        &pal,
                        cx,
                    )
                    .into_any_element(),
                );
            }
            Phase::BreakOver => {
                body.push(self.label_row("BREAK OVER", pal.ink_mid).into_any_element());
                body.push(rings.into_any_element());
                body.push(self.micro("READY WHEN YOU ARE".to_string(), pal.ink_lo).into_any_element());
                body.push(
                    self.button(Control::EndBreak, "BACK TO WORK".to_string(), ButtonKind::Solid, &pal, cx)
                        .into_any_element(),
                );
            }
            Phase::Work | Phase::Break => {
                body.push(clock.into_any_element());
                body.push(bar.into_any_element());
                if s.phase == Phase::Break {
                    body.push(self.micro("EYE BREAK".to_string(), pal.ink_lo).into_any_element());
                    body.push(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_center()
                            .w_full()
                            .gap(px(6.0))
                            .child(self.button(Control::EndBreak, "END BREAK".to_string(), ButtonKind::Solid, &pal, cx))
                            .child(self.button(Control::Reset, "RESET".to_string(), ButtonKind::Solid, &pal, cx))
                            .into_any_element(),
                    );
                } else {
                    let label = if s.running { "PAUSE" } else { "RESUME" };
                    body.push(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_center()
                            .w_full()
                            .gap(px(6.0))
                            .child(self.button(Control::ToggleRun, label.to_string(), ButtonKind::Solid, &pal, cx))
                            .child(self.button(Control::StartBreak, "BREAK".to_string(), ButtonKind::Solid, &pal, cx))
                            .child(self.button(Control::Reset, "RESET".to_string(), ButtonKind::Solid, &pal, cx))
                            .into_any_element(),
                    );
                }
            }
        }

        // Campaigns start a tracked session at their own length. The list comes from the config
        // file, so this row is the only place a campaign is chosen. While a break is owed the
        // row goes away and the plate carries one instruction only.
        if !crate::state::waiting_on_click(&s) {
            let on_default = s.campaign == "default";
            let mut row = div()
                .flex()
                .flex_row()
                .items_center()
                .justify_center()
                .w_full()
                .gap(px(4.0))
                .child(self.button(
                    Control::DefaultChip,
                    format!("DEFAULT {}M", s.cfg.work_min),
                    if on_default { ButtonKind::On } else { ButtonKind::Link },
                    &pal,
                    cx,
                ));
            for (i, c) in s.cfg.campaigns.iter().enumerate() {
                let on = !on_default && s.campaign == c.name;
                row = row.child(self.button(
                    Control::Campaign(i),
                    format!("{} {}M", up(&c.name), c.minutes),
                    if on { ButtonKind::On } else { ButtonKind::Link },
                    &pal,
                    cx,
                ));
            }
            body.push(row.into_any_element());
        }

        if !s.warning.is_empty() {
            // One line, clipped at the plate's edge: a long diagnostic is worth showing, but it
            // must never reflow the machine around it.
            body.push(
                div()
                    .w_full()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(self.micro(up(&s.warning), pal.ink_lo))
                    .into_any_element(),
            );
        }

        let mut root = div()
            .id("root")
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(7.0))
            .w(px(W))
            .h(px(H))
            .pt(px(4.0))
            .pb(px(6.0))
            .pl(px(10.0))
            .pr(px(10.0))
            .overflow_hidden()
            .bg(pal.plate)
            .text_size(px(9.0))
            .font_family(FACE_MONO);

        if pal.frame_w > 0.0 {
            root = root.border_1().border_color(pal.frame);
        }

        let weak = cx.weak_entity();
        root = root
            .on_mouse_down(MouseButton::Left, move |_ev: &MouseDownEvent, _window, cx: &mut App| {
                // The press only arms the drag; the frame loop does the moving, so a jittery
                // event stream cannot outrun the window it is moving.
                weak.update(cx, |panel, _cx| {
                    panel.drag_moved = false;
                    panel.begin_drag = true;
                })
                .ok();
            })
            .child(top)
            .child(rule)
            .children(body);

        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Campaign;
    use crate::state::{begin_break, land_interval, Phase};

    fn panel() -> Panel {
        let mut cfg = crate::config::Config::default();
        cfg.campaigns = vec![
            Campaign {
                name: "study".to_string(),
                minutes: 45,
                from_file: true,
            },
            Campaign {
                name: "deep".to_string(),
                minutes: 90,
                from_file: true,
            },
        ];
        cfg.work_min = 30;
        cfg.break_min = 5;
        Panel::new(State {
            cfg,
            secs_per_min: 1,
            left_ms: 30_000,
            total_ms: 30_000,
            ..State::default()
        })
    }

    #[test]
    fn the_run_toggle_answers_with_a_different_click_each_way() {
        let mut p = panel();
        assert!(p.state.running);
        assert_eq!(p.clicked(Control::ToggleRun), Some(Chime::Pause));
        assert!(!p.state.running);
        assert_eq!(p.clicked(Control::ToggleRun), Some(Chime::Resume));
        assert!(p.state.running);
    }

    #[test]
    fn reset_parks_the_timer_at_a_full_interval_without_running_it() {
        let mut p = panel();
        p.state.left_ms = 1_000;
        assert_eq!(p.clicked(Control::Reset), Some(Chime::Reset));
        assert!(!p.state.running);
        assert_eq!(p.state.phase, Phase::Work);
        assert_eq!(p.state.left_ms, p.state.total_ms);
        assert_eq!(p.state.left_ms, 30_000);
    }

    #[test]
    fn a_break_starts_on_the_click_and_cannot_be_started_twice() {
        let mut p = panel();
        assert_eq!(p.clicked(Control::StartBreak), Some(Chime::BreakStart));
        assert_eq!(p.state.phase, Phase::Break);
        assert_eq!(p.state.total_ms, 5_000);
        assert!(p.state.running);
        // Pressing BREAK again while a break runs does nothing — and says nothing.
        assert_eq!(p.clicked(Control::StartBreak), None);
        assert_eq!(p.state.phase, Phase::Break);
    }

    #[test]
    fn back_to_work_starts_the_interval_the_campaign_is_set_to() {
        let mut p = panel();
        p.clicked(Control::Campaign(1)); // deep, 90 minutes
        begin_break(&mut p.state);
        land_interval(&mut p.state);
        assert_eq!(p.state.phase, Phase::BreakOver);
        assert_eq!(p.clicked(Control::EndBreak), Some(Chime::Work));
        assert_eq!(p.state.phase, Phase::Work);
        assert!(p.state.running);
        assert_eq!(p.state.work_min, 90);
        assert_eq!(p.state.left_ms, 90_000);
    }

    #[test]
    fn a_campaign_chip_sets_the_name_and_the_length_and_default_restores_the_cycle() {
        let mut p = panel();
        assert_eq!(p.clicked(Control::Campaign(0)), Some(Chime::Mode));
        assert_eq!(p.state.campaign, "study");
        assert_eq!(p.state.work_min, 45);
        assert_eq!(p.state.total_ms, 45_000);
        assert_eq!(p.clicked(Control::DefaultChip), Some(Chime::Mode));
        assert_eq!(p.state.campaign, "default");
        assert_eq!(p.state.work_min, 30);
    }

    #[test]
    fn a_campaign_index_past_the_end_changes_nothing() {
        let mut p = panel();
        let before = (p.state.campaign.clone(), p.state.work_min);
        assert_eq!(p.clicked(Control::Campaign(7)), None);
        assert_eq!((p.state.campaign.clone(), p.state.work_min), before);
    }
}
