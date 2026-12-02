//! Turns key presses into the names Hyprland binds take ("SUPER + SHIFT + K")
//! and back into something readable. Printable keys are named from the
//! physical key (the XKB keycode) as it reads on a US layout, which is what
//! Hyprland resolves binds against, so a press made while the Ukrainian
//! layout is active still records K rather than Л.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::i18n::{t, tf};

fn by_keycode() -> &'static HashMap<u32, String> {
    static MAP: OnceLock<HashMap<u32, String>> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut m = HashMap::new();
        for (i, c) in "1234567890".chars().enumerate() {
            m.insert(10 + i as u32, c.to_string());
        }
        for (start, row) in [(24, "QWERTYUIOP"), (38, "ASDFGHJKL"), (52, "ZXCVBNM")] {
            for (i, c) in row.chars().enumerate() {
                m.insert(start + i as u32, c.to_string());
            }
        }
        for (code, name) in [
            (9, "ESCAPE"), (20, "MINUS"), (21, "EQUAL"), (22, "BACKSPACE"), (23, "TAB"), (34, "BRACKETLEFT"),
            (35, "BRACKETRIGHT"), (36, "RETURN"), (47, "SEMICOLON"), (48, "APOSTROPHE"), (49, "GRAVE"),
            (51, "BACKSLASH"), (59, "COMMA"), (60, "PERIOD"), (61, "SLASH"), (65, "SPACE"), (95, "F11"),
            (96, "F12"), (107, "PRINT"), (110, "HOME"), (111, "UP"), (112, "PRIOR"), (113, "LEFT"),
            (114, "RIGHT"), (115, "END"), (116, "DOWN"), (117, "NEXT"), (118, "INSERT"), (119, "DELETE"),
        ] {
            m.insert(code, name.to_string());
        }
        for i in 0..10 {
            m.insert(67 + i, format!("F{}", i + 1));
        }
        m
    })
}

/// GDK key names that mean the same key whatever the layout.
fn by_name(name: &str) -> Option<&'static str> {
    Some(match name {
        "Return" | "KP_Enter" => "RETURN",
        "Escape" => "ESCAPE",
        "Tab" | "ISO_Left_Tab" => "TAB",
        "BackSpace" => "BACKSPACE",
        "Delete" => "DELETE",
        "Insert" => "INSERT",
        "Home" => "HOME",
        "End" => "END",
        "Page_Up" | "Prior" => "PRIOR",
        "Page_Down" | "Next" => "NEXT",
        "Left" => "LEFT",
        "Right" => "RIGHT",
        "Up" => "UP",
        "Down" => "DOWN",
        "Print" => "PRINT",
        _ => return None,
    })
}

pub fn is_modifier(name: &str) -> bool {
    matches!(
        name,
        "Shift_L" | "Shift_R" | "Control_L" | "Control_R" | "Alt_L" | "Alt_R" | "Meta_L" | "Meta_R" | "Super_L"
            | "Super_R" | "Hyper_L" | "Hyper_R" | "ISO_Level3_Shift" | "ISO_Level5_Shift" | "Caps_Lock"
            | "Num_Lock" | "Shift_Lock"
    )
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub sup: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

/// The key itself, without modifiers, from a GDK key name and the hardware
/// keycode. Empty for a bare modifier.
pub fn key_from_event(name: &str, keycode: u32) -> String {
    if is_modifier(name) {
        return String::new();
    }
    if name.starts_with("XF86") {
        return name.to_owned();
    }
    if let Some(k) = by_name(name) {
        return k.to_owned();
    }
    if let Some(k) = by_keycode().get(&keycode) {
        return k.clone();
    }
    if name.len() == 1 && name.chars().all(|c| c.is_ascii_alphanumeric()) {
        return name.to_ascii_uppercase();
    }
    if keycode > 0 {
        return format!("code:{keycode}");
    }
    String::new()
}

pub fn combo(mods: Mods, key: &str) -> String {
    if key.is_empty() {
        return String::new();
    }
    let mut parts = Vec::new();
    if mods.sup {
        parts.push("SUPER");
    }
    if mods.ctrl {
        parts.push("CTRL");
    }
    if mods.alt {
        parts.push("ALT");
    }
    if mods.shift {
        parts.push("SHIFT");
    }
    parts.push(key);
    parts.join(" + ")
}

const MODIFIER_ORDER: [&str; 4] = ["SUPER", "CTRL", "ALT", "SHIFT"];

fn modifier(word: &str) -> Option<&'static str> {
    let upper = word.to_uppercase();
    match upper.as_str() {
        "CONTROL" | "CTRL" => Some("CTRL"),
        "WIN" | "LOGO" | "MOD4" | "SUPER" => Some("SUPER"),
        "ALT" => Some("ALT"),
        "SHIFT" => Some("SHIFT"),
        _ => None,
    }
}

/// One spelling per combination, so "SUPER SHIFT + f" and "SUPER + SHIFT + F"
/// compare equal.
pub fn normalize(keys: &str) -> String {
    let mut mods: Vec<&str> = Vec::new();
    let mut key = String::new();
    for raw in keys.split('+') {
        let part = raw.trim();
        if part.is_empty() {
            continue;
        }
        // "SUPER SHIFT" is a run of modifiers; anything else in a part is the
        // key, spaces and all ("switch:on:Lid Switch").
        let words: Vec<&str> = part.split_whitespace().collect();
        if words.iter().all(|w| modifier(w).is_some()) {
            for w in words {
                let m = modifier(w).unwrap();
                if !mods.contains(&m) {
                    mods.push(m);
                }
            }
        } else {
            key = if part.starts_with("XF86") || part.contains(':') { part.to_owned() } else { part.to_uppercase() };
        }
    }
    let mut ordered: Vec<String> =
        MODIFIER_ORDER.iter().filter(|m| mods.contains(m)).map(|m| m.to_string()).collect();
    if !key.is_empty() {
        ordered.push(key);
    }
    ordered.join(" + ")
}

