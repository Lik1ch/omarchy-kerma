//! Omarchy's own settings, through the commands that own them (theme, font,
//! power, idle, language), keyboard layouts, sound and window layouts.
//! Everything here is safe to call from a background thread.

use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::Value;

use crate::backend::{Backend, Res};
use crate::i18n::{t, tf};
use crate::paths;
use crate::proc::{self, lines};
use crate::store::write_atomically;

/// A command's result as a change: its message on success, its error text
/// otherwise.
pub fn command(program: &str, args: &[&str], success: Option<String>) -> Res {
    command_timeout(program, args, 60_000, success)
}

pub fn command_timeout(program: &str, args: &[&str], timeout: u64, success: Option<String>) -> Res {
    let r = proc::run_timeout(program, args, timeout);
    if r.ok {
        Ok(success)
    } else if r.code.is_none() && !r.err.is_empty() && r.out.is_empty() {
        Err(r.err)
    } else {
        let err = r.err.trim();
        Err(tf("Could not run %1%2", &[program, &if err.is_empty() { String::new() } else { format!(":\n{err}") }]))
    }
}

// ---- Keyboard layouts ------------------------------------------------------

/// Layouts are named in their own language ("Deutsch", "Українська"), which
/// reads right whatever language the app is in.
pub const KNOWN_LAYOUTS: &[(&str, &str)] = &[
    ("us", "English (US)"), ("gb", "English (UK)"), ("ua", "Українська"), ("pl", "Polski"), ("de", "Deutsch"),
    ("fr", "Français"), ("es", "Español"), ("latam", "Español (Latinoamérica)"), ("it", "Italiano"),
    ("pt", "Português"), ("br", "Português (Brasil)"), ("cz", "Čeština"), ("sk", "Slovenčina"),
    ("hu", "Magyar"), ("ro", "Română"), ("bg", "Български"), ("by", "Беларуская"), ("ru", "Русский"),
    ("lt", "Lietuvių"), ("lv", "Latviešu"), ("ee", "Eesti"), ("fi", "Suomi"), ("se", "Svenska"),
    ("no", "Norsk bokmål"), ("dk", "Dansk"), ("is", "Íslenska"), ("nl", "Nederlands"), ("tr", "Türkçe"),
    ("gr", "Ελληνικά"), ("hr", "Hrvatski"), ("rs", "Српски"), ("si", "Slovenščina"), ("ie", "Gaeilge"),
    ("ge", "ქართული"), ("am", "Հայերեն"), ("az", "Azərbaycan"), ("kz", "Қазақ тілі"), ("uz", "Oʻzbek"),
    ("il", "עברית"), ("ara", "العربية"), ("ir", "فارسی"), ("pk", "اردو"), ("in", "हिन्दी"), ("bd", "বাংলা"),
    ("lk", "සිංහල"), ("th", "ไทย"), ("vn", "Tiếng Việt"), ("id", "Bahasa Indonesia"), ("my", "Bahasa Melayu"),
    ("ph", "Filipino"), ("ke", "Kiswahili"), ("jp", "日本語"), ("kr", "한국어"), ("cn", "中文（中国）"),
    ("tw", "中文（台灣）"),
];

pub fn layout_name(code: &str) -> String {
    KNOWN_LAYOUTS.iter().find(|(c, _)| *c == code).map(|(_, n)| n.to_string()).unwrap_or_else(|| code.to_owned())
}

fn read_key_values(path: &PathBuf) -> HashMap<String, String> {
    let re = regex::Regex::new(r##"^\s*(\w+)\s*=\s*"?([^"#]*?)"?\s*$"##).unwrap();
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| re.captures(l).map(|c| (c[1].to_owned(), c[2].to_owned())))
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub code: String,
    pub variant: String,
}

fn layouts_file() -> PathBuf {
    paths::config_home().join("omarchy/keyboard-layouts")
}

