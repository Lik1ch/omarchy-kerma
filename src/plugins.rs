//! Omarchy shell plugins and the bar. Every change goes through Omarchy's
//! own commands (`omarchy-plugin-*`) and the shell's IPC
//! (`omarchy-shell shell …`); shell.json itself is never written here.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use regex::Regex;
use serde_json::{json, Value};

use crate::backend::Res;
use crate::i18n::{t, tf};
use crate::paths;
use crate::proc;
use crate::system::command_timeout;

/// The bar's areas, left to right.
pub const SECTIONS: [&str; 6] = ["left", "centerBegin", "center", "centerEnd", "tray", "right"];
/// Where a widget can be put (the clock's box "center" is left out, as
/// Omarchy itself does).
pub const PUT_SECTIONS: [&str; 5] = ["left", "centerBegin", "centerEnd", "tray", "right"];

pub fn section_name(s: &str) -> String {
    t(match s {
        "left" => "Left",
        "centerBegin" => "Before the clock",
        "center" => "Clock",
        "centerEnd" => "After the clock",
        "tray" => "Tray",
        "right" => "Right",
        other => return other.to_owned(),
    })
}

pub fn valid_id(id: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$").unwrap()).is_match(id)
}

#[derive(Debug, Clone, Default)]
pub struct Plugin {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub kinds: Vec<String>,
    pub first_party: bool,
    pub folder: Option<PathBuf>,
    pub enabled: bool,
    pub can_disable: bool,
    pub in_bar: bool,
    pub default_section: String,
}

impl Plugin {
    pub fn is_widget(&self) -> bool {
        self.kinds.iter().any(|k| k == "bar-widget")
    }
    pub fn folder_name(&self) -> String {
        self.folder.as_ref().and_then(|f| f.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }
}

#[derive(Debug, Clone, Default)]
pub struct BarEntry {
    pub id: String,
    /// Its place in the shell's list for the section.
    pub index: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    /// False when the shell didn't answer (it isn't running).
    pub shell: bool,
    pub plugins: Vec<Plugin>,
    pub bar: Vec<(String, Vec<BarEntry>)>,
}

impl Snapshot {
    pub fn name_of(&self, id: &str) -> String {
        self.plugins.iter().find(|p| p.id == id).map(|p| p.name.clone()).unwrap_or_else(|| id.to_owned())
    }
}

/// Untrusted text from a manifest: printable, one paragraph, capped.
fn clean(value: Option<&Value>, limit: usize) -> String {
    let s = value.and_then(Value::as_str).unwrap_or("");
    let cleaned: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(limit).collect()
}

fn shell_call(args: &[&str]) -> Option<Value> {
    let mut all = vec!["shell"];
    all.extend_from_slice(args);
    let r = proc::run_timeout("omarchy-shell", &all, 10_000);
    if !r.ok {
        return None;
    }
    serde_json::from_str(&r.out).ok()
}

pub fn plugins_dir() -> PathBuf {
    paths::config_home().join("omarchy/plugins")
}

fn read_manifest(folder: &std::path::Path) -> Value {
    let path = folder.join("manifest.json");
    match std::fs::metadata(&path) {
        Ok(m) if m.len() < 256 * 1024 => {
            std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null)
        }
        _ => Value::Null,
    }
}

pub fn parse_bar(config: &Value) -> Vec<(String, Vec<BarEntry>)> {
    let layout = &config["bar"]["layout"];
    SECTIONS
        .iter()
        .map(|s| {
            let entries = layout[*s]
                .as_array()
                .map(|a| {
                    a.iter()
                        .enumerate()
                        .filter_map(|(i, e)| {
                            let id = e.as_str().or_else(|| e["id"].as_str())?;
                            Some(BarEntry { id: id.to_owned(), index: i })
                        })
                        .collect()
                })
                .unwrap_or_default();
            (s.to_string(), entries)
        })
        .collect()
}

