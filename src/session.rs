//! The session log: one JSON line per finished work interval.
//!
//! Tracking must never be able to kill the timer, so every failure comes back as one line the
//! panel can show instead of a crash.

use std::io::Write;
use std::time::UNIX_EPOCH;

use crate::state::State;

/// Append one finished work interval. Returns "" on success, or a one-line problem.
pub fn log_session(s: &State) -> String {
    let path = s.log_path.as_str();
    if path.is_empty() {
        return "no session log path".to_string();
    }
    let Some(dir) = std::path::Path::new(path).parent() else {
        return format!("session log path has no parent: {path}");
    };
    if !dir.as_os_str().is_empty() && std::fs::create_dir_all(dir).is_err() {
        return format!("cannot create {}", dir.display());
    }
    let line = format!(
        "{{\"at\":\"{}\",\"campaign\":\"{}\",\"minutes\":{},\"goal\":\"{}\"}}\n",
        rfc3339_now(),
        escape_json(&s.campaign),
        s.work_min,
        escape_json(&s.cfg.goal),
    );
    match std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut f| f.write_all(line.as_bytes()))
    {
        Ok(()) => String::new(),
        Err(_) => format!("cannot append to {path}"),
    }
}

/// The current wall clock as RFC3339 with microseconds in UTC, e.g.
/// `2026-12-31T11:33:06.940332Z` — the shape the original's `format_rfc3339` produces.
pub fn rfc3339_now() -> String {
    rfc3339(UNIX_EPOCH.elapsed().map(|d| d.as_micros()).unwrap_or(0))
}

/// Microseconds since the epoch to RFC3339 UTC with microseconds.
pub fn rfc3339(micros_since_epoch: u128) -> String {
    let secs = (micros_since_epoch / 1_000_000) as i64;
    let micros = (micros_since_epoch % 1_000_000) as u32;
    let (y, mo, d, h, mi, s) = civil_from_unix(secs);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}.{micros:06}Z")
}

/// Days-from-civil and back: Howard Hinnant's algorithm, which is exact for every date the
/// wall clock can report and needs no calendar crate.
fn civil_from_unix(secs: i64) -> (i64, u32, u32, u32, u32, u32) {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (h, mi, s) = (
        (rem / 3600) as u32,
        ((rem % 3600) / 60) as u32,
        (rem % 60) as u32,
    );
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d, h, mi, s)
}

/// Minimal JSON string escaping, so a goal with a quote cannot produce a broken log line.
fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_look_like_the_ones_the_original_writes() {
        // 2026-12-31T11:33:06.940332Z
        let us = 1_798_716_786_940_332_u128;
        assert_eq!(rfc3339(us), "2026-12-31T11:33:06.940332Z");
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00.000000Z");
        // A leap day, to keep the calendar maths honest.
        assert_eq!(rfc3339(951_782_400 * 1_000_000), "2000-02-29T00:00:00.000000Z");
    }

    #[test]
    fn a_goal_with_a_quote_still_produces_valid_json() {
        assert_eq!(escape_json("a\"b"), "a\\\"b");
        assert_eq!(escape_json("plain"), "plain");
    }
}