pub fn layouts() -> Vec<Layout> {
    let mut values = read_key_values(&layouts_file());
    if values.get("XKBLAYOUT").is_none_or(|v| v.is_empty()) {
        values = read_key_values(&PathBuf::from("/etc/vconsole.conf"));
    }
    let codes = values.get("XKBLAYOUT").cloned().unwrap_or_else(|| "us".into());
    let variants: Vec<String> = values.get("XKBVARIANT").cloned().unwrap_or_default().split(',').map(str::to_owned).collect();
    codes
        .split(',')
        .enumerate()
        .filter(|(_, c)| !c.trim().is_empty())
        .map(|(i, c)| Layout { code: c.trim().into(), variant: variants.get(i).map(|v| v.trim().to_owned()).unwrap_or_default() })
        .collect()
}

/// Omarchy reads the layouts from this file (default/hypr/keyboard.lua), so
/// writing it keeps Omarchy's own handling, like non-Latin ordering.
pub fn set_layouts(b: &Backend, list: &[Layout]) -> Res {
    let valid = regex::Regex::new("^[A-Za-z0-9_-]*$").unwrap();
    let list: Vec<&Layout> =
        list.iter().filter(|l| !l.code.is_empty() && valid.is_match(&l.code) && valid.is_match(&l.variant)).collect();
    if list.is_empty() {
        return Err(t("At least one layout is needed."));
    }
    let codes: Vec<&str> = list.iter().map(|l| l.code.as_str()).collect();
    let variants: Vec<&str> = list.iter().map(|l| l.variant.as_str()).collect();
    let content = format!("XKBLAYOUT={}\nXKBVARIANT={}\n", codes.join(","), variants.join(","));
    write_atomically(&layouts_file(), content.as_bytes())?;
    b.hyprctl(&["reload", "config-only"]);
    Ok(Some(t("Layouts saved")))
}

pub fn layout_switch(b: &Backend) -> String {
    b.option_str("input:kb_options").split(',').find(|p| p.starts_with("grp:")).unwrap_or("").to_owned()
}

pub fn set_layout_switch(b: &mut Backend, grp: &str) -> Res {
    let mut parts: Vec<String> =
        b.option_str("input:kb_options").split(',').filter(|p| !p.is_empty() && !p.starts_with("grp:")).map(str::to_owned).collect();
    if !grp.is_empty() {
        parts.push(grp.to_owned());
    }
    b.set_option("input:kb_options", Value::String(parts.join(",")))
}

// ---- Omarchy -----------------------------------------------------------------

pub fn themes() -> Vec<String> {
    lines(&proc::run("omarchy", &["theme", "list"]).out)
}
pub fn current_theme() -> String {
    proc::run("omarchy", &["theme", "current"]).out.trim().to_owned()
}
pub fn set_theme(name: &str) -> Res {
    command("omarchy", &["theme", "set", name], Some(tf("Theme “%1” applied", &[name])))
}
pub fn fonts() -> Vec<String> {
    lines(&proc::run("omarchy", &["font", "list"]).out)
}
pub fn current_font() -> String {
    proc::run("omarchy", &["font", "current"]).out.trim().to_owned()
}
pub fn set_font(name: &str) -> Res {
    command("omarchy", &["font", "set", name], Some(tf("Font “%1” applied", &[name])))
}
pub fn next_background() -> Res {
    command("omarchy", &["theme", "bg", "next"], None)
}
pub fn open_background_switcher() {
    proc::spawn("omarchy", &["theme", "bg-switcher"]);
}

pub fn nightlight() -> bool {
    serde_json::from_str::<Value>(&proc::run("omarchy", &["toggle", "nightlight", "--status"]).out)
        .ok()
        .and_then(|v| v.get("enabled").and_then(Value::as_bool))
        .unwrap_or(false)
}
pub fn set_nightlight(on: bool) -> Res {
    if on == nightlight() {
        return Ok(None);
    }
    command("omarchy", &["toggle", "nightlight"], Some(if on { t("Night light on") } else { t("Night light off") }))
}

