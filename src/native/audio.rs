//! The sounds: a system sound per deliberate moment, and one effect chain so the resume click
//! is the pause click heard as a roomier, lower version of itself.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::AnyThread;
use objc2_app_kit::NSBeep;
use objc2_foundation::NSString;
use objc2_avf_audio::{
    AVAudioEngine, AVAudioFile, AVAudioPlayer, AVAudioPlayerNode, AVAudioUnitReverb,
    AVAudioUnitReverbPreset, AVAudioUnitTimePitch,
};
use objc2_foundation::NSURL;

/// `AVAudioPlayer` accepts 0.5..2.0; outside that it silently ignores the value and plays at
/// 1.0, which would make the two clicks identical, so clamp instead.
fn clamp_rate(rate: f32) -> f32 {
    if !(rate >= 0.5) {
        return 1.0;
    }
    rate.min(2.0)
}

/// `AVAudioUnitTimePitch` keeps tempo inside 0.25..4.0; outside that it clamps or ignores the
/// value, which would leave the click at normal speed and indistinguishable from pause.
fn clamp_tempo(rate: f32) -> f32 {
    if !(rate >= 0.25) {
        return 1.0;
    }
    rate.min(4.0)
}

fn name_of(code: i32) -> Option<&'static str> {
    Some(match code {
        1 => "Glass",
        2 => "Ping",
        3 => "Submarine",
        4 => "Hero",
        5 => "Pop",
        6 => "Tink",
        7 => "Bottle",
        8 => "Basso",
        9 => "Purr",
        10 => "Morse",
        _ => return None,
    })
}

thread_local! {
    /// One player at a time: two overlapping clicks of the same sound smear into a single mush,
    /// and a stale player would keep the first one running.
    static PLAYER: RefCell<Option<Retained<AVAudioPlayer>>> = const { RefCell::new(None) };
}

/// Play a system sound at `rate` (1.0 as recorded). Pitch and tempo move together, like a tape
/// played faster — which is what lets one sound answer two directions of the same toggle.
pub fn play_code(code: i32, rate: f32) {
    let Some(name) = name_of(code) else {
        return;
    };
    let path = format!("/System/Library/Sounds/{name}.aiff");
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path));
    unsafe {
        let player = match AVAudioPlayer::initWithContentsOfURL_error(AVAudioPlayer::alloc(), &url)
        {
            Ok(p) => p,
            Err(_) => {
                NSBeep();
                return;
            }
        };
        player.setVolume(0.7);
        // enableRate must be set before prepareToPlay, or the rate is ignored.
        player.setEnableRate(true);
        player.setRate(clamp_rate(rate));
        player.prepareToPlay();
        player.play();
        PLAYER.with(|c| *c.borrow_mut() = Some(player));
    }
}

/// The effect chain: `playerNode -> timePitch -> reverb -> mainMixer`. TimePitch moves pitch
/// without touching tempo, so the click keeps its snap instead of dragging.
struct Fx {
    engine: Retained<AVAudioEngine>,
    node: Retained<AVAudioPlayerNode>,
    pitch: Retained<AVAudioUnitTimePitch>,
    reverb: Retained<AVAudioUnitReverb>,
}

thread_local! {
    /// `None` before the first attempt, `Some(None)` when the machine refused it.
    static FX: RefCell<Option<Option<Fx>>> = const { RefCell::new(None) };
}

impl Fx {
    fn build() -> Option<Fx> {
        unsafe {
            let engine = AVAudioEngine::new();
            let node = AVAudioPlayerNode::new();
            let pitch = AVAudioUnitTimePitch::new();
            let reverb = AVAudioUnitReverb::new();
            reverb.loadFactoryPreset(AVAudioUnitReverbPreset::MediumHall);
            engine.attachNode(&node);
            engine.attachNode(&pitch);
            engine.attachNode(&reverb);
            engine.connect_to_fromBus_toBus_format(&pitch, &reverb, 0, 0, None);
            engine.connect_to_fromBus_toBus_format(&reverb, &engine.mainMixerNode(), 0, 0, None);
            engine.mainMixerNode().setOutputVolume(0.7);
            // No output device, or the engine refuses to start: leave it unavailable rather
            // than retrying on every click.
            engine.startAndReturnError().ok()?;
            Some(Fx {
                engine,
                node,
                pitch,
                reverb,
            })
        }
    }
}

/// Play a sound through the effect chain: `pitch_cents` shifts pitch only (0 = as recorded),
/// `rate` slows it without dragging the pitch (1.0 = as recorded), `wet` is the reverb mix
/// 0..1. Falls back to a plainly lower-pitched click when the engine is unavailable, so resume
/// still answers differently from pause.
pub fn play_code_fx(code: i32, pitch_cents: f32, rate: f32, wet: f32) {
    let Some(name) = name_of(code) else {
        return;
    };
    let ready = FX.with(|cell| {
        let mut cell = cell.borrow_mut();
        if cell.is_none() {
            *cell = Some(Fx::build());
        }
        cell.as_ref().map(|f| f.is_some()).unwrap_or(false)
    });
    if !ready {
        play_code(code, 0.85);
        return;
    }
    let path = format!("/System/Library/Sounds/{name}.aiff");
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path));
    FX.with(|cell| {
        let cell = cell.borrow();
        let Some(Some(fx)) = cell.as_ref() else {
            return;
        };
        unsafe {
            let Ok(file) = AVAudioFile::initForReading_error(AVAudioFile::alloc(), &url) else {
                return;
            };
            // The node's connection format has to match the file or scheduleFile raises, so the
            // output is re-made in the file's own format for each click. These are
            // sub-second one-shots, so a reconnect per play costs nothing.
            fx.engine.disconnectNodeOutput(&fx.node);
            fx.engine.connect_to_fromBus_toBus_format(
                &fx.node,
                &fx.pitch,
                0,
                0,
                Some(&file.processingFormat()),
            );
            fx.pitch.setPitch(pitch_cents);
            fx.pitch.setRate(clamp_tempo(rate));
            let mix = (wet * 100.0).clamp(0.0, 100.0);
            fx.reverb.setWetDryMix(mix);
            fx.node.stop();
            let block = block2::RcBlock::new(|| {});
            fx.node.scheduleFile_atTime_completionHandler(
                &file,
                None,
                &*block as *const block2::DynBlock<dyn Fn()> as *mut _,
            );
            fx.node.play();
        }
    });
}
