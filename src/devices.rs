//! Touchpad gestures and settings for single mice and touchpads.
//! Gestures replace Omarchy's own (gestures.lua) one at a time: the default
//! is unset first, as Hyprland refuses two gestures on the same fingers and
//! direction. Devices get their own hl.device() block.

use serde_json::{json, Map, Value};

use crate::backend::{Backend, Res};
use crate::i18n::t;
use crate::store::{lua_number, lua_string};

/// Omarchy's gestures: (fingers, direction, what it does by default).
pub const GESTURES: &[(u8, &str, &str)] = &[
    (3, "left", "ws-prev"),
    (3, "right", "ws-next"),
    (3, "up", "console"),
    (3, "down", "menu"),
    (4, "left", "move-prev"),
    (4, "right", "move-next"),
    (4, "down", "fullscreen"),
];

/// Actions a gesture can take, in the order offered.
pub const ACTIONS: &[&str] = &["ws-prev", "ws-next", "move-prev", "move-next", "fullscreen", "float", "close", "menu", "console", "off"];

pub fn action_lua(action: &str) -> Option<&'static str> {
    Some(match action {
        "ws-prev" => r#"function() hl.dispatch(hl.dsp.focus({ workspace = "r-1" })) end"#,
        "ws-next" => r#"function() hl.dispatch(hl.dsp.focus({ workspace = "r+1" })) end"#,
        "move-prev" => r#"function() hl.dispatch(hl.dsp.window.move({ workspace = "r-1" })) end"#,
        "move-next" => r#"function() hl.dispatch(hl.dsp.window.move({ workspace = "r+1" })) end"#,
        "fullscreen" => r#""fullscreen""#,
        "float" => r#""float""#,
        "close" => r#""close""#,
        "menu" => r#"function() hl.dispatch(hl.dsp.global("omarchy:menu.root")) end"#,
        "console" => r#""special", workspace_name = "qconsole""#,
        _ => return None,
    })
}

pub fn action_title(action: &str) -> String {
    match action {
        "ws-prev" => t("Previous workspace"),
        "ws-next" => t("Next workspace"),
        "move-prev" => t("Move the window to the previous workspace"),
        "move-next" => t("Move the window to the next workspace"),
        "fullscreen" => t("Fullscreen"),
        "float" => t("Floating"),
        "close" => t("Close the window"),
        "menu" => t("Omarchy menu"),
        "console" => t("AI console"),
        "off" => t("Nothing"),
        other => other.to_owned(),
    }
}

pub fn gesture_key(fingers: u8, direction: &str) -> String {
    format!("{fingers} {direction}")
}

pub fn gestures_lua(overrides: &Map<String, Value>) -> Vec<String> {
    let mut lines = Vec::new();
    for (fingers, direction, default) in GESTURES {
        let Some(action) = overrides.get(&gesture_key(*fingers, direction)).and_then(Value::as_str) else { continue };
        if action == *default || !(ACTIONS.contains(&action)) {
            continue;
        }
        let spot = format!("fingers = {fingers}, direction = {}", lua_string(direction));
        lines.push(format!("if _G.omarchy_default_gestures ~= false then hl.gesture({{ {spot}, action = \"unset\" }}) end"));
        if let Some(a) = action_lua(action) {
            lines.push(format!("hl.gesture({{ {spot}, action = {a} }})"));
        }
    }
    lines
}

/// One device's own settings; absent keys follow the general ones.
pub fn device_lua(name: &str, d: &Value) -> String {
    let mut fields = vec![format!("name = {}", lua_string(name))];
    if let Some(s) = d.get("sensitivity").and_then(Value::as_f64) {
        fields.push(format!("sensitivity = {}", lua_number(s.clamp(-1.0, 1.0))));
    }
    if let Some(a) = d.get("accel_profile").and_then(Value::as_str).filter(|a| ["flat", "adaptive"].contains(a)) {
        fields.push(format!("accel_profile = {}", lua_string(a)));
    }
    for key in ["natural_scroll", "left_handed"] {
        if let Some(b) = d.get(key).and_then(Value::as_bool) {
            fields.push(format!("{key} = {b}"));
        }
    }
    if fields.len() == 1 {
        return String::new();
    }
    format!("hl.device({{ {} }})", fields.join(", "))
}