#[derive(Debug, Clone)]
pub struct PowerProfile {
    pub name: String,
    pub title: String,
    pub active: bool,
}

pub fn power_profiles() -> Vec<PowerProfile> {
    lines(&proc::run("omarchy", &["powerprofiles", "list", "--active-state"]).out)
        .iter()
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            let name = f.first().copied().unwrap_or("").to_owned();
            let title = match name.as_str() {
                "power-saver" => t("Power saver"),
                "balanced" => t("Balanced"),
                "performance" => t("Performance"),
                other => other.to_owned(),
            };
            PowerProfile { name, title, active: f.get(1) == Some(&"1") }
        })
        .collect()
}
pub fn set_power_profile(name: &str) -> Res {
    command("omarchy", &["powerprofiles", "set", "autodetect", name], Some(t("Power profile changed")))
}

fn shell_json() -> PathBuf {
    paths::config_home().join("omarchy/shell.json")
}

pub fn idle_setting(key: &str) -> Option<i64> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(shell_json()).ok()?).ok()?;
    v.get("idle")?.get(key)?.as_i64()
}

/// Changes one value in shell.json and keeps the rest as the user wrote
/// it, key order included.
pub fn set_idle_setting(key: &str, seconds: i64) -> Res {
    if !["lock", "screensaver"].contains(&key) {
        return Ok(None);
    }
    let path = shell_json();
    let text = std::fs::read_to_string(&path).unwrap_or_else(|_| "{}".into());
    let mut v: Value = serde_json::from_str(&text).map_err(|e| tf("Could not change shell.json:\n%1", &[&e.to_string()]))?;
    let obj = v.as_object_mut().ok_or_else(|| tf("Could not change shell.json:\n%1", &["not an object"]))?;
    let idle = obj.entry("idle").or_insert_with(|| Value::Object(Default::default()));
    if !idle.is_object() {
        *idle = Value::Object(Default::default());
    }
    idle[key] = Value::from(seconds);
    write_atomically(&path, (serde_json::to_string_pretty(&v).unwrap() + "\n").as_bytes())?;
    Ok(None)
}

#[derive(Debug, Clone)]
pub struct Language {
    pub name: String,
    pub code: String,
}

pub fn languages() -> Vec<Language> {
    lines(&proc::run("omarchy", &["language", "list"]).out)
        .iter()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() >= 2).then(|| Language { name: f[0].into(), code: f[1].into() })
        })
        .collect()
}
pub fn current_language() -> String {
    proc::run("omarchy", &["language"]).out.trim().to_owned()
}
pub fn set_language(code: &str) -> Res {
    command("omarchy", &["language", code], Some(t("Omarchy language changed")))
}

pub fn omarchy_toggle(name: &str) -> Res {
    let args: &[&str] = match name {
        "dnd" => &["toggle", "notification", "silencing"],
        "idle" => &["toggle", "idle"],
        "gaps" => &["hyprland", "window", "gaps", "toggle"],
        "bar" => &["toggle", "bar"],
        "touchpad" => &["toggle", "touchpad"],
        _ => return Ok(None),
    };
    command("omarchy", args, None)
}

pub fn system_info() -> String {
    let version = proc::run("omarchy", &["version"]).out.trim().to_owned();
    let kernel = proc::run("uname", &["-r"]).out.trim().to_owned();
    let host = proc::run("uname", &["-n"]).out.trim().to_owned();
    tf("Omarchy %1 · kernel %2 · %3", &[&version, &kernel, &host])
}

// ---- Sound -------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct AudioDevice {
    pub index: u64,
    pub name: String,
    pub title: String,
    pub volume: i64,
    pub mute: bool,
    pub default: bool,
}

