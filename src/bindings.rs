//! Key bindings: every bind the Hyprland config ends up with (read by running
//! the config against a stand-in `hl` in scan.lua), and the changes Kerma
//! makes to them: move to other keys, switch off, add, restore.

use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;
use serde_json::{json, Value};

use crate::backend::{Backend, Res};
use crate::i18n::{t, tf};
use crate::keys;
use crate::proc;
use crate::store;

const SCAN: &str = include_str!("scan.lua");

#[derive(Debug, Clone, Default)]
pub struct Binding {
    pub keys: String,
    pub pretty: String,
    pub english: String,
    pub title: String,
    pub group: String,
    /// A stable id to sort groups by, whatever the language.
    pub group_id: String,
    pub editable: bool,
    pub ours: bool,
    pub disabled: bool,
    pub kind: String,
    pub arg: String,
    pub options: String,
}

pub const ALL_LAYOUTS: [&str; 3] = ["dwindle", "scrolling", "floating"];

impl Backend {
    fn translate_description(&mut self, english: &str) -> String {
        if self.ui_language != crate::i18n::language() {
            self.ui_language = crate::i18n::language();
            self.descriptions = None;
        }
        let lang = self.ui_language.clone();
        let descriptions = self.descriptions.get_or_insert_with(|| {
            // Omarchy ships a catalog per language for its own bindings.
            let mut map = HashMap::new();
            let root = crate::paths::omarchy_path();
            let base = lang.split('-').next().unwrap_or(&lang).to_owned();
            for code in [base, lang.clone()] {
                let file = root.join(format!("default/i18n/{code}/keybindings.json"));
                if let Ok(Value::Object(o)) =
                    std::fs::read_to_string(file).map_err(|_| ()).and_then(|t| serde_json::from_str(&t).map_err(|_| ()))
                {
                    for (k, v) in o {
                        if let Value::String(s) = v {
                            if !s.is_empty() {
                                map.insert(k, s);
                            }
                        }
                    }
                }
            }
            // A few common ones from personal configs that the catalog lacks.
            for own in ["Universal copy", "Universal paste", "Universal cut", "Select all"] {
                if !map.contains_key(own) && t(own) != own {
                    map.insert(own.to_owned(), t(own));
                }
            }
            map
        });
        if english.is_empty() {
            return String::new();
        }
        if let Some(s) = descriptions.get(english) {
            return s.clone();
        }
        // One with a number in it ("Switch to workspace 3") matches its
        // pattern ("Switch to workspace %1").
        static NUM: OnceLock<Regex> = OnceLock::new();
        let num = NUM.get_or_init(|| Regex::new(r"[0-9]+").unwrap());
        let numbers: Vec<&str> = num.find_iter(english).map(|m| m.as_str()).collect();
        if numbers.is_empty() {
            return english.to_owned();
        }
        let mut i = 0;
        let pattern = num
            .replace_all(english, |_: &regex::Captures| {
                i += 1;
                format!("%{i}")
            })
            .into_owned();
        match descriptions.get(&pattern) {
            Some(shown) => crate::i18n::fill(shown, &numbers),
            None => english.to_owned(),
        }
    }

    fn source_label(&self, path: &str) -> String {
        if Path::new(path) == self.store.lua_path {
            return t("Changed in Kerma");
        }
        if Path::new(path) == self.config_home.join("hypr/bindings.lua") {
            return t("Your bindings.lua");
        }
        let name = Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let group = match name.as_str() {
            "applications.lua" => Some("Apps"),
            "clipboard.lua" => Some("Clipboard"),
            "dictation.lua" => Some("Dictation"),
            "input-method.lua" => Some("Input method"),
            "media.lua" => Some("Sound, brightness and media"),
            "tiling.lua" => Some("Windows and workspaces"),
            "utilities.lua" => Some("Menus and utilities"),
            "jis.lua" => Some("JIS keyboard"),
            _ => None,
        };
        if path.contains("/default/hypr/") {
            if let Some(g) = group {
                return t(g);
            }
        }
        crate::paths::tilde(Path::new(path))
    }

