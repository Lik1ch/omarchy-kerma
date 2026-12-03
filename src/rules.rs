//! Window rules for single programs: float, size, where they open, opacity,
//! maximized or fullscreen, pinned, keeping the screen awake. Saved in
//! settings.json under "window_rules" and written to kerma.lua through
//! Omarchy's o.window(), after Omarchy's own rules, so they win.

use serde_json::{json, Value};

use crate::backend::{Backend, Res};
use crate::i18n::{t, tf};
use crate::store::lua_string;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rule {
    /// The window class (app id), matched exactly.
    pub class: String,
    /// What to call it, from its desktop entry or window.
    pub name: String,
    pub icon: String,
    /// The desktop file, when known: lets the program start at login.
    pub app: String,
    pub float: bool,
    pub center: bool,
    pub size: Option<(i64, i64)>,
    /// "1".."10"; empty opens wherever you are.
    pub workspace: String,
    /// Open there without switching to it.
    pub silent: bool,
    pub monitor: String,
    /// 0.3..1.0; None keeps the theme's.
    pub opacity: Option<f64>,
    /// "", "maximize" or "fullscreen".
    pub state: String,
    pub pin: bool,
    pub awake: bool,
}

/// Regex-escapes a class so it matches only itself.
pub fn class_pattern(class: &str) -> String {
    let mut out = String::from("^(");
    for c in class.chars() {
        if "\\.^$|?*+()[]{}".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out.push_str(")$");
    out
}

pub fn rule_lua(r: &Rule) -> String {
    let mut fields: Vec<String> = Vec::new();
    if r.float {
        fields.push("float = true".into());
        if r.center {
            fields.push("center = true".into());
        }
        if let Some((w, h)) = r.size {
            fields.push(format!("size = {{ {w}, {h} }}"));
        }
        if r.pin {
            fields.push("pin = true".into());
        }
    }
    if !r.workspace.is_empty() {
        let ws = if r.silent { format!("{} silent", r.workspace) } else { r.workspace.clone() };
        fields.push(format!("workspace = {}", lua_string(&ws)));
    }
    if !r.monitor.is_empty() {
        fields.push(format!("monitor = {}", lua_string(&r.monitor)));
    }
    if let Some(o) = r.opacity {
        fields.push(format!("opacity = {}", lua_string(&format!("{:.2}", o.clamp(0.1, 1.0)))));
    }
    match r.state.as_str() {
        "maximize" => fields.push("maximize = true".into()),
        "fullscreen" => fields.push("fullscreen = true".into()),
        _ => {}
    }
    if r.awake {
        fields.push("idle_inhibit = \"always\"".into());
    }
    if fields.is_empty() {
        return String::new();
    }
    format!("o.window({{ class = {} }}, {{ {} }})", lua_string(&class_pattern(&r.class)), fields.join(", "))
}

/// What the rule does, in a few words, for its row.
pub fn summary(r: &Rule) -> String {
    let mut parts: Vec<String> = Vec::new();
    if r.float {
        parts.push(match r.size {
            Some((w, h)) => tf("Floating, %1×%2", &[&w.to_string(), &h.to_string()]),
            None => t("Floating"),
        });
    }
    if !r.workspace.is_empty() {
        parts.push(tf("Workspace %1", &[&r.workspace]));
    }
    if !r.monitor.is_empty() {
        parts.push(r.monitor.clone());
    }
    if let Some(o) = r.opacity {
        parts.push(tf("Opacity %1%", &[&format!("{}", (o * 100.0).round())]));
    }
    match r.state.as_str() {
        "maximize" => parts.push(t("Maximized")),
        "fullscreen" => parts.push(t("Fullscreen")),
        _ => {}
    }
    if r.pin && r.float {
        parts.push(t("On every workspace"));
    }
    if r.awake {
        parts.push(t("Keeps the screen awake"));
    }
    if parts.is_empty() {
        t("No changes")
    } else {
        parts.join(" · ")
    }
}

impl Rule {
    pub fn to_value(&self) -> Value {
        json!({
            "class": self.class, "name": self.name, "icon": self.icon, "app": self.app,
            "float": self.float, "center": self.center,
            "size": self.size.map(|(w, h)| json!([w, h])),
            "workspace": self.workspace, "silent": self.silent, "monitor": self.monitor,
            "opacity": self.opacity, "state": self.state, "pin": self.pin, "awake": self.awake,
        })
    }

    pub fn from_value(v: &Value) -> Option<Rule> {
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
        let b = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
        let size = v.get("size").and_then(Value::as_array).and_then(|a| Some((a.first()?.as_i64()?, a.get(1)?.as_i64()?)));
        let r = Rule {
            class: s("class"),
            name: s("name"),
            icon: s("icon"),
            app: s("app"),
            float: b("float"),
            center: b("center"),
            size,
            workspace: s("workspace"),
            silent: b("silent"),
            monitor: s("monitor"),
            opacity: v.get("opacity").and_then(Value::as_f64),
            state: s("state"),
            pin: b("pin"),
            awake: b("awake"),
        };
        (!r.class.is_empty()).then_some(r)
    }
}

pub fn from_values(list: &[Value]) -> Vec<Rule> {
    list.iter().filter_map(Rule::from_value).collect()
}

/// A window open now, by class.
#[derive(Debug, Clone)]
pub struct OpenWindow {
    pub class: String,
}

pub fn parse_clients(json: &str) -> Vec<OpenWindow> {
    let Ok(Value::Array(all)) = serde_json::from_str::<Value>(json) else { return Vec::new() };
    let mut out: Vec<OpenWindow> = Vec::new();
    for c in all {
        let class = c.get("class").and_then(Value::as_str).unwrap_or("").to_owned();
        if class.is_empty() || out.iter().any(|w| w.class == class) {
            continue;
        }
        out.push(OpenWindow { class });
    }
    out
}

impl Backend {
    pub fn window_rules(&self) -> Vec<Rule> {
        from_values(&self.store.window_rules())
    }

    pub fn open_windows(&self) -> Vec<OpenWindow> {
        parse_clients(&self.hyprctl(&["-j", "clients"]))
    }

    pub fn monitor_names(&self) -> Vec<String> {
        let Ok(Value::Array(all)) = serde_json::from_str::<Value>(&self.hyprctl(&["-j", "monitors", "all"])) else { return Vec::new() };
        all.iter().filter_map(|m| m.get("name").and_then(Value::as_str).map(str::to_owned)).collect()
    }

    /// Adds or replaces the rule for its class; `autostart` also turns
    /// starting the program at login on or off, in the same write.
    pub fn save_window_rule(&mut self, rule: Rule, autostart: Option<bool>) -> Res {
        let previous = self.store.data.clone();
        if let Some(on) = autostart {
            if crate::apps::valid_id(&rule.app) {
                let mut list = self.autostart();
                list.retain(|i| i != &rule.app);
                if on {
                    list.push(rule.app.clone());
                }
                self.store.data.insert("autostart".into(), json!(list));
            }
        }
        let mut rules = self.window_rules();
        let name = rule.name.clone();
        match rules.iter_mut().find(|r| r.class == rule.class) {
            Some(r) => *r = rule,
            None => rules.push(rule),
        }
        self.store.set_window_rules(rules.iter().map(Rule::to_value).collect());
        self.apply(previous, Some(tf("Rule for %1 saved. It applies to windows opened from now on.", &[&name])))
    }

    pub fn remove_window_rule(&mut self, class: &str) -> Res {
        let previous = self.store.data.clone();
        let rules: Vec<Value> =
            self.window_rules().into_iter().filter(|r| r.class != class).map(|r| r.to_value()).collect();
        self.store.set_window_rules(rules);
        self.apply(previous, Some(t("Rule removed")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_rules() {
        assert_eq!(class_pattern("org.gnome.Nautilus"), r"^(org\.gnome\.Nautilus)$");
        let r = Rule {
            class: "obsidian".into(),
            app: "obsidian.desktop".into(),
            float: true,
            center: true,
            size: Some((1100, 700)),
            workspace: "3".into(),
            silent: true,
            opacity: Some(0.9),
            awake: true,
            ..Default::default()
        };
        assert_eq!(
            rule_lua(&r),
            r#"o.window({ class = "^(obsidian)$" }, { float = true, center = true, size = { 1100, 700 }, workspace = "3 silent", opacity = "0.90", idle_inhibit = "always" })"#
        );
        // Size and pinning only mean something for a floating window.
        let tiled = Rule { class: "x".into(), size: Some((1, 1)), pin: true, state: "maximize".into(), ..Default::default() };
        assert_eq!(rule_lua(&tiled), r#"o.window({ class = "^(x)$" }, { maximize = true })"#);
        assert_eq!(rule_lua(&Rule { class: "x".into(), ..Default::default() }), "");
        let back = from_values(&[r.to_value(), json!({"float": true})]);
        assert_eq!(back, vec![r]);
    }

    #[test]
    fn lists_open_windows_once() {
        let w = parse_clients(r#"[{"class":"foot","title":"a"},{"class":"foot","title":"b"},{"class":"","title":"c"},{"class":"firefox","title":"d"}]"#);
        assert_eq!(w.iter().map(|w| w.class.as_str()).collect::<Vec<_>>(), ["foot", "firefox"]);
    }
}
