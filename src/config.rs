//! The config file, the environment and the sound vocabulary.
//!
//! Settings are **not** in the UI: they live in `~/.config/pomodoro/config.toml`, which the
//! dotfiles deploy. A missing or broken file falls back to 30/5 and never takes the timer down.

use std::path::Path;

use crate::state::ConfigError;

/// How long a campaign name may be before the chip row stops fitting. The original caps the
/// number of chips; the row is only 244 pt wide, so the count is the limit that matters.
pub const MAX_CAMPAIGNS: usize = 8;

/// One named work length from the config file, e.g. `[campaigns] study = 45`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Campaign {
    pub name: String,
    pub minutes: u64,
    /// Whether the name comes straight from the config file (not the fallback).
    pub from_file: bool,
}

/// The parsed, clamped settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub work_min: u64,
    pub break_min: u64,
    pub goal: String,
    /// Sound when the work interval ends: glass, ping, submarine, hero, pop, tink, bottle,
    /// basso, purr, morse, or none.
    pub sound: String,
    /// Sound when a break starts, so a deliberate tap is answered. Soft and hollow rather than
    /// clicky: it marks the moment you stop, so it should not startle.
    pub sound_break: String,
    /// Sound when work resumes, whether the break was ended by hand or ran out.
    pub sound_work: String,
    /// Sound whenever the run state toggles, in either direction. Soft and short — this is the
    /// most often pressed control, so it must not wear thin.
    pub sound_pause: String,
    /// Sound when running resumes. Same as `sound_pause` by default and played
    /// `RESUME_PITCH_CENTS` lower, `RESUME_TEMPO` slower and `RESUME_WET` wet, so it is the
    /// same click sagging into a room.
    pub sound_resume: String,
    /// Sound when the timer is sent back to a full interval.
    pub sound_reset: String,
    /// Sound when a campaign chip or DEFAULT is picked.
    pub sound_mode: String,
    pub campaigns: Vec<Campaign>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            work_min: 30,
            break_min: 5,
            goal: "eyes".to_string(),
            sound: "glass".to_string(),
            sound_break: "bottle".to_string(),
            sound_work: "tink".to_string(),
            sound_pause: "purr".to_string(),
            sound_resume: "purr".to_string(),
            sound_reset: "ping".to_string(),
            sound_mode: "tink".to_string(),
            campaigns: Vec::new(),
        }
    }
}

impl Config {
    /// The sound configured for each deliberate moment, by key, for the `self-check` dump.
    pub fn sound_keys(&self) -> [(&'static str, &str); 7] {
        [
            ("sound", &self.sound),
            ("sound_break", &self.sound_break),
            ("sound_work", &self.sound_work),
            ("sound_pause", &self.sound_pause),
            ("sound_resume", &self.sound_resume),
            ("sound_reset", &self.sound_reset),
            ("sound_mode", &self.sound_mode),
        ]
    }
}

/// A sound key from the config file, or `fallback` when it is absent or empty.
///
/// Seven keys differ only by name, so they all come through here.
fn sound_setting(doc: &toml::Table, key: &str, fallback: &str) -> String {
    match doc.get(key).and_then(|v| v.as_str()) {
        Some(v) if !v.is_empty() => v.to_string(),
        _ => fallback.to_string(),
    }
}

/// The file's TOML, parsed and clamped. Pure, so it can be tested without a disk.
pub fn parse_config(text: &str) -> Result<Config, ConfigError> {
    let doc: toml::Table = text
        .parse()
        .map_err(|e: toml::de::Error| ConfigError {
            what: format!("config: {e}"),
        })?;

    let mut cfg = Config::default();

    if let Some(v) = doc.get("work_min").and_then(|v| v.as_integer()) {
        if (1..=600).contains(&v) {
            cfg.work_min = v as u64;
        }
    }
    if let Some(v) = doc.get("break_min").and_then(|v| v.as_integer()) {
        if (1..=600).contains(&v) {
            cfg.break_min = v as u64;
        }
    }

    cfg.sound = sound_setting(&doc, "sound", &cfg.sound);
    cfg.sound_break = sound_setting(&doc, "sound_break", &cfg.sound_break);
    cfg.sound_work = sound_setting(&doc, "sound_work", &cfg.sound_work);
    cfg.sound_pause = sound_setting(&doc, "sound_pause", &cfg.sound_pause);
    cfg.sound_resume = sound_setting(&doc, "sound_resume", &cfg.sound_resume);
    cfg.sound_reset = sound_setting(&doc, "sound_reset", &cfg.sound_reset);
    cfg.sound_mode = sound_setting(&doc, "sound_mode", &cfg.sound_mode);

    if let Some(g) = doc.get("goal").and_then(|v| v.as_str()) {
        if !g.is_empty() {
            cfg.goal = g.to_string();
        }
    }

    if let Some(toml::Value::Table(t)) = doc.get("campaigns") {
        // File order, so the chips come out in the order the file lists them: the table is
        // parsed with `preserve_order` on for exactly this reason.
        for (name, value) in t {
            if let toml::Value::Integer(minutes) = value {
                if (1..=600).contains(minutes) && cfg.campaigns.len() < MAX_CAMPAIGNS {
                    cfg.campaigns.push(Campaign {
                        name: name.clone(),
                        minutes: *minutes as u64,
                        from_file: true,
                    });
                }
            }
        }
    }

    Ok(cfg)
}

/// Read the dotfiles-managed config. A missing or broken file falls back to 30/5 and never
/// takes the timer down.
pub fn load_config(path: &str) -> (Config, String) {
    let p = Path::new(path);
    if !p.exists() {
        return (
            Config::default(),
            format!("no config at {path}; using 30/5"),
        );
    }
    let text = match std::fs::read_to_string(p) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
            return (
                Config::default(),
                format!("config is not UTF-8: {path}"),
            );
        }
        Err(_) => {
            return (
                Config::default(),
                format!("cannot read {path}; using 30/5"),
            );
        }
    };
    match parse_config(&text) {
        Ok(cfg) => (cfg, String::new()),
        Err(why) => (Config::default(), why.what),
    }
}