pub fn parse_audio(json_text: &str, default: &str, sink: bool) -> Vec<AudioDevice> {
    let Ok(Value::Array(all)) = serde_json::from_str::<Value>(json_text) else { return Vec::new() };
    all.iter()
        .filter_map(|d| {
            let name = d.get("name")?.as_str()?.to_owned();
            // Monitors of outputs are not microphones.
            if !sink && name.ends_with(".monitor") {
                return None;
            }
            let volume = volume_percent(d);
            Some(AudioDevice {
                index: d.get("index").and_then(Value::as_u64).unwrap_or(0),
                title: d.get("description").and_then(Value::as_str).unwrap_or(&name).to_owned(),
                volume,
                mute: d.get("mute").and_then(Value::as_bool).unwrap_or(false),
                default: name == default,
                name,
            })
        })
        .collect()
}

/// The first channel's volume, in percent.
fn volume_percent(d: &Value) -> i64 {
    d.get("volume")
        .and_then(Value::as_object)
        .and_then(|ch| ch.values().next())
        .and_then(|c| c.get("value_percent"))
        .and_then(Value::as_str)
        .and_then(|p| p.trim_end_matches('%').trim().parse().ok())
        .unwrap_or(0)
}

/// A program playing sound right now (a PipeWire stream).
#[derive(Debug, Clone)]
pub struct AudioStream {
    pub index: u64,
    pub title: String,
    pub detail: String,
    pub icon: String,
    pub sink: u64,
    pub volume: i64,
    pub mute: bool,
}

pub fn parse_streams(json_text: &str) -> Vec<AudioStream> {
    let Ok(Value::Array(all)) = serde_json::from_str::<Value>(json_text) else { return Vec::new() };
    all.iter()
        .filter_map(|d| {
            let props = d.get("properties")?;
            let prop = |k: &str| props.get(k).and_then(Value::as_str).unwrap_or("").trim().to_owned();
            // Event sounds and peak meters come and go in a blink.
            if prop("media.role") == "event" || prop("application.id") == "org.PulseAudio.pavucontrol" {
                return None;
            }
            let mut title = prop("application.name");
            if title.is_empty() {
                title = prop("application.process.binary");
            }
            if title.is_empty() {
                title = prop("node.name");
            }
            let media = prop("media.name");
            let detail = if media == title || media.starts_with("audio stream") || media == "Playback" { String::new() } else { media };
            Some(AudioStream {
                index: d.get("index")?.as_u64()?,
                title,
                detail,
                icon: prop("application.icon_name"),
                sink: d.get("sink").and_then(Value::as_u64).unwrap_or(0),
                volume: volume_percent(d),
                mute: d.get("mute").and_then(Value::as_bool).unwrap_or(false),
            })
        })
        .collect()
}

pub fn audio_streams() -> Vec<AudioStream> {
    parse_streams(&proc::run("pactl", &["-f", "json", "list", "sink-inputs"]).out)
}
pub fn set_stream_volume(index: u64, percent: i64) {
    proc::run("pactl", &["set-sink-input-volume", &index.to_string(), &format!("{percent}%")]);
}
pub fn set_stream_mute(index: u64, mute: bool) {
    proc::run("pactl", &["set-sink-input-mute", &index.to_string(), if mute { "1" } else { "0" }]);
}
pub fn move_stream(index: u64, sink: &str) {
    proc::run("pactl", &["move-sink-input", &index.to_string(), sink]);
}

/// A sound card and the ways it can work (profiles): a Bluetooth headset
/// either plays good sound or works as a headset with a microphone.
#[derive(Debug, Clone)]
pub struct AudioCard {
    pub name: String,
    pub title: String,
    pub bluetooth: bool,
    /// (name, description), only the ones that can be used now.
    pub profiles: Vec<(String, String)>,
    pub active: String,
}