    /// Every binding, plus a warning when the config was only partly read.
    pub fn bindings(&mut self) -> (Vec<Binding>, Option<String>) {
        let mut list = Vec::new();
        let config = self.config_home.join("hypr/hyprland.lua");
        let config = config.to_string_lossy().into_owned();
        let result = proc::run_full("lua", &["-E", "-", &config], 10_000, Some(SCAN.as_bytes()));
        if result.out.trim().is_empty() {
            return (list, Some(tf("Could not read the key bindings:\n%1", &[result.err.trim()])));
        }
        let lua_path = self.store.lua_path.to_string_lossy().into_owned();
        let user_path = self.config_home.join("hypr/bindings.lua").to_string_lossy().into_owned();
        for line in result.out.lines() {
            let Ok(Value::Object(b)) = serde_json::from_str::<Value>(line) else { continue };
            let s = |k: &str| b.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
            let k = keys::normalize(&s("keys"));
            let source = s("source");
            let lower = k.to_lowercase();
            list.push(Binding {
                pretty: keys::pretty(&k),
                english: s("description"),
                title: self.translate_description(&s("description")),
                group: self.source_label(&source),
                group_id: if source == lua_path {
                    "ours"
                } else if source == user_path {
                    "user"
                } else if source.contains("/default/hypr/") {
                    "omarchy"
                } else {
                    "other"
                }
                .into(),
                // Switches (the laptop lid) and mouse buttons aren't keys to press.
                editable: s("kind") != "func" && !lower.starts_with("switch:") && !lower.contains("mouse"),
                ours: source == lua_path,
                disabled: false,
                kind: s("kind"),
                arg: s("arg"),
                options: s("options"),
                keys: k,
            });
        }
        // Bindings switched off here stay listed, so they can be switched back on.
        for e in self.store.bindings() {
            if e.get("type").and_then(Value::as_str) != Some("disable") {
                continue;
            }
            let k = keys::normalize(e.get("keys").and_then(Value::as_str).unwrap_or(""));
            let english = e.get("description").and_then(Value::as_str).unwrap_or("").to_owned();
            list.push(Binding {
                pretty: keys::pretty(&k),
                title: self.translate_description(&english),
                english,
                group: t("Switched off"),
                group_id: "disabled".into(),
                editable: false,
                ours: true,
                disabled: true,
                keys: k,
                ..Default::default()
            });
        }
        let warning = (!result.err.trim().is_empty())
            .then(|| tf("The config was only partly read:\n%1", &[result.err.trim()]));
        (list, warning)
    }

    pub fn override_count(&self) -> usize {
        self.store.bindings().len()
    }

    pub fn move_binding(&mut self, binding: &Binding, new_keys: &str) -> Res {
        let from = binding.keys.clone();
        let to = keys::normalize(new_keys);
        if to.is_empty() || to.eq_ignore_ascii_case(&from) {
            return Ok(None);
        }
        if !binding.editable {
            return Err(t("This action is a Lua function, so it can only be switched off, not moved to other keys."));
        }
        let previous = self.store.data.clone();
        let mut binds = self.store.bindings();
        let done = Some(tf("Now it is %1", &[&keys::pretty(&to)]));

        // A binding already set here is edited in place instead of stacking
        // a second override on top of it.
        if binding.ours {
            for e in binds.iter_mut().rev() {
                let ty = e.get("type").and_then(Value::as_str).unwrap_or("").to_owned();
                let field = match ty.as_str() {
                    "move" => "to",
                    "add" => "keys",
                    _ => continue,
                };
                if keys::normalize(e.get(field).and_then(Value::as_str).unwrap_or("")) == from {
                    e[field] = json!(to);
                    self.store.set_bindings(binds);
                    return self.apply(previous, done);
                }
            }
        }
        binds.push(json!({
            "type": "move", "from": from, "to": to, "description": binding.english,
            "kind": binding.kind, "arg": binding.arg, "options": binding.options,
        }));
        self.store.set_bindings(binds);
        self.apply(previous, done)
    }

    pub fn disable_binding(&mut self, binding: &Binding) -> Res {
        let previous = self.store.data.clone();
        let mut binds = self.store.bindings();
        // Switching off one of our own additions just removes it.
        if binding.ours {
            if let Some(i) = binds.iter().rposition(|e| {
                e.get("type").and_then(Value::as_str) == Some("add")
                    && keys::normalize(e.get("keys").and_then(Value::as_str).unwrap_or("")) == binding.keys
            }) {
                binds.remove(i);
                self.store.set_bindings(binds);
                return self.apply(previous, Some(t("Binding removed")));
            }
        }
        binds.push(json!({"type": "disable", "keys": binding.keys, "description": binding.english}));
        self.store.set_bindings(binds);
        self.apply(previous, Some(tf("%1 switched off", &[&keys::pretty(&binding.keys)])))
    }