/// `$POMODORO_CONFIG`, else `~/.config/pomodoro/config.toml`.
pub fn config_path() -> String {
    if let Some(p) = std::env::var_os("POMODORO_CONFIG") {
        return p.to_string_lossy().into_owned();
    }
    let home = std::env::var("HOME").unwrap_or_default();
    format!("{home}/.config/pomodoro/config.toml")
}

/// Real seconds per config minute. `POMODORO_SPEED=5` makes a 30-minute interval last 30
/// seconds, so the whole work/break cycle can be watched or demoed in a minute.
pub fn speed_env() -> u64 {
    if let Some(raw) = std::env::var_os("POMODORO_SPEED") {
        if let Ok(parsed) = raw.to_string_lossy().trim().parse::<u64>() {
            if (1..=60).contains(&parsed) {
                return parsed;
            }
        }
        return 60;
    }
    60
}

/// `$POMODORO_LOG`, else `~/Library/Application Support/Pomodoro/sessions.jsonl`.
pub fn session_log_path() -> String {
    if let Some(p) = std::env::var_os("POMODORO_LOG") {
        return p.to_string_lossy().into_owned();
    }
    let home = std::env::var("HOME").unwrap_or_default();
    format!("{home}/Library/Application Support/Pomodoro/sessions.jsonl")
}

/// The system sounds an interval can end with: 1 Glass, 2 Ping, 3 Submarine, 4 Hero, 5 Pop,
/// 6 Tink, 7 Bottle, 8 Basso, 9 Purr, 10 Morse; anything else is silence.
pub fn sound_code(name: &str) -> i32 {
    match name.trim().to_ascii_lowercase().as_str() {
        "glass" => 1,
        "ping" => 2,
        "submarine" => 3,
        "hero" => 4,
        "pop" => 5,
        "tink" => 6,
        "bottle" => 7,
        "basso" => 8,
        "purr" => 9,
        "morse" => 10,
        _ => 0,
    }
}

