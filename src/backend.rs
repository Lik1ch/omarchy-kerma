//! Hyprland settings that Kerma owns: options, monitors and bindings go
//! through the Store into ~/.config/hypr/kerma.lua. Every write is checked
//! against Hyprland's own config errors and undone if it adds one.

use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::{Map, Value};

use crate::i18n::{t, tf};
use crate::paths;
use crate::proc;
use crate::store::{self, Store};

/// What a change came to: Ok with an optional message to show, or the error.
pub type Res = Result<Option<String>, String>;

pub struct Backend {
    pub config_home: PathBuf,
    pub store: Store,
    pub hyprland: bool,
    pub(crate) descriptions: Option<HashMap<String, String>>,
    pub(crate) ui_language: String,
    pub(crate) monitor_snapshot: Vec<crate::monitors::Monitor>,
}

impl Backend {
    pub fn new() -> Self {
        Self::with_config_home(paths::config_home())
    }

    pub fn with_config_home(config_home: PathBuf) -> Self {
        let store = Store::new(
            config_home.join("kerma/settings.json"),
            config_home.join("hypr/kerma.lua"),
            config_home.join("hypr/hyprland.lua"),
        );
        let hyprland = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some_and(|v| !v.is_empty())
            && proc::exists("hyprctl");
        Backend {
            config_home,
            store,
            hyprland,
            descriptions: None,
            ui_language: crate::i18n::language(),
            monitor_snapshot: Vec::new(),
        }
    }

    pub fn hyprctl(&self, args: &[&str]) -> String {
        if !self.hyprland {
            return String::new();
        }
        proc::run_timeout("hyprctl", args, 5000).out
    }

    /// Saves the store, makes sure Hyprland loads it, reloads, and undoes the
    /// write if Hyprland reports a new config error.
    pub fn apply(&mut self, previous: Map<String, Value>, success: Option<String>) -> Res {
        let old_lua = std::fs::read(&self.store.lua_path).ok();
        let errors_before = self.hyprctl(&["configerrors"]).trim().to_owned();

        if let Err(e) = self.store.save().and_then(|_| self.store.ensure_required()) {
            self.store.data = previous;
            let _ = self.store.save();
            return Err(e);
        }
        if self.hyprland {
            self.hyprctl(&["reload", "config-only"]);
            let errors_after = self.hyprctl(&["configerrors"]).trim().to_owned();
            if !errors_after.is_empty() && errors_after != errors_before {
                // Hyprland rejected something we wrote: put the old file back
                // so the desktop keeps working, and say what went wrong.
                self.store.data = previous;
                let _ = self.store.save();
                if let Some(old) = old_lua {
                    let _ = store::write_atomically(&self.store.lua_path, &old);
                }
                self.hyprctl(&["reload", "config-only"]);
                return Err(tf("Hyprland rejected the change, so it was undone:\n%1", &[&errors_after]));
            }
        }
        Ok(success)
    }

    // ---- Hyprland options ---------------------------------------------------

    /// The value Hyprland uses now; without Hyprland, what Kerma saved.
    pub fn option(&self, name: &str) -> Value {
        let out = self.hyprctl(&["-j", "getoption", name]);
        if let Ok(Value::Object(o)) = serde_json::from_str::<Value>(&out) {
            if let Some(v) = o.get("int") {
                return v.clone();
            }
            if let Some(v) = o.get("float") {
                return v.clone();
            }
            if let Some(v) = o.get("bool") {
                return v.clone();
            }
            if let Some(v) = o.get("str") {
                return v.clone();
            }
            if let Some(Value::String(css)) = o.get("css") {
                return css.split(' ').next().and_then(|n| n.parse::<i64>().ok()).map(Value::from).unwrap_or(Value::Null);
            }
        }
        self.store.options().get(name).cloned().unwrap_or(Value::Null)
    }

    pub fn option_f64(&self, name: &str, fallback: f64) -> f64 {
        match self.option(name) {
            Value::Number(n) => n.as_f64().unwrap_or(fallback),
            Value::Bool(b) => b as i32 as f64,
            _ => fallback,
        }
    }

    pub fn option_bool(&self, name: &str) -> bool {
        match self.option(name) {
            Value::Bool(b) => b,
            Value::Number(n) => n.as_f64().unwrap_or(0.0) != 0.0,
            _ => false,
        }
    }

    pub fn option_str(&self, name: &str) -> String {
        match self.option(name) {
            Value::String(s) => s,
            Value::Null => String::new(),
            other => other.to_string(),
        }
    }

    pub fn is_overridden(&self, name: &str) -> bool {
        self.store.options().contains_key(name)
    }

    /// Shows a value at once without saving it (while a slider moves).
    pub fn preview_option(&self, name: &str, value: &Value) {
        if self.hyprland {
            proc::run_timeout("hyprctl", &["eval", &store::eval_expression(name, value)], 3000);
        }
    }

    pub fn set_option(&mut self, name: &str, value: Value) -> Res {
        let previous = self.store.data.clone();
        let mut opts = self.store.options();
        opts.insert(name.to_owned(), value);
        self.store.set_options(opts);
        self.apply(previous, None)
    }

    pub fn reset_option(&mut self, name: &str) -> Res {
        let previous = self.store.data.clone();
        let mut opts = self.store.options();
        if opts.remove(name).is_none() {
            return Ok(None);
        }
        self.store.set_options(opts);
        // A reload starts from Hyprland's defaults and re-reads every file,
        // so the value falls back to whatever the user's own config says.
        self.apply(previous, Some(t("Default value restored")))
    }
}

impl Default for Backend {
    fn default() -> Self {
        Self::new()
    }
}