    pub fn add_binding(&mut self, keys_text: &str, description: &str, command: &str) -> Res {
        let normalized = keys::normalize(keys_text);
        if keys::split(&normalized).1.is_empty() || command.trim().is_empty() {
            return Err(t("Both a key combination and a command are needed."));
        }
        let previous = self.store.data.clone();
        let mut binds = self.store.bindings();
        binds.push(json!({"type": "add", "keys": normalized, "description": description.trim(), "command": command.trim()}));
        self.store.set_bindings(binds);
        self.apply(previous, Some(tf("Added %1", &[&keys::pretty(&normalized)])))
    }

    pub fn reset_binding(&mut self, binding: &Binding) -> Res {
        let previous = self.store.data.clone();
        let mut binds = self.store.bindings();
        let Some(i) = binds.iter().rposition(|e| {
            let field = if e.get("type").and_then(Value::as_str) == Some("move") { "to" } else { "keys" };
            keys::normalize(e.get(field).and_then(Value::as_str).unwrap_or("")) == binding.keys
        }) else {
            return Ok(None);
        };
        binds.remove(i);
        self.store.set_bindings(binds);
        self.apply(previous, Some(t("Restored")))
    }

    pub fn reset_all_bindings(&mut self) -> Res {
        let previous = self.store.data.clone();
        self.store.set_bindings(Vec::new());
        self.apply(previous, Some(t("All bindings handed back to your files and Omarchy's defaults")))
    }

    // ---- Super + L: which layouts it cycles through --------------------------

    /// Omarchy binds Super + L (and Super + Alt + L back) to cycle the current
    /// workspace through all three layouts. Kerma can narrow that to a chosen
    /// set by pointing those keys at `kerma cycle-layout`, which reads the set
    /// from settings.json, or switch the keys off when fewer than two are chosen.
    pub fn layout_cycle_modes_from(&self, list: &[Binding]) -> Vec<String> {
        let enabled =
            list.iter().any(|b| b.english.starts_with("Cycle workspace layout") && !b.disabled);
        if !enabled {
            return Vec::new();
        }
        match self.store.data.get("layoutCycle").and_then(Value::as_array) {
            Some(a) => valid_modes(a.iter().filter_map(Value::as_str)),
            None => ALL_LAYOUTS.iter().map(|s| s.to_string()).collect(),
        }
    }

    pub fn layout_cycle_modes(&mut self) -> Vec<String> {
        let (list, _) = self.bindings();
        self.layout_cycle_modes_from(&list)
    }

    pub fn set_layout_cycle_modes(&mut self, chosen: &[String]) -> Res {
        // Omarchy's order, whatever order the boxes were ticked in.
        let modes = valid_modes(chosen.iter().map(String::as_str));
        let (list, _) = self.bindings();
        // Whichever keys the two bindings are on now, Omarchy's or the user's.
        let mut forward = "SUPER + L".to_owned();
        let mut back = "SUPER + ALT + L".to_owned();
        for b in &list {
            if b.english == "Cycle workspace layout" {
                forward = b.keys.clone();
            }
            if b.english == "Cycle workspace layout back" {
                back = b.keys.clone();
            }
        }
        let previous = self.store.data.clone();
        let mut binds: Vec<Value> = self
            .store
            .bindings()
            .into_iter()
            .filter(|e| {
                let ty = e.get("type").and_then(Value::as_str).unwrap_or("");
                let field = if ty == "move" { "to" } else { "keys" };
                let k = keys::normalize(e.get(field).and_then(Value::as_str).unwrap_or(""));
                let ours = (ty == "add" || ty == "disable")
                    && (k == forward || k == back)
                    && e.get("description").and_then(Value::as_str).unwrap_or("").starts_with("Cycle workspace layout");
                !ours
            })
            .collect();
        if modes.len() < 2 {
            binds.push(json!({"type": "disable", "keys": forward, "description": "Cycle workspace layout"}));
            binds.push(json!({"type": "disable", "keys": back, "description": "Cycle workspace layout back"}));
        } else if modes.len() != ALL_LAYOUTS.len() {
            let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| "kerma".into());
            let program = store::shell_quote(&exe);
            binds.push(json!({"type": "add", "keys": forward, "description": "Cycle workspace layout",
                "command": format!("{program} cycle-layout")}));
            binds.push(json!({"type": "add", "keys": back, "description": "Cycle workspace layout back",
                "command": format!("{program} cycle-layout back")}));
        }
        self.store.set_bindings(binds);
        self.store.data.insert("layoutCycle".into(), json!(modes));
        let message = if modes.len() < 2 {
            t("Super + L no longer switches the layout")
        } else {
            let names: Vec<String> = modes.iter().map(|m| layout_name(m)).collect();
            tf("Super + L switches: %1", &[&names.join(" ↔ ")])
        };
        self.apply(previous, Some(message))
    }
}

