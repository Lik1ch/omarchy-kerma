//! What Kerma changed, kept in ~/.config/kerma/settings.json, and the Lua it
//! turns into: ~/.config/hypr/kerma.lua, loaded last from hyprland.lua by a
//! single `require("hypr.kerma")` line, so the user's own files are never
//! rewritten.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;
use serde_json::{json, Map, Value};

use crate::i18n::tf;

const REQUIRE_LINE: &str = "require(\"hypr.kerma\")";

/// Written beside the target and renamed into place, so a reader never sees
/// half a file.
pub fn write_atomically(path: &Path, content: &[u8]) -> Result<(), String> {
    let fail = |e: std::io::Error| tf("Could not write %1: %2", &[&path.display().to_string(), &e.to_string()]);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(fail)?;
    }
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = path.with_file_name(format!(".{name}.kerma-{}", std::process::id()));
    let result = (|| {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(content)?;
        f.sync_all()?;
        // Keep the permissions of the file being replaced.
        if let Ok(meta) = fs::metadata(path) {
            fs::set_permissions(&tmp, meta.permissions())?;
        }
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.map_err(fail)
}

#[derive(Debug, Clone)]
pub struct Store {
    pub settings_path: PathBuf,
    pub lua_path: PathBuf,
    pub hyprland_lua: PathBuf,
    pub data: Map<String, Value>,
}

impl Store {
    pub fn new(settings_path: PathBuf, lua_path: PathBuf, hyprland_lua: PathBuf) -> Self {
        let mut s = Store { settings_path, lua_path, hyprland_lua, data: Map::new() };
        s.load();
        s
    }

    pub fn load(&mut self) {
        self.data = fs::read_to_string(&self.settings_path)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| match v {
                Value::Object(m) => Some(m),
                _ => None,
            })
            .unwrap_or_default();
    }

    pub fn save(&self) -> Result<(), String> {
        let text = serde_json::to_string_pretty(&Value::Object(self.data.clone())).unwrap() + "\n";
        write_atomically(&self.settings_path, text.as_bytes())?;
        write_atomically(&self.lua_path, self.generate_lua().as_bytes())
    }

    fn object(&self, key: &str) -> Map<String, Value> {
        self.data.get(key).and_then(Value::as_object).cloned().unwrap_or_default()
    }

    pub fn options(&self) -> Map<String, Value> {
        self.object("options")
    }
    pub fn monitors(&self) -> Map<String, Value> {
        self.object("monitors")
    }
    pub fn bindings(&self) -> Vec<Value> {
        self.data.get("bindings").and_then(Value::as_array).cloned().unwrap_or_default()
    }
    pub fn set_options(&mut self, v: Map<String, Value>) {
        self.data.insert("options".into(), Value::Object(v));
    }
    pub fn set_monitors(&mut self, v: Map<String, Value>) {
        self.data.insert("monitors".into(), Value::Object(v));
    }
    pub fn set_bindings(&mut self, v: Vec<Value>) {
        self.data.insert("bindings".into(), Value::Array(v));
    }
    pub fn window_rules(&self) -> Vec<Value> {
        self.data.get("window_rules").and_then(Value::as_array).cloned().unwrap_or_default()
    }
    pub fn set_window_rules(&mut self, v: Vec<Value>) {
        self.data.insert("window_rules".into(), Value::Array(v));
    }

    pub fn is_required(&self) -> bool {
        static RE: OnceLock<Regex> = OnceLock::new();
        let re = RE.get_or_init(|| Regex::new(r#"(?m)^\s*require\s*\(?\s*["']hypr\.kerma["']"#).unwrap());
        fs::read_to_string(&self.hyprland_lua).map(|t| re.is_match(&t)).unwrap_or(false)
    }

    /// Adds the require line once, with a backup of hyprland.lua beside it,
    /// the way Omarchy's own tools back up.
    pub fn ensure_required(&self) -> Result<(), String> {
        if self.is_required() {
            return Ok(());
        }
        let shown = self.hyprland_lua.display().to_string();
        let mut text = fs::read_to_string(&self.hyprland_lua).map_err(|_| tf("%1 was not found", &[&shown]))?;
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let backup = PathBuf::from(format!("{shown}.bak.{secs}"));
        fs::copy(&self.hyprland_lua, &backup).map_err(|_| tf("Could not back up %1", &[&shown]))?;
        if !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str("\n-- Settings changed in the Kerma app. Loaded last.\n");
        text.push_str(REQUIRE_LINE);
        text.push('\n');
        write_atomically(&self.hyprland_lua, text.as_bytes())
    }

    pub fn generate_lua(&self) -> String {
        let mut lines: Vec<String> = vec![
            "-- Generated by the Kerma app. Do not edit by hand: change it in Kerma,".into(),
            "-- or delete a line to hand that value back to your own config files.".into(),
            String::new(),
        ];

        let opts = self.options();
        if !opts.is_empty() {
            let mut nested = Map::new();
            for (k, v) in &opts {
                let path: Vec<&str> = k.split(':').collect();
                insert_nested(&mut nested, &path, v.clone());
            }
            lines.push("-- Hyprland options".into());
            for (k, v) in &nested {
                lines.push(format!("hl.config({{ {} = {} }})", lua_key(k), lua_value(v)));
            }
            lines.push(String::new());
        }

        let mons = self.monitors();
        if !mons.is_empty() {
            lines.push("-- Monitors".into());
            for (output, m) in &mons {
                lines.push(monitor_lua(output, m));
            }
            lines.push(String::new());
        }

        let profiles = crate::monitors::profiles_lua(self.data.get("monitor_profiles").unwrap_or(&Value::Null), &mons);
        if !profiles.is_empty() {
            lines.push("-- Display profiles".into());
            lines.extend(profiles);
            lines.push(String::new());
        }

        let binds = self.bindings();
        if !binds.is_empty() {
            lines.push("-- Key bindings".into());
            for b in &binds {
                let s = |k: &str| b.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
                match s("type").as_str() {
                    "disable" => lines.push(format!("hl.unbind({})", lua_string(&s("keys")))),
                    "add" => lines.push(format!(
                        "o.rebind({}, {}, {})",
                        lua_string(&s("keys")),
                        lua_string(&s("description")),
                        lua_string(&s("command"))
                    )),
                    "move" => {
                        // A Lua action is copied as the expression the scan
                        // found; it came from the user's own config files.
                        let action = if s("kind") == "lua" { s("arg") } else { lua_string(&s("arg")) };
                        let description = s("description");
                        let opts = s("options");
                        lines.push(format!("hl.unbind({})", lua_string(&s("from"))));
                        lines.push(format!(
                            "o.rebind({}, {}, {}{})",
                            lua_string(&s("to")),
                            if description.is_empty() { "nil".into() } else { lua_string(&description) },
                            action,
                            if opts.is_empty() { String::new() } else { format!(", {opts}") }
                        ));
                    }
                    _ => {}
                }
            }
            lines.push(String::new());
        }
        let capture = crate::capture::capture_lua(&Value::Object(self.object("capture")));
        if !capture.is_empty() {
            lines.push("-- Screenshot and recording folders".into());
            lines.extend(capture);
            lines.push(String::new());
        }
        let cursor = crate::access::cursor_lua(&Value::Object(self.object("cursor")));
        if !cursor.is_empty() {
            lines.push("-- Pointer".into());
            lines.extend(cursor);
            lines.push(String::new());
        }
        let gestures = crate::devices::gestures_lua(&self.object("gestures"));
        if !gestures.is_empty() {
            lines.push("-- Touchpad gestures".into());
            lines.extend(gestures);
            lines.push(String::new());
        }
        let devices: Vec<String> =
            self.object("devices").iter().map(|(n, d)| crate::devices::device_lua(n, d)).filter(|l| !l.is_empty()).collect();
        if !devices.is_empty() {
            lines.push("-- Single mice and touchpads".into());
            lines.extend(devices);
            lines.push(String::new());
        }
        let rules: Vec<String> =
            crate::rules::from_values(&self.window_rules()).iter().map(crate::rules::rule_lua).filter(|l| !l.is_empty()).collect();
        if !rules.is_empty() {
            lines.push("-- Window rules".into());
            lines.extend(rules);
            lines.push(String::new());
        }
        let autostart: Vec<String> = self
            .data
            .get("autostart")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
            .unwrap_or_default();
        if !autostart.is_empty() {
            lines.push("-- Start at login".into());
            for id in autostart {
                lines.push(format!("o.launch_on_start({})", lua_string(&id)));
            }
            lines.push(String::new());
        }
        lines.join("\n")
    }
}

pub fn monitor_lua(output: &str, m: &Value) -> String {
    if m.get("disabled").and_then(Value::as_bool).unwrap_or(false) {
        return format!("hl.monitor({{ output = {}, disabled = true }})", lua_string(output));
    }
    let mut fields = vec![
        format!("output = {}", lua_string(output)),
        format!("mode = {}", lua_string(m.get("mode").and_then(Value::as_str).unwrap_or("preferred"))),
        format!("position = {}", lua_string(m.get("position").and_then(Value::as_str).unwrap_or("auto"))),
        format!("scale = {}", lua_value(m.get("scale").unwrap_or(&json!(1)))),
    ];
    if let Some(transform) = m.get("transform").and_then(Value::as_i64).filter(|t| *t != 0) {
        fields.push(format!("transform = {transform}"));
    }
    if let Some(mirror) = m.get("mirror").and_then(Value::as_str) {
        fields.push(format!("mirror = {}", lua_string(mirror)));
    }
    for key in ["bitdepth", "vrr"] {
        if let Some(n) = m.get(key).and_then(Value::as_i64) {
            fields.push(format!("{key} = {n}"));
        }
    }
    if let Some(cm) = m.get("cm").and_then(Value::as_str) {
        fields.push(format!("cm = {}", lua_string(cm)));
    }
    format!("hl.monitor({{ {} }})", fields.join(", "))
}

fn insert_nested(root: &mut Map<String, Value>, path: &[&str], value: Value) {
    if path.len() == 1 {
        root.insert(path[0].to_owned(), value);
        return;
    }
    let entry = root.entry(path[0].to_owned()).or_insert_with(|| Value::Object(Map::new()));
    if !entry.is_object() {
        *entry = Value::Object(Map::new());
    }
    insert_nested(entry.as_object_mut().unwrap(), &path[1..], value);
}

pub fn lua_string(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0' => out.push_str("\\0"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

pub fn lua_key(key: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    if RE.get_or_init(|| Regex::new("^[A-Za-z_][A-Za-z0-9_]*$").unwrap()).is_match(key) {
        key.to_owned()
    } else {
        format!("[{}]", lua_string(key))
    }
}

pub fn lua_number(d: f64) -> String {
    if d.fract() == 0.0 && d.abs() < 1e15 {
        format!("{}", d as i64)
    } else {
        // Six significant digits, like the settings show.
        let s = format!("{:.6}", d);
        let s = s.trim_end_matches('0').trim_end_matches('.');
        s.to_owned()
    }
}

pub fn lua_value(value: &Value) -> String {
    match value {
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => match n.as_i64() {
            Some(i) => i.to_string(),
            None => lua_number(n.as_f64().unwrap_or(0.0)),
        },
        Value::Object(m) => {
            let parts: Vec<String> = m.iter().map(|(k, v)| format!("{} = {}", lua_key(k), lua_value(v))).collect();
            format!("{{ {} }}", parts.join(", "))
        }
        Value::String(s) => lua_string(s),
        Value::Null => "nil".into(),
        Value::Array(a) => {
            let parts: Vec<String> = a.iter().map(lua_value).collect();
            format!("{{ {} }}", parts.join(", "))
        }
    }
}

/// `hl.config({ decoration = { blur = { enabled = true } } })` for one
/// colon-separated option, for previewing without saving.
pub fn eval_expression(name: &str, value: &Value) -> String {
    let mut expr = lua_value(value);
    for part in name.split(':').rev() {
        expr = format!("{{ {} = {} }}", lua_key(part), expr);
    }
    format!("hl.config({expr})")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(dir: &Path) -> Store {
        Store::new(dir.join("settings.json"), dir.join("kerma.lua"), dir.join("hyprland.lua"))
    }

    #[test]
    fn generates_valid_lua() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = store(dir.path());
        let opts = json!({"general:gaps_in": 8, "decoration:blur:enabled": false, "decoration:rounding": 4,
            "input:touchpad:tap_to_click": true, "decoration:active_opacity": 0.95, "input:kb_options": "grp:alts_toggle"});
        s.set_options(opts.as_object().unwrap().clone());
        let mons = json!({"desc:Test \"Monitor\"": {"mode": "1920x1080@60.00", "position": "0x0", "scale": 1.25, "transform": 1},
            "HDMI-A-1": {"disabled": true}});
        s.set_monitors(mons.as_object().unwrap().clone());
        s.set_bindings(vec![
            json!({"type": "move", "from": "SUPER + W", "to": "SUPER + K", "description": "Close window", "kind": "lua", "arg": "hl.dsp.window.close()", "options": ""}),
            json!({"type": "move", "from": "SUPER + RETURN", "to": "SUPER + T", "description": "Terminal", "kind": "exec", "arg": "omarchy-launch-terminal", "options": "{ repeating = true }"}),
            json!({"type": "disable", "keys": "SUPER + SHIFT + B"}),
            json!({"type": "add", "keys": "SUPER + SHIFT + T", "description": "Телеграм", "command": "uwsm-app -- telegram-desktop"}),
        ]);
        let lua = s.generate_lua();
        assert!(lua.contains("hl.config({ general = { gaps_in = 8 } })"), "{lua}");
        assert!(lua.contains("blur = { enabled = false }"));
        assert!(lua.contains("tap_to_click = true"));
        assert!(lua.contains("active_opacity = 0.95"));
        assert!(lua.contains("output = \"desc:Test \\\"Monitor\\\"\""));
        assert!(lua.contains("transform = 1"));
        assert!(lua.contains("hl.monitor({ output = \"HDMI-A-1\", disabled = true })"));
        assert!(lua.contains("hl.unbind(\"SUPER + W\")\no.rebind(\"SUPER + K\", \"Close window\", hl.dsp.window.close())"));
        assert!(lua.contains("o.rebind(\"SUPER + T\", \"Terminal\", \"omarchy-launch-terminal\", { repeating = true })"));
        assert!(lua.contains("hl.unbind(\"SUPER + SHIFT + B\")"));
        s.data.insert("autostart".into(), json!(["org.telegram.desktop.desktop"]));
        assert!(s.generate_lua().contains("o.launch_on_start(\"org.telegram.desktop.desktop\")"));
        s.save().unwrap();
        // The file is valid Lua when a Lua compiler is around to check it.
        for luac in ["luac", "luac5.4", "luac5.3"] {
            if crate::proc::exists(luac) {
                let r = crate::proc::run(luac, &["-p", s.lua_path.to_str().unwrap()]);
                assert!(r.ok, "{}", r.err);
                break;
            }
        }
        let mut again = store(dir.path());
        again.load();
        assert_eq!(again.bindings().len(), 4);
    }

    #[test]
    fn adds_require_once_with_backup() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("hyprland.lua"), "require(\"hypr.bindings\")").unwrap();
        let s = store(dir.path());
        assert!(!s.is_required());
        s.ensure_required().unwrap();
        assert!(s.is_required());
        s.ensure_required().unwrap();
        let text = fs::read_to_string(dir.path().join("hyprland.lua")).unwrap();
        assert_eq!(text.matches("require(\"hypr.kerma\")").count(), 1);
        assert!(text.starts_with("require(\"hypr.bindings\")\n"));
        let backups = fs::read_dir(dir.path())
            .unwrap()
            .filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().starts_with("hyprland.lua.bak."))
            .count();
        assert_eq!(backups, 1);
    }

    #[test]
    fn quotes_and_numbers() {
        assert_eq!(lua_string("a\"b\\c\nd"), "\"a\\\"b\\\\c\\nd\"");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
        assert_eq!(lua_number(1.0), "1");
        assert_eq!(lua_number(0.95), "0.95");
        assert_eq!(lua_number(1.333333333), "1.333333");
        assert_eq!(lua_key("foo-bar"), "[\"foo-bar\"]");
        assert_eq!(eval_expression("decoration:blur:enabled", &json!(true)),
            "hl.config({ decoration = { blur = { enabled = true } } })");
    }
}