/// The file name of a sound code, without the extension, for the player.
pub fn sound_name(code: i32) -> Option<&'static str> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_hold_when_fields_are_absent() {
        let cfg = parse_config("").unwrap();
        assert_eq!(cfg.work_min, 30);
        assert_eq!(cfg.break_min, 5);
        assert_eq!(cfg.goal, "eyes");
        assert!(cfg.campaigns.is_empty());
    }

    #[test]
    fn campaigns_come_back_in_file_order_with_their_own_lengths() {
        let text = "work_min = 25\nbreak_min = 5\ngoal = \"eyes\"\n\n[campaigns]\nstudy = 45\ndeep = 90\n";
        let cfg = parse_config(text).unwrap();
        assert_eq!(cfg.work_min, 25);
        assert_eq!(cfg.campaigns.len(), 2);
        assert_eq!(cfg.campaigns[0].name, "study");
        assert_eq!(cfg.campaigns[0].minutes, 45);
        assert_eq!(cfg.campaigns[1].name, "deep");
        assert_eq!(cfg.campaigns[1].minutes, 90);
    }

    #[test]
    fn out_of_range_lengths_fall_back_to_the_default_instead_of_wedging_the_timer() {
        let cfg = parse_config("work_min = 0\nbreak_min = 99999\n").unwrap();
        assert_eq!(cfg.work_min, 30);
        assert_eq!(cfg.break_min, 5);
    }

    #[test]
    fn broken_toml_is_reported_not_swallowed() {
        let parsed = parse_config("work_min = = 3\n");
        assert!(parsed.is_err());
    }

    #[test]
    fn each_transition_has_its_own_default_sound() {
        let cfg = parse_config("").unwrap();
        assert_eq!(cfg.sound, "glass");
        assert_eq!(cfg.sound_break, "bottle");
        assert_eq!(cfg.sound_work, "tink");
        assert_eq!(cfg.sound_pause, "purr");
        assert_eq!(cfg.sound_resume, "purr");
        assert_eq!(cfg.sound_reset, "ping");
        assert_eq!(cfg.sound_mode, "tink");
        // Every default must actually map to a sound, or the panel would be silent.
        for (_, name) in cfg.sound_keys() {
            assert_ne!(sound_code(name), 0);
        }
    }

    #[test]
    fn every_sound_key_can_be_configured_independently() {
        let cfg = parse_config(
            "sound = \"hero\"\nsound_break = \"tink\"\nsound_work = \"none\"\nsound_pause = \"glass\"\nsound_resume = \"morse\"\nsound_reset = \"bottle\"\nsound_mode = \"ping\"\n",
        )
        .unwrap();
        assert_eq!(cfg.sound, "hero");
        assert_eq!(cfg.sound_break, "tink");
        assert_eq!(cfg.sound_work, "none");
        assert_eq!(cfg.sound_pause, "glass");
        assert_eq!(cfg.sound_resume, "morse");
        assert_eq!(cfg.sound_reset, "bottle");
        assert_eq!(cfg.sound_mode, "ping");
        assert_eq!(sound_code(&cfg.sound_work), 0);
    }

    #[test]
    fn an_empty_sound_key_keeps_its_default_instead_of_going_silent() {
        let cfg = parse_config("sound_pause = \"\"\nsound_reset = \"\"\n").unwrap();
        assert_eq!(cfg.sound_pause, "purr");
        assert_eq!(cfg.sound_reset, "ping");
    }

    #[test]
    fn sound_names_map_to_codes_and_anything_unknown_is_silence() {
        assert_eq!(sound_code("glass"), 1);
        assert_eq!(sound_code("Glass"), 1);
        assert_eq!(sound_code(" ping "), 2);
        assert_eq!(sound_code("submarine"), 3);
        assert_eq!(sound_code("hero"), 4);
        assert_eq!(sound_code("pop"), 5);
        assert_eq!(sound_code("tink"), 6);
        assert_eq!(sound_code("bottle"), 7);
        assert_eq!(sound_code("basso"), 8);
        assert_eq!(sound_code("purr"), 9);
        assert_eq!(sound_code("morse"), 10);
        assert_eq!(sound_code("none"), 0);
        assert_eq!(sound_code(""), 0);
        assert_eq!(sound_code("bogus"), 0);
    }

    #[test]
    fn campaign_chips_are_capped_and_must_be_integers() {
        let text = "[campaigns]\na = 10\nb = \"20\"\nc = 30\nd = 0\ne = 40\nf = 50\ng = 60\nh = 70\ni = 80\nj = 90\nk = 100\n";
        let cfg = parse_config(text).unwrap();
        // `b` is a string and `d` is out of range, so neither becomes a chip; then the cap.
        assert_eq!(cfg.campaigns.len(), MAX_CAMPAIGNS);
        assert_eq!(cfg.campaigns[0].name, "a");
        assert_eq!(cfg.campaigns[1].name, "c");
    }
}