pub fn parse_cards(json_text: &str) -> Vec<AudioCard> {
    let Ok(Value::Array(all)) = serde_json::from_str::<Value>(json_text) else { return Vec::new() };
    all.iter()
        .filter_map(|c| {
            let name = c.get("name")?.as_str()?.to_owned();
            let props = c.get("properties");
            let prop = |k: &str| props.and_then(|p| p.get(k)).and_then(Value::as_str).unwrap_or("").to_owned();
            let mut profiles: Vec<(String, String, i64)> = c
                .get("profiles")?
                .as_object()?
                .iter()
                .filter(|(_, p)| p.get("available").and_then(Value::as_bool).unwrap_or(true))
                .map(|(n, p)| {
                    let desc = p.get("description").and_then(Value::as_str).unwrap_or(n).to_owned();
                    (n.clone(), desc, p.get("priority").and_then(Value::as_i64).unwrap_or(0))
                })
                .collect();
            profiles.sort_by_key(|p| (p.0 == "off", -p.2));
            let title = match prop("device.description") {
                d if d.is_empty() => name.clone(),
                d => d,
            };
            Some(AudioCard {
                title,
                bluetooth: prop("device.bus") == "bluetooth",
                active: c.get("active_profile").and_then(Value::as_str).unwrap_or("").to_owned(),
                profiles: profiles.into_iter().map(|(n, d, _)| (n, d)).collect(),
                name,
            })
        })
        // A choice of one is no choice.
        .filter(|c| c.profiles.iter().filter(|p| p.0 != "off").count() > 1)
        .collect()
}

pub fn audio_cards() -> Vec<AudioCard> {
    parse_cards(&proc::run("pactl", &["-f", "json", "list", "cards"]).out)
}
pub fn set_card_profile(card: &str, profile: &str) -> Res {
    command("pactl", &["set-card-profile", card, profile], None)
}

pub fn audio_devices(sink: bool) -> Vec<AudioDevice> {
    let def = proc::run("pactl", &[if sink { "get-default-sink" } else { "get-default-source" }]).out.trim().to_owned();
    parse_audio(&proc::run("pactl", &["-f", "json", "list", if sink { "sinks" } else { "sources" }]).out, &def, sink)
}
pub fn set_default_audio(sink: bool, name: &str) {
    proc::run("pactl", &[if sink { "set-default-sink" } else { "set-default-source" }, name]);
}
pub fn set_audio_volume(sink: bool, name: &str, percent: i64) {
    proc::run("pactl", &[if sink { "set-sink-volume" } else { "set-source-volume" }, name, &format!("{percent}%")]);
}
pub fn set_audio_mute(sink: bool, name: &str, mute: bool) {
    proc::run("pactl", &[if sink { "set-sink-mute" } else { "set-source-mute" }, name, if mute { "1" } else { "0" }]);
}

// ---- Window layouts ----------------------------------------------------------

pub fn layouts_dir() -> PathBuf {
    paths::state_home().join("omarchy/workspace-layouts")
}

pub fn workspace_layout() -> String {
    proc::run("omarchy", &["hyprland", "workspace", "layout", "default"]).out.trim().to_owned()
}

#[derive(Debug, Clone)]
pub struct WorkspaceOverride {
    pub workspace: i64,
    pub mode: String,
}

pub fn workspace_overrides() -> Vec<WorkspaceOverride> {
    let re = regex::Regex::new(r#"mode\s*=\s*"([a-z]+)""#).unwrap();
    let mut list: Vec<WorkspaceOverride> = std::fs::read_dir(layouts_dir())
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let ws: i64 = name.strip_suffix(".lua")?.parse().ok()?;
            let text = std::fs::read_to_string(e.path()).ok()?;
            Some(WorkspaceOverride { workspace: ws, mode: re.captures(&text).map(|c| c[1].to_owned()).unwrap_or_default() })
        })
        .collect();
    list.sort_by_key(|o| o.workspace);
    list
}