/// The modifiers and key of a normalized combination.
pub fn split(keys: &str) -> (Mods, String) {
    let n = normalize(keys);
    let mut m = Mods::default();
    let mut key = String::new();
    for p in n.split(" + ") {
        match p {
            "SUPER" => m.sup = true,
            "CTRL" => m.ctrl = true,
            "ALT" => m.alt = true,
            "SHIFT" => m.shift = true,
            other => key = other.to_owned(),
        }
    }
    (m, key)
}

fn pretty_name(upper: &str) -> Option<&'static str> {
    Some(match upper {
        "SUPER" => "Super",
        "SHIFT" => "Shift",
        "CTRL" | "CONTROL" => "Ctrl",
        "ALT" => "Alt",
        "RETURN" => "Enter",
        "SPACE" => "Space",
        "ESCAPE" => "Esc",
        "BACKSPACE" => "Backspace",
        "TAB" => "Tab",
        "DELETE" => "Delete",
        "INSERT" => "Insert",
        "HOME" => "Home",
        "END" => "End",
        "PRIOR" => "PgUp",
        "NEXT" => "PgDn",
        "LEFT" => "←",
        "RIGHT" => "→",
        "UP" => "↑",
        "DOWN" => "↓",
        "MINUS" => "-",
        "EQUAL" => "=",
        "COMMA" => ",",
        "PERIOD" => ".",
        "SLASH" => "/",
        "BACKSLASH" => "\\",
        "SEMICOLON" => ";",
        "APOSTROPHE" => "'",
        "GRAVE" => "`",
        "BRACKETLEFT" => "[",
        "BRACKETRIGHT" => "]",
        "PRINT" => "PrtSc",
        "XF86AUDIORAISEVOLUME" => "Volume up",
        "XF86AUDIOLOWERVOLUME" => "Volume down",
        "XF86AUDIOMUTE" => "Mute",
        "XF86AUDIOMICMUTE" => "Microphone",
        "XF86AUDIOPLAY" => "Play",
        "XF86AUDIOPAUSE" => "Pause",
        "XF86AUDIONEXT" => "Next",
        "XF86AUDIOPREV" => "Previous",
        "XF86MONBRIGHTNESSUP" => "Brightness up",
        "XF86MONBRIGHTNESSDOWN" => "Brightness down",
        "XF86CALCULATOR" => "Calculator",
        "MOUSE:272" => "Left mouse button",
        "MOUSE:273" => "Right mouse button",
        "MOUSE:274" => "Middle mouse button",
        "MOUSE_DOWN" => "Wheel down",
        "MOUSE_UP" => "Wheel up",
        _ => return None,
    })
}

/// "SUPER + SHIFT + RETURN" → "Super + Shift + Enter", translated.
pub fn pretty(keys: &str) -> String {
    let n = normalize(keys);
    let lower = n.to_lowercase();
    if lower.starts_with("switch:on:") {
        return tf("Switch “%1”: on", &[&n[10..]]);
    }
    if lower.starts_with("switch:off:") {
        return tf("Switch “%1”: off", &[&n[11..]]);
    }
    n.split(" + ")
        .filter(|p| !p.is_empty())
        .map(|part| {
            let mut upper = part.to_uppercase();
            if let Some(code) = upper.strip_prefix("CODE:").and_then(|c| c.parse::<u32>().ok()) {
                if let Some(k) = by_keycode().get(&code) {
                    upper = k.clone();
                }
            }
            match pretty_name(&upper) {
                Some(name) => t(name),
                None if upper.chars().count() == 1 => upper,
                None if by_keycode().values().any(|v| *v == upper) => upper,
                None => part.to_owned(),
            }
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes() {
        assert_eq!(normalize("SUPER SHIFT + f"), "SUPER + SHIFT + F");
        assert_eq!(normalize("shift + super + RETURN"), "SUPER + SHIFT + RETURN");
        assert_eq!(normalize("SUPER + code:10"), "SUPER + code:10");
        assert_eq!(normalize("switch:on:Lid Switch"), "switch:on:Lid Switch");
        assert_eq!(normalize("XF86AudioRaiseVolume"), "XF86AudioRaiseVolume");
        assert_eq!(normalize("CONTROL + WIN + a"), "SUPER + CTRL + A");
    }

    #[test]
    fn pretty_keys() {
        let _guard = crate::i18n::TEST_LOCK.lock().unwrap();
        crate::i18n::load("en");
        assert_eq!(pretty("SUPER + SHIFT + RETURN"), "Super + Shift + Enter");
        assert_eq!(pretty("SUPER + code:10"), "Super + 1");
        assert_eq!(pretty("SUPER + SLASH"), "Super + /");
        assert_eq!(pretty("SUPER + F11"), "Super + F11");
    }

    #[test]
    fn combo_uses_physical_key() {
        // Cyrillic ka is on the K key (keycode 45).
        let m = Mods { sup: true, shift: true, ..Default::default() };
        assert_eq!(combo(m, &key_from_event("Cyrillic_ka", 45)), "SUPER + SHIFT + K");
        assert_eq!(combo(Mods { sup: true, ..Default::default() }, &key_from_event("Return", 36)), "SUPER + RETURN");
        assert_eq!(key_from_event("Shift_L", 50), "");
        assert_eq!(key_from_event("XF86AudioMute", 121), "XF86AudioMute");
        assert_eq!(split("SUPER + ALT + L"), (Mods { sup: true, alt: true, ..Default::default() }, "L".into()));
    }
}