/// Only the three layouts Omarchy knows, in Omarchy's order.
pub fn valid_modes<'a>(chosen: impl Iterator<Item = &'a str>) -> Vec<String> {
    let chosen: Vec<&str> = chosen.collect();
    ALL_LAYOUTS.iter().filter(|m| chosen.contains(m)).map(|m| m.to_string()).collect()
}

pub fn layout_name(id: &str) -> String {
    match id {
        "dwindle" => t("tiling"),
        "scrolling" => t("scrolling"),
        _ => t("free windows"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_a_config_and_edits_bindings() {
        if !proc::exists("lua") {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let hypr = dir.path().join("hypr");
        std::fs::create_dir_all(&hypr).unwrap();
        std::fs::write(
            hypr.join("hyprland.lua"),
            r#"
o = { rebind = function(k, d, a, opts) hl.unbind(k); hl.bind(k, a, { description = d }) end }
hl.bind("SUPER + RETURN", hl.dsp.exec_cmd("omarchy-launch-terminal"), { description = "Terminal" })
hl.bind("SUPER + W", hl.dsp.window.close(), { description = "Close window" })
hl.bind("SUPER + L", hl.dsp.exec_cmd("omarchy-hyprland-workspace-layout-toggle"), { description = "Cycle workspace layout" })
for i = 1, 3 do hl.bind("SUPER + " .. i, hl.dsp.focus({ workspace = i }), { description = "Switch to workspace " .. i }) end
pcall(require, "hypr.kerma")
"#,
        )
        .unwrap();
        let mut b = Backend::with_config_home(dir.path().to_path_buf());
        b.hyprland = false;
        let (list, warn) = b.bindings();
        assert!(warn.is_none(), "{warn:?}");
        assert_eq!(list.len(), 6);
        let term = list.iter().find(|x| x.english == "Terminal").unwrap();
        assert_eq!(term.kind, "exec");
        assert_eq!(term.arg, "omarchy-launch-terminal");
        let close = list.iter().find(|x| x.english == "Close window").unwrap().clone();
        assert_eq!(close.kind, "lua");
        assert!(close.editable);

        b.move_binding(&close, "SUPER + K").unwrap();
        b.disable_binding(term).unwrap();
        b.add_binding("SUPER + SHIFT + T", "Telegram", "telegram-desktop").unwrap();
        assert!(b.add_binding("SUPER", "x", "y").is_err());
        assert_eq!(b.override_count(), 3);
        let lua = std::fs::read_to_string(hypr.join("kerma.lua")).unwrap();
        assert!(lua.contains("o.rebind(\"SUPER + K\", \"Close window\", hl.dsp.window.close())"), "{lua}");
        assert!(std::fs::read_to_string(hypr.join("hyprland.lua")).unwrap().contains("require(\"hypr.kerma\")"));

        b.set_layout_cycle_modes(&["floating".into(), "dwindle".into()]).unwrap();
        assert_eq!(b.store.data["layoutCycle"], json!(["dwindle", "floating"]));
        let lua = std::fs::read_to_string(hypr.join("kerma.lua")).unwrap();
        assert!(lua.contains("cycle-layout back"), "{lua}");
        b.set_layout_cycle_modes(&["dwindle".into()]).unwrap();
        let lua = std::fs::read_to_string(hypr.join("kerma.lua")).unwrap();
        assert!(lua.contains("hl.unbind(\"SUPER + L\")") && !lua.contains("cycle-layout"), "{lua}");
        b.reset_all_bindings().unwrap();
        assert_eq!(b.override_count(), 0);
    }

    #[test]
    fn modes_are_filtered() {
        assert_eq!(valid_modes(["floating", "evil\"); os.exit()", "dwindle"].into_iter()), vec!["dwindle", "floating"]);
    }
}
