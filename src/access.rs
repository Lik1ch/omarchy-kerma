//! Accessibility: pointer size and theme, the screen magnifier, text size
//! and high contrast for GTK apps.

use std::path::PathBuf;

use serde_json::{json, Value};

use crate::backend::{Backend, Res};
use crate::i18n::t;
use crate::proc;
use crate::store::lua_string;

pub const CURSOR_SIZES: &[i64] = &[24, 32, 40, 48, 64, 96];
pub const TEXT_SCALES: &[f64] = &[0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];

/// Icon themes that carry a cursor set, by folder name.
pub fn cursor_themes() -> Vec<String> {
    let mut dirs: Vec<PathBuf> = vec![PathBuf::from("/usr/share/icons")];
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(&home).join(".local/share/icons"));
        dirs.push(PathBuf::from(&home).join(".icons"));
    }
    let mut out: Vec<String> = Vec::new();
    for d in dirs {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if e.path().join("cursors").is_dir() && name != "default" && !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out.sort();
    out
}

fn gsetting(schema: &str, key: &str) -> String {
    proc::run("gsettings", &["get", schema, key]).out.trim().trim_matches('\'').to_owned()
}

pub fn text_scale() -> f64 {
    gsetting("org.gnome.desktop.interface", "text-scaling-factor").parse().unwrap_or(1.0)
}

pub fn set_text_scale(v: f64) -> Res {
    let r = proc::run("gsettings", &["set", "org.gnome.desktop.interface", "text-scaling-factor", &format!("{v}")]);
    if r.ok { Ok(Some(t("Text size changed. Apps opened from now on use it; some change at once."))) } else { Err(r.err) }
}

pub fn high_contrast() -> bool {
    gsetting("org.gnome.desktop.a11y.interface", "high-contrast") == "true"
}

pub fn set_high_contrast(on: bool) -> Res {
    let r = proc::run("gsettings", &["set", "org.gnome.desktop.a11y.interface", "high-contrast", if on { "true" } else { "false" }]);
    if r.ok { Ok(None) } else { Err(r.err) }
}

pub fn cursor_lua(c: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(size) = c.get("size").and_then(Value::as_i64).filter(|s| (8..=256).contains(s)) {
        for var in ["XCURSOR_SIZE", "HYPRCURSOR_SIZE"] {
            lines.push(format!("hl.env({}, {})", lua_string(var), lua_string(&size.to_string())));
        }
    }
    if let Some(theme) = c.get("theme").and_then(Value::as_str).filter(|t| !t.is_empty()) {
        for var in ["XCURSOR_THEME", "HYPRCURSOR_THEME"] {
            lines.push(format!("hl.env({}, {})", lua_string(var), lua_string(theme)));
        }
    }
    lines
}

impl Backend {
    pub fn cursor(&self) -> (String, i64) {
        let saved = self.store.data.get("cursor").cloned().unwrap_or(json!({}));
        let theme = saved.get("theme").and_then(Value::as_str).map(str::to_owned).unwrap_or_else(|| {
            let g = gsetting("org.gnome.desktop.interface", "cursor-theme");
            if g.is_empty() || g == "default" { "Adwaita".into() } else { g }
        });
        let size = saved
            .get("size")
            .and_then(Value::as_i64)
            .or_else(|| std::env::var("XCURSOR_SIZE").ok().and_then(|s| s.parse().ok()))
            .unwrap_or(24);
        (theme, size)
    }

    /// Changes the pointer now (Hyprland and GTK) and for every login.
    pub fn set_cursor(&mut self, theme: &str, size: i64) -> Res {
        if self.hyprland {
            self.hyprctl(&["setcursor", theme, &size.to_string()]);
        }
        proc::run("gsettings", &["set", "org.gnome.desktop.interface", "cursor-theme", theme]);
        proc::run("gsettings", &["set", "org.gnome.desktop.interface", "cursor-size", &size.to_string()]);
        let previous = self.store.data.clone();
        self.store.data.insert("cursor".into(), json!({ "theme": theme, "size": size }));
        self.apply(previous, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_cursor_env() {
        let lines = cursor_lua(&json!({"size": 48, "theme": "Adwaita"}));
        assert_eq!(lines[0], r#"hl.env("XCURSOR_SIZE", "48")"#);
        assert_eq!(lines.len(), 4);
        assert!(cursor_lua(&json!({"size": 4000})).is_empty());
    }
}