/// A mouse or touchpad plugged in now.
#[derive(Debug, Clone)]
pub struct Pointer {
    pub name: String,
    pub touchpad: bool,
}

pub fn parse_pointers(json: &str) -> Vec<Pointer> {
    let Ok(v) = serde_json::from_str::<Value>(json) else { return Vec::new() };
    v.get("mice")
        .and_then(Value::as_array)
        .map(|mice| {
            mice.iter()
                .filter_map(|m| m.get("name").and_then(Value::as_str))
                // Virtual pointers (remote desktop, tools) and the pointer half
                // of a keyboard are not devices to tune.
                .filter(|n| !n.contains("virtual") && !n.contains("keyboard"))
                .map(|n| Pointer { name: n.to_owned(), touchpad: n.contains("touchpad") })
                .collect()
        })
        .unwrap_or_default()
}

impl Backend {
    pub fn gesture_overrides(&self) -> Map<String, Value> {
        self.store.data.get("gestures").and_then(Value::as_object).cloned().unwrap_or_default()
    }

    pub fn set_gesture(&mut self, fingers: u8, direction: &str, action: &str) -> Res {
        let previous = self.store.data.clone();
        let mut g = self.gesture_overrides();
        let default = GESTURES.iter().find(|x| x.0 == fingers && x.1 == direction).map(|x| x.2);
        if Some(action) == default {
            g.remove(&gesture_key(fingers, direction));
        } else {
            g.insert(gesture_key(fingers, direction), json!(action));
        }
        self.store.data.insert("gestures".into(), Value::Object(g));
        self.apply(previous, Some(t("Gesture saved")))
    }

    pub fn device_settings(&self) -> Map<String, Value> {
        self.store.data.get("devices").and_then(Value::as_object).cloned().unwrap_or_default()
    }

    /// `None` for a key hands it back to the general setting.
    pub fn set_device(&mut self, name: &str, key: &str, value: Option<Value>) -> Res {
        let previous = self.store.data.clone();
        let mut all = self.device_settings();
        let mut d = all.get(name).and_then(Value::as_object).cloned().unwrap_or_default();
        match value {
            Some(v) => d.insert(key.to_owned(), v),
            None => d.remove(key),
        };
        if d.is_empty() {
            all.remove(name);
        } else {
            all.insert(name.to_owned(), Value::Object(d));
        }
        self.store.data.insert("devices".into(), Value::Object(all));
        self.apply(previous, None)
    }

    pub fn pointers(&self) -> Vec<Pointer> {
        parse_pointers(&self.hyprctl(&["-j", "devices"]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_gestures_and_devices() {
        let mut o = Map::new();
        o.insert("3 up".into(), json!("off"));
        o.insert("4 down".into(), json!("float"));
        o.insert("3 left".into(), json!("ws-prev")); // the default: nothing to write
        let lines = gestures_lua(&o);
        assert_eq!(lines.len(), 3);
        assert!(lines[0].contains(r#"fingers = 3, direction = "up", action = "unset""#));
        assert_eq!(lines[2], r#"hl.gesture({ fingers = 4, direction = "down", action = "float" })"#);

        let d = json!({"sensitivity": 0.25, "natural_scroll": true, "accel_profile": "bogus"});
        assert_eq!(device_lua("my-mouse", &d), r#"hl.device({ name = "my-mouse", sensitivity = 0.25, natural_scroll = true })"#);
        assert_eq!(device_lua("x", &json!({})), "");
    }

    #[test]
    fn lists_pointers() {
        let p = parse_pointers(r#"{"mice":[{"name":"logitech-pro-x"},{"name":"elan-touchpad"},{"name":"hl-virtual-pointer"},{"name":"nuphy-air75-keyboard-1"}]}"#);
        assert_eq!(p.len(), 2);
        assert!(p[1].touchpad);
    }
}
