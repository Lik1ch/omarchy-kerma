//! Date and time: the time zone, network time and the bar clock's format.

use serde_json::Value;

use crate::backend::Res;
use crate::i18n::{t, tf};
use crate::paths;
use crate::proc::{self, lines};
use crate::store::write_atomically;
use crate::system::command;

/// Bar clock formats: Qt's format for the bar, strftime's for the example.
pub const FORMATS: &[(&str, &str)] = &[
    ("dddd HH:mm", "%A %H:%M"),
    ("dddd h:mm AP", "%A %-I:%M %p"),
    ("HH:mm", "%H:%M"),
    ("h:mm AP", "%-I:%M %p"),
    ("ddd d MMM HH:mm", "%a %-d %b %H:%M"),
    ("ddd d MMM h:mm AP", "%a %-d %b %-I:%M %p"),
    ("dddd HH:mm:ss", "%A %H:%M:%S"),
];

pub struct TimeState {
    pub zone: String,
    pub ntp: bool,
    pub synced: bool,
}

pub fn parse_timedatectl(text: &str) -> TimeState {
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).unwrap_or("").trim().to_owned();
    TimeState { zone: get("Timezone"), ntp: get("NTP") == "yes", synced: get("NTPSynchronized") == "yes" }
}

pub fn state() -> TimeState {
    parse_timedatectl(&proc::run("timedatectl", &["show"]).out)
}

pub fn zones() -> Vec<String> {
    lines(&proc::run("timedatectl", &["list-timezones"]).out)
}

pub fn set_zone(zone: &str) -> Res {
    if zone.is_empty() || !zone.chars().all(|c| c.is_ascii_alphanumeric() || "/_+-".contains(c)) {
        return Ok(None);
    }
    let r = command("timedatectl", &["set-timezone", zone], Some(tf("Time zone: %1", &[zone])));
    if r.is_ok() {
        proc::run_timeout("omarchy-shell", &["-q", "omarchy.clock", "refresh"], 5_000);
    }
    r
}

pub fn set_ntp(on: bool) -> Res {
    command("timedatectl", &["set-ntp", if on { "true" } else { "false" }], None)
}

/// What a strftime format shows right now, in the user's language.
/// Languages without AM/PM words (Ukrainian) borrow the English ones, so
/// a 12-hour clock reads as one.
pub fn example(fmt: &str) -> String {
    let mut fmt = fmt.to_owned();
    if fmt.contains("%p") && proc::run("date", &["+%p"]).out.trim().is_empty() {
        let marker = if proc::run("date", &["+%H"]).out.trim().parse::<u32>().unwrap_or(0) < 12 { "AM" } else { "PM" };
        fmt = fmt.replace("%p", marker);
    }
    proc::run("date", &[&format!("+{fmt}")]).out.trim().to_owned()
}

fn shell_json() -> std::path::PathBuf {
    paths::config_home().join("omarchy/shell.json")
}

/// The bar clock entry, wherever it sits on the bar.
fn clock_entry(v: &mut Value) -> Option<&mut serde_json::Map<String, Value>> {
    let layout = v.get_mut("bar")?.get_mut("layout")?.as_object_mut()?;
    for section in layout.values_mut() {
        for item in section.as_array_mut()?.iter_mut() {
            if item.as_str() == Some("omarchy.clock") {
                *item = serde_json::json!({ "id": "omarchy.clock" });
            }
            if item.get("id").and_then(Value::as_str) == Some("omarchy.clock") {
                return item.as_object_mut();
            }
        }
    }
    None
}

pub fn clock_format() -> Option<String> {
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(shell_json()).ok()?).ok()?;
    Some(clock_entry(&mut v)?.get("format").and_then(Value::as_str).unwrap_or("dddd HH:mm").to_owned())
}

/// Sets the format, and the vertical bar's to match 12 or 24 hours.
pub fn with_format(mut v: Value, format: &str) -> Option<Value> {
    let entry = clock_entry(&mut v)?;
    entry.insert("format".into(), Value::from(format));
    let vertical = if format.contains('h') && !format.contains('H') { "h\n—\nmm" } else { "HH\n—\nmm" };
    entry.insert("verticalFormat".into(), Value::from(vertical));
    Some(v)
}

pub fn set_clock_format(format: &str) -> Res {
    let path = shell_json();
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&text).map_err(|e| tf("Could not change shell.json:\n%1", &[&e.to_string()]))?;
    let v = with_format(v, format).ok_or_else(|| t("The clock is not on the bar."))?;
    write_atomically(&path, (serde_json::to_string_pretty(&v).unwrap() + "\n").as_bytes())?;
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_time_and_sets_format() {
        let s = parse_timedatectl("Timezone=Europe/Kyiv\nNTP=yes\nNTPSynchronized=no\n");
        assert_eq!(s.zone, "Europe/Kyiv");
        assert!(s.ntp && !s.synced);
        let v = json!({"bar": {"layout": {"left": ["omarchy.workspaces"], "center": ["omarchy.clock"]}}});
        let v = with_format(v, "h:mm AP").unwrap();
        assert_eq!(v["bar"]["layout"]["center"][0]["format"], "h:mm AP");
        assert_eq!(v["bar"]["layout"]["center"][0]["verticalFormat"], "h\n—\nmm");
        assert!(with_format(json!({"bar": {"layout": {"left": []}}}), "HH:mm").is_none());
    }
}
