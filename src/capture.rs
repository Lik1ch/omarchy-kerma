//! Where screenshots and screen recordings are saved: Omarchy's capture
//! commands read the folder from the environment Hyprland passes on.

use std::path::PathBuf;

use serde_json::{json, Value};

use crate::backend::{Backend, Res};
use crate::i18n::t;
use crate::proc;
use crate::store::lua_string;

/// (key in settings.json, environment variable, XDG folder it falls back to)
pub const FOLDERS: &[(&str, &str, &str)] =
    &[("screenshots", "OMARCHY_SCREENSHOT_DIR", "XDG_PICTURES_DIR"), ("recordings", "OMARCHY_SCREENRECORD_DIR", "XDG_VIDEOS_DIR")];

/// The XDG folder from user-dirs.dirs, as the capture commands read it.
pub fn xdg_folder(var: &str) -> PathBuf {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let text = std::fs::read_to_string(crate::paths::config_home().join("user-dirs.dirs")).unwrap_or_default();
    let fallback = if var == "XDG_VIDEOS_DIR" { "Videos" } else { "Pictures" };
    text.lines()
        .find_map(|l| l.strip_prefix(var)?.strip_prefix('='))
        .map(|v| v.trim().trim_matches('"').replace("$HOME", &home.to_string_lossy()))
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(fallback))
}

pub fn capture_lua(c: &Value) -> Vec<String> {
    FOLDERS
        .iter()
        .filter_map(|(key, var, _)| {
            let dir = c.get(*key).and_then(Value::as_str).filter(|d| d.starts_with('/'))?;
            Some(format!("hl.env({}, {})", lua_string(var), lua_string(dir)))
        })
        .collect()
}

impl Backend {
    /// The folder in use and whether it was chosen here.
    pub fn capture_folder(&self, key: &str) -> (PathBuf, bool) {
        let chosen = self.store.data.get("capture").and_then(|c| c.get(key)).and_then(Value::as_str).map(PathBuf::from);
        let xdg = FOLDERS.iter().find(|f| f.0 == key).map(|f| f.2).unwrap_or("XDG_PICTURES_DIR");
        match chosen {
            Some(p) => (p, true),
            None => (xdg_folder(xdg), false),
        }
    }

    /// `None` goes back to the XDG folder.
    pub fn set_capture_folder(&mut self, key: &str, dir: Option<&str>) -> Res {
        let Some((_, var, _)) = FOLDERS.iter().find(|f| f.0 == key) else { return Ok(None) };
        if dir.is_some_and(|d| !d.starts_with('/')) {
            return Ok(None);
        }
        let previous = self.store.data.clone();
        let mut c = self.store.data.get("capture").cloned().filter(Value::is_object).unwrap_or(json!({}));
        match dir {
            Some(d) => c[key] = json!(d),
            None => {
                c.as_object_mut().unwrap().remove(key);
                // A reload keeps a variable once set; an empty one means
                // "the default" to the capture commands.
                if self.hyprland {
                    proc::run("hyprctl", &["eval", &format!("hl.env({}, \"\")", lua_string(var))]);
                }
            }
        }
        self.store.data.insert("capture".into(), c);
        self.apply(previous, Some(t("Folder changed")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_folders() {
        let lines = capture_lua(&json!({"screenshots": "/home/a/Shots", "recordings": "relative"}));
        assert_eq!(lines, vec![r#"hl.env("OMARCHY_SCREENSHOT_DIR", "/home/a/Shots")"#]);
    }
}
