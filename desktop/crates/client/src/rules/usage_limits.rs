use jiff::tz::TimeZone;
use minicode_protocol::sessions::UsageLimit;
use serde::Serialize;

use super::time::{ClockFormat, DateText, format_clock, format_date, local_day};

pub fn format_reset_duration(ms: i64) -> String {
    if ms <= 0 {
        return "now".into();
    }
    let minutes = ms / 60_000;
    let hours = minutes / 60;
    if hours >= 24 {
        let days = hours / 24;
        let rest = hours % 24;
        if rest > 0 {
            format!("{days}d {rest}h")
        } else {
            format!("{days}d")
        }
    } else if hours > 0 {
        let rest = minutes % 60;
        if rest > 0 {
            format!("{hours}h {rest}m")
        } else {
            format!("{hours}h")
        }
    } else {
        format!("{minutes}m")
    }
}

pub fn format_usage_limit_reset(
    resets_at: i64,
    now: i64,
    clock: ClockFormat,
    tz: &TimeZone,
    text: &dyn DateText,
) -> String {
    let time = format_clock(resets_at, clock, tz, text);
    let when = if local_day(resets_at, tz) == local_day(now, tz) {
        time
    } else {
        format!("{}, {time}", format_date(resets_at, now, tz, text))
    };
    format!("{when} · in {}", format_reset_duration(resets_at - now))
}

pub const ACCOUNT_BLOCKED_NOTICE: &str =
    "The account refused this turn. It won't continue by itself.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageLimitNotice {
    pub waiting: bool,
    pub text: String,
    pub blocked: bool,
}

pub fn usage_limit_notice(
    limit: &UsageLimit,
    now: i64,
    clock: ClockFormat,
    tz: &TimeZone,
    text: &dyn DateText,
) -> UsageLimitNotice {
    if limit.account_block.is_some() {
        return UsageLimitNotice {
            waiting: false,
            text: ACCOUNT_BLOCKED_NOTICE.to_owned(),
            blocked: true,
        };
    }
    let waiting = limit.resets_at.is_some_and(|at| at > now);
    let sentence = match limit.resets_at {
        None => "The turn stopped here. Reset time unknown.".to_owned(),
        Some(at) if waiting => format!(
            "The turn stopped here. The window resets {}.",
            format_usage_limit_reset(at, now, clock, tz, text)
        ),
        Some(_) => "The turn stopped here. The window has reset.".to_owned(),
    };
    UsageLimitNotice {
        waiting,
        text: sentence,
        blocked: false,
    }
}