/// Omarchy's own command sets the default and keeps busy workspaces as they
/// are; "everywhere" then drops every per-workspace layout too.
pub fn set_window_layout(layout: &str, everywhere: bool) -> Res {
    if !crate::bindings::ALL_LAYOUTS.contains(&layout) {
        return Ok(None);
    }
    let done = Some(t("Window layout changed"));
    let r = command("omarchy", &["hyprland", "workspace", "layout", "default", layout], None);
    r?;
    if everywhere {
        for o in workspace_overrides() {
            let _ = std::fs::remove_file(layouts_dir().join(format!("{}.lua", o.workspace)));
        }
        refresh_layouts();
    }
    Ok(done)
}

fn refresh_layouts() {
    proc::run("omarchy-restart-hyprctl", &[]);
    proc::run("omarchy-shell", &["-q", "omarchy.workspaces", "refresh"]);
    proc::run("omarchy-shell", &["-q", "omarchy.dock", "refresh"]);
}

pub fn clear_workspace_override(workspace: i64) -> Res {
    let _ = std::fs::remove_file(layouts_dir().join(format!("{workspace}.lua")));
    refresh_layouts();
    Ok(Some(tf("Workspace %1 now uses the common layout", &[&workspace.to_string()])))
}

pub fn open_terminal(command_line: &str) -> Res {
    if proc::spawn("omarchy-launch-floating-terminal-with-presentation", &[command_line]) {
        Ok(None)
    } else {
        Err(t("Could not open a terminal"))
    }
}

pub fn open_path(path: &std::path::Path) {
    proc::spawn("xdg-open", &[&path.to_string_lossy()]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pactl() {
        let text = r#"[{"name":"alsa_output.pci","description":"Speakers","mute":false,
            "volume":{"front-left":{"value":39321,"value_percent":"60%","db":"-13 dB"}}},
            {"name":"alsa_output.pci.monitor","description":"Monitor of Speakers","mute":true,"volume":{}}]"#;
        let sinks = parse_audio(text, "alsa_output.pci", true);
        assert_eq!(sinks.len(), 2);
        assert_eq!(sinks[0].volume, 60);
        assert!(sinks[0].default);
        let sources = parse_audio(text, "", false);
        assert_eq!(sources.len(), 1);
    }

    #[test]
    fn parses_streams_and_cards() {
        let streams = r#"[{"index":42,"sink":3,"mute":false,
            "volume":{"front-left":{"value_percent":"75%"}},
            "properties":{"application.name":"Firefox","media.name":"YouTube","application.icon_name":"firefox"}},
            {"index":43,"sink":3,"mute":false,"volume":{},"properties":{"media.role":"event","application.name":"bell"}}]"#;
        let s = parse_streams(streams);
        assert_eq!(s.len(), 1);
        assert_eq!((s[0].index, s[0].sink, s[0].volume), (42, 3, 75));
        assert_eq!(s[0].detail, "YouTube");

        let cards = r#"[{"name":"bluez_card.X","active_profile":"a2dp-sink",
            "properties":{"device.description":"Buds","device.bus":"bluetooth"},
            "profiles":{"off":{"description":"Off","priority":0,"available":true},
                "a2dp-sink":{"description":"High Fidelity Playback (A2DP Sink)","priority":40,"available":true},
                "headset-head-unit":{"description":"Headset Head Unit (HSP/HFP)","priority":30,"available":true},
                "bad":{"description":"Unplugged","priority":99,"available":false}}},
            {"name":"single","active_profile":"x","properties":{},
            "profiles":{"off":{"description":"Off"},"x":{"description":"X"}}}]"#;
        let c = parse_cards(cards);
        assert_eq!(c.len(), 1);
        assert!(c[0].bluetooth);
        let names: Vec<&str> = c[0].profiles.iter().map(|p| p.0.as_str()).collect();
        assert_eq!(names, ["a2dp-sink", "headset-head-unit", "off"]);
    }
}
