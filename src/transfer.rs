//! Moving Kerma's settings to another computer: one JSON file out, the same
//! file in. Only what Kerma keeps travels; Omarchy's own settings (theme,
//! font, language) stay with Omarchy.

use std::path::Path;

use serde_json::{json, Map, Value};

use crate::backend::{Backend, Res};
use crate::i18n::{t, tf};
use crate::store::write_atomically;

/// What each part has to be; anything else in the file is kept as it is.
const OBJECTS: &[&str] = &["options", "monitors", "cursor", "capture", "gestures", "devices"];
const ARRAYS: &[&str] = &["bindings", "window_rules", "autostart", "monitor_profiles"];

/// The settings in an exported file, or in a plain settings.json.
pub fn parse_export(text: &str) -> Result<Map<String, Value>, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| tf("This is not a Kerma settings file:\n%1", &[&e.to_string()]))?;
    let inner = match v.get("kerma_settings") {
        Some(_) => v.get("settings").cloned().unwrap_or(Value::Null),
        None => v,
    };
    let Value::Object(map) = inner else { return Err(t("This is not a Kerma settings file.")) };
    for (k, v) in &map {
        let wrong = (OBJECTS.contains(&k.as_str()) && !v.is_object()) || (ARRAYS.contains(&k.as_str()) && !v.is_array());
        if wrong {
            return Err(tf("This is not a Kerma settings file:\n%1", &[k]));
        }
    }
    if !map.keys().any(|k| OBJECTS.contains(&k.as_str()) || ARRAYS.contains(&k.as_str())) && !map.is_empty() {
        return Err(t("This is not a Kerma settings file."));
    }
    Ok(map)
}

impl Backend {
    pub fn export_settings(&self, path: &Path) -> Res {
        let v = json!({"kerma_settings": 1, "version": env!("CARGO_PKG_VERSION"), "settings": Value::Object(self.store.data.clone())});
        write_atomically(path, (serde_json::to_string_pretty(&v).unwrap() + "\n").as_bytes())?;
        Ok(Some(tf("Settings saved to %1", &[&crate::paths::tilde(path)])))
    }

    /// Replaces everything Kerma keeps; the old settings go to a .bak file
    /// next to settings.json, and back in if Hyprland rejects the new ones.
    pub fn import_settings(&mut self, path: &Path) -> Res {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let map = parse_export(&text)?;
        let backup = self.store.settings_path.with_extension("json.bak");
        let current = serde_json::to_string_pretty(&Value::Object(self.store.data.clone())).unwrap() + "\n";
        write_atomically(&backup, current.as_bytes())?;
        let previous = std::mem::replace(&mut self.store.data, map);
        self.apply(previous, Some(tf("Settings imported. The old ones are in %1", &[&crate::paths::tilde(&backup)])))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_exports() {
        let wrapped = r#"{"kerma_settings": 1, "settings": {"options": {"general:gaps_in": 3}, "bindings": []}}"#;
        assert_eq!(parse_export(wrapped).unwrap().len(), 2);
        assert!(parse_export(r#"{"options": {}}"#).is_ok());
        assert!(parse_export(r#"{"options": []}"#).is_err());
        assert!(parse_export(r#"{"name": "something else"}"#).is_err());
        assert!(parse_export("[1, 2]").is_err());
    }
}