pub fn snapshot() -> Snapshot {
    let listed = shell_call(&["listPlugins"]);
    let config = shell_call(&["listShellConfig"]).unwrap_or_else(|| {
        std::fs::read_to_string(paths::config_home().join("omarchy/shell.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or(Value::Null)
    });
    let bar = parse_bar(&config);
    let in_bar: Vec<String> = bar.iter().flat_map(|(_, e)| e.iter().map(|x| x.id.clone())).collect();

    // The plugin's id is in its manifest; the folder name can differ.
    let mut folders: HashMap<String, PathBuf> = HashMap::new();
    for entry in std::fs::read_dir(plugins_dir()).into_iter().flatten().flatten() {
        let path = entry.path();
        if let Some(id) = read_manifest(&path)["id"].as_str().filter(|i| valid_id(i)) {
            folders.insert(id.to_owned(), path);
        }
    }

    let mut by_id: HashMap<String, Value> = HashMap::new();
    if let Some(Value::Array(list)) = &listed {
        for p in list {
            if let Some(id) = p["id"].as_str().filter(|i| valid_id(i)) {
                by_id.insert(id.to_owned(), p.clone());
            }
        }
    }
    for id in folders.keys() {
        by_id.entry(id.clone()).or_insert_with(|| json!({"id": id, "enabled": false}));
    }
    let mut plugins: Vec<Plugin> = by_id
        .into_iter()
        .map(|(id, item)| {
            let folder = folders.get(&id).cloned();
            let manifest = folder.as_deref().map(read_manifest).unwrap_or(Value::Null);
            let kinds_v = if item["kinds"].is_array() { &item["kinds"] } else { &manifest["kinds"] };
            let kinds = kinds_v.as_array().map(|a| a.iter().filter_map(|k| k.as_str().map(str::to_owned)).collect()).unwrap_or_default();
            let name = clean(item.get("name").or(manifest.get("name")), 80);
            Plugin {
                name: if name.is_empty() { id.clone() } else { name },
                version: clean(manifest.get("version"), 40),
                author: clean(manifest.get("author"), 80),
                description: clean(manifest.get("description").or(manifest["barWidget"].get("description")), 1200),
                kinds,
                first_party: item["firstParty"].as_bool().unwrap_or(false),
                folder,
                enabled: item["enabled"].as_bool().unwrap_or(false),
                can_disable: item["canDisable"].as_bool() != Some(false),
                in_bar: in_bar.contains(&id),
                default_section: manifest["barWidget"]["defaultSection"].as_str().unwrap_or("").to_owned(),
                id,
            }
        })
        .collect();
    plugins.sort_by_key(|p| (p.first_party, p.name.to_lowercase()));
    Snapshot { shell: listed.is_some(), plugins, bar }
}

fn checked(id: &str) -> Result<(), String> {
    if valid_id(id) {
        Ok(())
    } else {
        Err(tf("Not a plugin id: %1", &[id]))
    }
}

/// A widget goes into the bar; any other kind is switched on.
pub fn enable(p: &Plugin, section: Option<&str>) -> Res {
    checked(&p.id)?;
    let mut args = vec![p.id.as_str()];
    if let Some(s) = section.filter(|s| PUT_SECTIONS.contains(s)) {
        args.push(s);
    }
    command_timeout("omarchy-plugin-enable", &args, 30_000, Some(tf("%1 switched on", &[&p.name])))
}

/// A widget leaves the bar; any other kind is switched off.
pub fn disable(p: &Plugin) -> Res {
    checked(&p.id)?;
    command_timeout("omarchy-plugin-disable", &[&p.id], 30_000, Some(tf("%1 switched off", &[&p.name])))
}

pub fn update(p: &Plugin) -> Res {
    let folder = p.folder_name();
    if folder.is_empty() || !valid_id(&folder) {
        return Err(t("Only plugins installed from a repository can be updated."));
    }
    command_timeout("omarchy-plugin-update", &[&folder, "--yes"], 180_000, Some(tf("%1 updated", &[&p.name])))
}

pub fn remove(p: &Plugin) -> Res {
    let folder = p.folder_name();
    if folder.is_empty() || !valid_id(&folder) {
        return Err(t("This plugin is part of Omarchy and can't be removed."));
    }
    if p.in_bar {
        let _ = proc::run_timeout("omarchy-plugin-disable", &[&p.id], 30_000);
    }
    command_timeout("omarchy-plugin-remove", &[&folder, "--yes"], 60_000, Some(tf("%1 removed", &[&p.name])))
}

/// Moves one bar entry; `index` counts the target section without it.
pub fn move_widget(id: &str, from_section: &str, from_index: usize, section: &str, index: usize) -> Res {
    checked(id)?;
    if !SECTIONS.contains(&from_section) || !SECTIONS.contains(&section) {
        return Ok(None);
    }
    let placement = json!({"fromSection": from_section, "fromIndex": from_index, "section": section, "index": index}).to_string();
    let r = proc::run_timeout("omarchy-shell", &["shell", "moveBarWidget", id, &placement], 10_000);
    let out = r.out.trim();
    if r.ok && (out.is_empty() || out == "ok") {
        Ok(None)
    } else {
        Err(tf("The bar did not accept the change:\n%1", &[if out.is_empty() { r.err.trim() } else { out }]))
    }
}

/// Opens a terminal that installs a plugin from a git repository.
pub fn add_from_url(url: &str) -> Res {
    static RE: OnceLock<Regex> = OnceLock::new();
    let url = url.trim();
    if !RE.get_or_init(|| Regex::new(r"^https://[A-Za-z0-9.-]+(:[0-9]{1,5})?/[A-Za-z0-9._~/-]+$").unwrap()).is_match(url) {
        return Err(t("Give the https address of the plugin's git repository."));
    }
    crate::system::open_terminal(&format!("omarchy plugin add {} --enable", crate::store::shell_quote(url)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_bar() {
        let config = json!({"bar": {"layout": {"left": ["omarchy.workspaces", {"id": "x.weather", "unit": "c"}], "right": ["omarchy.battery"]}}});
        let bar = parse_bar(&config);
        assert_eq!(bar.len(), 6);
        assert_eq!(bar[0].1.len(), 2);
        assert_eq!(bar[0].1[1].id, "x.weather");
        assert_eq!(bar[5].1[0].id, "omarchy.battery");
        assert!(valid_id("io.github.lik1ch.kerma"));
        assert!(!valid_id("../evil"));
        assert!(add_from_url("https://github.com/a/b.git; rm -rf ~").is_err());
        assert_eq!(clean(Some(&json!("a\nb\t  c")), 3), "a b");
    }
}
