# pomodoro (Rust + GPUI)

A floating focus timer for the eyes, ported from the Blood original (archived) — one native GPU
window, no web view, no Electron. It counts down a work interval, keeps counting the overtime up
once the interval is over, and keeps a small countdown next to the notch in the menu bar.

The point is the 20-foot rule: work for a while, then look into the distance long enough that
your eyes relax. Defaults are a 30-minute interval and a 5-minute eye break.

This is a reimplementation, not a rewrite of the design: the look, the timings, the config file,
the session log and the interaction model are the same. The original is written in Blood on a
custom `pkg/ui` layer; this one is Rust on [GPUI](https://gpui.rs). Section "Porting notes"
below is the map between them.

## Run

```sh
cargo run                      # from a checkout
cargo build --release && ./target/release/pomodoro
```

`POMODORO_SPEED=1` runs a 30-minute interval in 30 seconds, which is how the whole
work → due → break cycle is demonstrated:

```sh
POMODORO_SPEED=1 cargo run
```

**It stays in the background.** The panel is a borderless, non-activating `NSPanel` that is never
the key window and never activates the app, so clicking its buttons cannot pull focus away from
whatever you are typing in. The Dock icon is hidden (accessory activation policy), so there is no
app menu and no Cmd-Tab entry.

Settings are **not** in the UI. They live in `~/.config/pomodoro/config.toml`, the same file the
original reads:

```toml
work_min = 30
break_min = 5
goal = "eyes"

[campaigns]
study = 45
deep = 90
```

- `work_min` / `break_min` — the default cycle, clamped to 1..600 minutes.
- `goal` — the word in the panel's top-right corner.
- **Sounds.** Seven keys, one per deliberate moment, so no click is silent and no two are alike:

  | key | default | fires when |
  | --- | --- | --- |
  | `sound` | `glass` | either interval runs out — work or break |
  | `sound_break` | `bottle` | a break starts |
  | `sound_work` | `tink` | `BACK TO WORK` is clicked and the next interval starts |
  | `sound_pause` | `purr` | `PAUSE` is pressed |
  | `sound_resume` | `purr` | `RESUME` is pressed — the same sound, lower, slower and in a room |
  | `sound_reset` | `ping` | `RESET` sends the timer back to a full interval |
  | `sound_mode` | `tink` | a campaign chip or `DEFAULT` is picked |

  Each takes a system sound — `glass`, `ping`, `submarine`, `hero`, `pop`, `tink`, `bottle`,
  `basso`, `purr`, `morse` — or `none` for silence. Pause and resume are the same sound by
  default: the resume click runs through an `AVAudioEngine` chain (player → pitch → reverb →
  mixer) at −160 cents, 0.88× tempo and 28 % wet, so it is the same click deeper, a touch
  slower, with a hall behind it. If the engine will not start, it falls back to playing the
  sound plainly lower.
- `[campaigns]` — named work lengths, in file order. Each one gets a chip that starts a tracked
  session at its own length, up to eight of them. The first chip is always `DEFAULT <work_min>M`,
  so a campaign is never a one-way door. The running one is inverted.

A missing or broken file falls back to 30/5 with a one-line warning in the panel; the timer keeps
working.

### Environment

| Variable | Meaning |
|---|---|
| `POMODORO_CONFIG` | config path, default `~/.config/pomodoro/config.toml` |
| `POMODORO_LOG` | session log, default `~/Library/Application Support/Pomodoro/sessions.jsonl` |
| `POMODORO_SPEED` | real seconds per config "minute", 1..60; default 60 |

Every finished work interval appends one JSON line to the session log:

```json
{"at":"2026-12-31T20:26:13.076323Z","campaign":"default","minutes":30,"goal":"eyes"}
```

## What it is

- **It sits back when idle**: with no pointer on it the whole panel fades to `IDLE_PRESENCE`
  (0.34) — plate, type, meter, borders and the native glass all together — and eases back to full
  opacity on hover. A container-wide opacity is inert on this kind of layer, so the fade
  multiplies every colour itself and steps the glass knobs.
- **The plate fades faster than the content** (presence squared), and **the hairline is not drawn
  while idle** (`border_w` drops to 0 below presence 0.75). A 1 pt stroke of *any* alpha leaves a
  lighter band than the plate it frames; only "no border at all" measures clean, so idle is
  floating type with no box and hover restores the frame.
- **The window has no shadow.** After the drawn hairline is gone, the floating panel's own shadow
  still hugs the window edge and reads as a border the panel never draws.
- **Hover is sampled, not listened for**: a background panel is not guaranteed motion events, so
  each frame asks `[NSEvent mouseLocation]` and tests it against the panel rect — one call per
  frame, no tracking areas.
- **Nothing starts itself.** Both intervals land and stop: a finished work interval parks in
  `Due` ("TIME FOR YOUR EYES", `START <n>M BREAK`) and a finished break parks in `BreakOver`
  ("BREAK OVER", `BACK TO WORK`). Neither begins the next interval on its own. `land_interval` is
  the single place an interval ends, and it always stops the interval itself: a zero-length
  interval left running would land again every frame and replay the alert. The countdown does not
  freeze there — `over_ms` keeps counting past zero while parked, so both the menu bar and the
  plate can say how long the break or session is already exceeded.
- **The number never stops.** While the interval runs the plate shows the countdown, and once it
  has landed the same slot shows the overtime counting **up** as `+m:ss` (`clock_text`, in the
  same 60 pt line box and the same face, so nothing moves but the digits). Overtime floors to
  whole seconds — the debt is what is already gone, so the landing frame reads `+0:00` and
  `+0:01` waits for a full second — which is also what the menu bar's `-m:ss` shows, so the two
  readings can never disagree. It replaced the ring pulse that used to fill this slot: the plate
  is 194 pt tall, and a number you can read plus the pulse do not both fit between the label and
  the button.
- **The countdown settles instead of teleporting**: a tap on `PAUSE`/`RESUME` dips the number
  (scale 0.965, ink 0.84) and a new duration arrives slightly small and dim (0.94 / 0.45), both
  decaying over ~0.2 s. Two clocks (`num_press`, `num_swap`) start at 1 in the action and decay in
  the frame loop, so an animation always finishes even if no further click arrives. This is
  **presentation only** — the number is painted in a fixed 60 pt slot, so the meter and buttons
  never reflow mid-animation. `accessibilityDisplayShouldReduceMotion` flattens both clocks to
  rest rather than overriding the setting.
- **The countdown is a segmented meter**, not a smooth bar: 24 hard blocks, lit ones in the
  phase's white, the rest a dim rail. It reads like a machine gauge.
- **Less padding than a settings sheet**: the plate hugs its content — 4 pt off the top, 6 pt off
  the bottom, 10 pt at the sides — and the campaign row steps aside while a break is owed so the
  panel carries one instruction only.
- **Placement**: on launch the panel parks top-right on the **main screen** (the menu-bar display,
  from `NSScreen::screens()[0]`'s visible frame), 18 pt in from both edges.
- **Free dragging, snapping on release**: the panel tracks the cursor exactly while you drag. When
  you let go it decides where to park: a slow release within 72 pt of a corner snaps there, and a
  fast flick (≥ 520 pt/s) *thrown* toward a corner commits to it by extrapolating the release
  velocity 220 ms ahead. The glide takes 130 ms, ease-out.
- **Dock-aware corners**: the work area is AppKit's `visibleFrame`, so the bottom corners sit
  above the Dock rather than behind it.
- **The drag translates in screen space.** Window-relative coordinates travel with the window, so
  a raw delta collapses to zero as soon as the window catches up — the panel then springs back.
  `drag_step` rebuilds the pointer's true position from the window origin and moves the panel by
  exactly that travel.
- **Timer accuracy** comes from wall-clock deltas, not frame counting, so a late frame or a
  throttled Space never stretches an interval.
- **Menu bar countdown**: an `NSStatusItem` whose title is the remaining time — `24:36` while
  working, and `BREAK` blinking between two greys while a break is owed — the word while the
  interval is fresh, and once it has been out for a second the countdown keeps counting past
  zero as `-M:SS` instead, still blinking. Its menu carries
  pause/resume, start break, reset and quit, posted as plain integers the frame loop polls once
  per frame.
- **The look is industrial techno brutalism, in monochrome**: a near-black plate with square
  corners, one hairline border, uppercase labels and hairline rules. No hue anywhere — every value
  is a grey, in the panel and in the menu bar alike.

## Layout

| File | Role |
|---|---|
| `src/state.rs` | phase machine, clock arithmetic, drag and throw geometry, countdown fx |
| `src/config.rs` | config parsing and clamping, env paths, the sound vocabulary |
| `src/session.rs` | the session log, RFC3339 timestamps |
| `src/ui.rs` | the panel: layout, painters, buttons, click semantics |
| `src/app.rs` | bootstrap and the frame loop |
| `src/native/status.rs` | the `NSStatusItem`: title, blink, menu |
| `src/native/panel.rs` | window surgery: non-activating, no shadow, placement, glass |
| `src/native/audio.rs` | `AVAudioPlayer` and the pitch/reverb chain |
| `src/native/system.rs` | screen, pointer and reduced-motion queries |

## Check and test

```sh
cargo test        # 49 tests: formatting, config, transitions, gestures, click semantics
cargo build       # the finish gate for the binary
```

## Porting notes

The behaviour was ported from the Blood original almost line for line, so the comments and the
numbers in `state.rs` should be recognisable. The places where the port had to decide something
are these:

- **Coordinates.** The original reasons in Cocoa bottom-left points throughout (`corners`,
  `throw_target`, `pointer_inside`, `drag_step` all do). This port keeps that space exactly and
  only converts where GPUI needs it, so the gesture tests are the original's tests.
- **The face is SF Mono.** The original's `FACE_MONO` renders the system monospaced font:
  measured off a captured window, digits advance 30 pt at 50 pt (0.6 em) and the colon dots are
  round, which rules out Menlo. GPUI's default `.SystemUIFont` is SF Pro (proportional), so the
  family is named explicitly. With `font-kit` enabled on `gpui_platform` — without that feature
  GPUI installs a no-op text system and draws no glyphs at all.
- **Text is painted where the original put it.** GPUI centres a glyph box inside its line box; the
  original's engine sat the baseline about 1.5 pt lower. The clock is painted by hand, so it takes
  that offset explicitly and lands on the original's pixel positions; the 9–11 pt labels keep
  GPUI's placement, which is within a point and a half.
- **The glass is approximate.** The original drives four native glass knobs; this port fades one
  `NSVisualEffectView` (`UnderWindowBackground`, `BehindWindow`, active) on the same 10-step grid,
  with the presence-squared falloff the original applies to the glass. The plate, type and rules
  are the same greys either way.
- **Window surgery is Rust, not a `.m` shim.** The panel is found by class name (`GPUIPanel`), its
  style mask is replaced with `Borderless | NonactivatingPanel` (the non-activating bit is in the
  mask from birth, which is what keeps a panel visible), `canBecomeKeyWindow`/`canBecomeMainWindow`
  are patched to `NO` on the already-registered class so clicks never take focus, and
  `acceptsFirstMouse:` is patched to `YES` on the view classes so the *first* click on a
  non-active window reaches the buttons instead of only activating nothing. The window is shown
  with `orderFrontRegardless` — never `makeKeyAndOrderFront`, which activates the app.
- **The menu bar item can be invisible through no fault of the app.** On a notched display whose
  menu bar is full, macOS hides additional status items; the item is installed and reports
  `isVisible = true` at 48 pt wide while nothing is drawn. Both implementations are affected
  equally. "Quit Pomodoro" therefore also has `pkill pomodoro` as a fallback.
- **Frame loop.** The original posts a synthetic key press to seed a 16 ms frame chain; this port
  asks for the next frame from `render`, runs the simulation at the top of `render`, and measures
  the countdown with `Instant` deltas, so the same "wall clock, not frame counting" rule holds.
