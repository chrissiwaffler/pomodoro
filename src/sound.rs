//! The sound vocabulary: a config word to a system sound, and the call that plays it.
//!
//! Seven keys, one per deliberate moment, so no click is silent and no two are alike.

use crate::config::{sound_code, Config};
use crate::state::{RESUME_PITCH_CENTS, RESUME_TEMPO, RESUME_WET};
use crate::ui::Chime;

/// Play the configured sound, if it is one we know.
pub fn play(name: &str) {
    let code = sound_code(name);
    if code != 0 {
        crate::native::play_code(code, 1.0);
    }
}

/// Play the configured sound through the effect chain: pitch in cents (negative is lower),
/// `rate` slowing it without dragging the pitch, and a reverb mix 0..1. This is how one sound
/// becomes two — the pause click dry, the resume click the same thing lower, slower and in a
/// room.
pub fn play_fx(name: &str, pitch_cents: f32, rate: f32, wet: f32) {
    let code = sound_code(name);
    if code != 0 {
        crate::native::play_code_fx(code, pitch_cents, rate, wet);
    }
}

/// The config key a chime answers with.
pub fn chime_key(chime: Chime, cfg: &Config) -> &str {
    match chime {
        Chime::Pause => &cfg.sound_pause,
        Chime::Resume => &cfg.sound_resume,
        Chime::BreakStart => &cfg.sound_break,
        Chime::Work => &cfg.sound_work,
        Chime::Reset => &cfg.sound_reset,
        Chime::Mode => &cfg.sound_mode,
    }
}

/// Play the sound a click owes. The resume click is the pause click sagging into a room: same
/// face, different mood — which is why it goes through the effect chain rather than a second
/// sound file.
pub fn play_chime(chime: Chime, cfg: &Config) {
    let name = chime_key(chime, cfg);
    match chime {
        Chime::Resume => play_fx(name, RESUME_PITCH_CENTS, RESUME_TEMPO, RESUME_WET),
        _ => play(name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        Config {
            sound: "glass".into(),
            sound_break: "bottle".into(),
            sound_work: "tink".into(),
            sound_pause: "purr".into(),
            sound_resume: "morse".into(),
            sound_reset: "ping".into(),
            sound_mode: "hero".into(),
            ..Config::default()
        }
    }

    #[test]
    fn every_chime_answers_with_its_own_key() {
        let cfg = cfg();
        assert_eq!(chime_key(Chime::Pause, &cfg), "purr");
        assert_eq!(chime_key(Chime::Resume, &cfg), "morse");
        assert_eq!(chime_key(Chime::BreakStart, &cfg), "bottle");
        assert_eq!(chime_key(Chime::Work, &cfg), "tink");
        assert_eq!(chime_key(Chime::Reset, &cfg), "ping");
        assert_eq!(chime_key(Chime::Mode, &cfg), "hero");
    }

    #[test]
    fn an_unknown_sound_is_silence_rather_than_a_crash() {
        // No native call happens for these: the code is 0, so nothing is played.
        play("nope");
        play_fx("", 0.0, 1.0, 0.0);
    }
}
