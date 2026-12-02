//! Strings are written in English and looked up in the catalog of the
//! current language (src/i18n/<code>.json, embedded at build time). The app
//! follows the Omarchy language (~/.config/omarchy/language) unless a
//! language was picked in Kerma (~/.config/kerma/language).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{OnceLock, RwLock};

use serde_json::Value;

use crate::paths;

include!(concat!(env!("OUT_DIR"), "/catalogs.rs"));

struct State {
    language: String,
    strings: HashMap<String, String>,
}

fn state() -> &'static RwLock<State> {
    static STATE: OnceLock<RwLock<State>> = OnceLock::new();
    STATE.get_or_init(|| RwLock::new(State { language: "en".into(), strings: HashMap::new() }))
}

pub fn language_file() -> PathBuf {
    paths::config_home().join("omarchy/language")
}

pub fn override_file() -> PathBuf {
    paths::kerma_dir().join("language")
}

fn valid_code(code: &str) -> bool {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| regex::Regex::new(r"^[a-z]{2,3}(-[A-Za-z]{2})?$").unwrap()).is_match(code)
}

/// One registry code on the first line; anything else, or no file, is None.
fn read_code(path: &std::path::Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let code = text.lines().next()?.trim().to_owned();
    valid_code(&code).then_some(code)
}

pub fn override_code() -> Option<String> {
    read_code(&override_file())
}

/// The language the app should be in right now.
pub fn wanted_language() -> String {
    override_code().or_else(|| read_code(&language_file())).unwrap_or_else(|| "en".into())
}

fn catalog(code: &str) -> Option<HashMap<String, String>> {
    let (_, text) = CATALOGS.iter().find(|(c, _)| *c == code)?;
    let Value::Object(map) = serde_json::from_str(text).ok()? else { return None };
    Some(
        map.into_iter()
            .filter_map(|(k, v)| match v {
                Value::String(s) if !s.is_empty() => Some((k, s)),
                _ => None,
            })
            .collect(),
    )
}

/// Loads the language; true when it changed. The base language goes first
/// and the regional catalog over it (pt, then pt-BR), so a missing string
/// falls back toward English.
pub fn load(code: &str) -> bool {
    {
        let s = state().read().unwrap();
        if s.language == code && (code == "en" || !s.strings.is_empty()) {
            return false;
        }
    }
    let mut strings = HashMap::new();
    let base = code.split('-').next().unwrap_or(code);
    for c in [base, code] {
        if let Some(cat) = catalog(c) {
            strings.extend(cat);
        }
    }
    let mut s = state().write().unwrap();
    s.language = code.to_owned();
    s.strings = strings;
    true
}

pub fn reload() -> bool {
    load(&wanted_language())
}

pub fn language() -> String {
    state().read().unwrap().language.clone()
}

pub fn set_override(code: Option<&str>) -> bool {
    match code {
        None | Some("") => {
            let _ = std::fs::remove_file(override_file());
        }
        Some(c) if valid_code(c) => {
            if crate::store::write_atomically(&override_file(), format!("{c}\n").as_bytes()).is_err() {
                return false;
            }
        }
        _ => return false,
    }
    reload();
    true
}

/// Arabic, Hebrew, Persian and Urdu read right to left.
pub fn is_rtl(code: &str) -> bool {
    matches!(code.split('-').next().unwrap_or(""), "ar" | "he" | "fa" | "ur")
}

pub fn available() -> Vec<&'static str> {
    let mut v: Vec<&str> = CATALOGS.iter().map(|(c, _)| *c).collect();
    v.push("en");
    v.sort();
    v
}

/// The translation of an English string, or the English itself.
pub fn t(english: &str) -> String {
    state().read().unwrap().strings.get(english).cloned().unwrap_or_else(|| english.to_owned())
}

/// Translates and fills %1, %2… in one pass, so an argument that itself
/// contains "%2" is never touched.
pub fn tf(english: &str, args: &[&str]) -> String {
    fill(&t(english), args)
}

pub fn fill(pattern: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(pattern.len() + 16);
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%' {
            if let Some(d) = chars.peek().and_then(|d| d.to_digit(10)) {
                if d >= 1 && (d as usize) <= args.len() {
                    chars.next();
                    out.push_str(args[d as usize - 1]);
                    continue;
                }
            }
        }
        out.push(c);
    }
    out
}

/// Tests that switch the language take this, so they don't race.
#[cfg(test)]
pub static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_and_falls_back() {
        let _guard = TEST_LOCK.lock().unwrap();
        assert!(available().len() >= 50);
        load("uk");
        assert_eq!(t("Key bindings"), "Комбінації клавіш");
        assert_eq!(t("Not a string in any catalog"), "Not a string in any catalog");
        load("de");
        assert_eq!(t("Key bindings"), "Tastenkürzel");
        load("en");
        assert_eq!(t("Key bindings"), "Key bindings");
    }

    #[test]
    fn fills_placeholders_once() {
        assert_eq!(fill("%1 of %2", &["%2", "x"]), "%2 of x");
        assert_eq!(fill("100% %1", &["ok"]), "100% ok");
        assert_eq!(fill("%3", &["a"]), "%3");
    }

    #[test]
    fn every_catalog_parses_with_matching_placeholders() {
        let ph = regex::Regex::new(r"%\d").unwrap();
        for (code, text) in CATALOGS {
            let v: Value = serde_json::from_str(text).unwrap_or_else(|e| panic!("{code}: {e}"));
            for (k, val) in v.as_object().unwrap() {
                let mut a: Vec<_> = ph.find_iter(k).map(|m| m.as_str()).collect();
                let s = val.as_str().unwrap_or("");
                let mut b: Vec<_> = ph.find_iter(s).map(|m| m.as_str()).collect();
                a.sort();
                b.sort();
                if !s.is_empty() {
                    assert_eq!(a, b, "{code}: {k}");
                }
            }
        }
    }
}
