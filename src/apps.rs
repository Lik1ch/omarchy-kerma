//! Installed apps, as the app launcher sees them (desktop entries), with
//! what each one is (a package, a Flatpak, a web app…) so it can be removed.
//! Removal goes through Omarchy's own `omarchy-remove-launcher-entry`, the
//! command behind "remove" in the Omarchy launcher; uninstalling a package
//! opens a terminal for the sudo password.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::backend::Res;
use crate::i18n::{t, tf};
use crate::paths;
use crate::proc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// From an Arch package: its name.
    Package(String),
    Flatpak(String),
    WebApp,
    Terminal,
    /// A launcher in the user's own folder, not from any package.
    Launcher,
    Unknown,
}

#[derive(Debug, Clone)]
pub struct App {
    pub path: PathBuf,
    /// The desktop file name, e.g. "firefox.desktop".
    pub id: String,
    pub name: String,
    pub comment: String,
    /// An icon name from the theme, or a path to an image.
    pub icon: String,
    pub kind: Kind,
    /// Installed size of the package, as pacman prints it.
    pub size: String,
}

impl App {
    pub fn kind_label(&self) -> String {
        match &self.kind {
            Kind::Package(p) => tf("package %1", &[p]),
            Kind::Flatpak(id) => format!("Flatpak · {id}"),
            Kind::WebApp => t("web app"),
            Kind::Terminal => t("terminal app"),
            Kind::Launcher => t("own launcher"),
            Kind::Unknown => String::new(),
        }
    }
}

pub fn application_dirs() -> Vec<PathBuf> {
    let data_home = match std::env::var_os("XDG_DATA_HOME") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => paths::home().join(".local/share"),
    };
    let mut dirs = vec![data_home.join("applications")];
    let system = std::env::var("XDG_DATA_DIRS").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    for d in system.split(':').filter(|d| !d.is_empty()) {
        dirs.push(PathBuf::from(d).join("applications"));
    }
    dirs
}

/// The [Desktop Entry] group's keys, localized ones ("Name[uk]") included.
pub fn parse_entry(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut in_main = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_main = line == "[Desktop Entry]";
            continue;
        }
        if !in_main || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            map.entry(k.trim().to_owned()).or_insert_with(|| v.trim().to_owned());
        }
    }
    map
}

/// A key in the app's language: Name[pt_BR], then Name[pt], then Name.
pub fn localized(entry: &HashMap<String, String>, key: &str, language: &str) -> Option<String> {
    let full = language.replace('-', "_");
    let base = language.split('-').next().unwrap_or(language);
    [format!("{key}[{full}]"), format!("{key}[{base}]"), key.to_owned()]
        .iter()
        .find_map(|k| entry.get(k).filter(|v| !v.is_empty()).cloned())
}

fn classify(entry: &HashMap<String, String>, user_file: bool) -> Kind {
    let exec = entry.get("Exec").map(String::as_str).unwrap_or("");
    if let Some(id) = entry.get("X-Flatpak") {
        return Kind::Flatpak(id.clone());
    }
    if exec.contains("omarchy-launch-webapp") || exec.contains("omarchy-webapp-handler") {
        return Kind::WebApp;
    }
    let terminal = regex::Regex::new(r"(^|\s)(\$TERMINAL|xdg-terminal-exec)\s.*-e(\s|$)").unwrap();
    if user_file && terminal.is_match(exec) {
        return Kind::Terminal;
    }
    if user_file {
        return Kind::Launcher;
    }
    Kind::Unknown
}

/// Which package owns each file, in one pacman call.
fn owners(files: &[&Path]) -> HashMap<PathBuf, String> {
    let mut map = HashMap::new();
    if files.is_empty() {
        return map;
    }
    let args: Vec<String> = std::iter::once("-Qo".to_owned()).chain(files.iter().map(|f| f.to_string_lossy().into_owned())).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = proc::run_with_env("pacman", &args, 20_000, &[("LC_ALL", "C")]).out;
    let re = regex::Regex::new(r"^(.+) is owned by (\S+) \S+$").unwrap();
    for line in out.lines() {
        if let Some(c) = re.captures(line.trim()) {
            map.insert(PathBuf::from(&c[1]), c[2].to_owned());
        }
    }
    map
}

/// Installed sizes for packages, in one pacman call.
fn sizes(packages: &[String]) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if packages.is_empty() {
        return map;
    }
    let mut args = vec!["-Qi"];
    args.extend(packages.iter().map(String::as_str));
    let out = proc::run_with_env("pacman", &args, 20_000, &[("LC_ALL", "C")]).out;
    let mut name = String::new();
    for line in out.lines() {
        if let Some((k, v)) = line.split_once(':') {
            match k.trim() {
                "Name" => name = v.trim().to_owned(),
                "Installed Size" => {
                    map.insert(name.clone(), v.trim().replace("MiB", "MB").replace("KiB", "KB").replace("GiB", "GB"));
                }
                _ => {}
            }
        }
    }
    map
}

/// Every app the launcher shows, by name.
pub fn scan() -> Vec<App> {
    let dirs = application_dirs();
    let user_dir = dirs[0].clone();
    let mut seen: HashMap<String, ()> = HashMap::new();
    let mut found: Vec<(App, HashMap<String, String>)> = Vec::new();
    for dir in &dirs {
        let Ok(read) = std::fs::read_dir(dir) else { continue };
        let mut files: Vec<PathBuf> = read.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "desktop")).collect();
        files.sort();
        for path in files {
            let id = path.file_name().unwrap().to_string_lossy().into_owned();
            // The first folder wins, as in the launcher: a user file hides
            // the system one with the same name.
            if seen.insert(id.clone(), ()).is_some() {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            let e = parse_entry(&text);
            if e.get("Type").map(String::as_str) != Some("Application")
                || e.get("NoDisplay").is_some_and(|v| v == "true")
                || e.get("Hidden").is_some_and(|v| v == "true")
            {
                continue;
            }
            let user_file = dir == &user_dir;
            let language = crate::i18n::language();
            let app = App {
                kind: classify(&e, user_file),
                name: localized(&e, "Name", &language).unwrap_or_else(|| id.trim_end_matches(".desktop").to_owned()),
                comment: localized(&e, "Comment", &language).or_else(|| localized(&e, "GenericName", &language)).unwrap_or_default(),
                icon: e.get("Icon").cloned().unwrap_or_default(),
                id,
                path,
                size: String::new(),
            };
            found.push((app, e));
        }
    }
    let unknown: Vec<&Path> = found.iter().filter(|(a, _)| a.kind == Kind::Unknown).map(|(a, _)| a.path.as_path()).collect();
    let owners = owners(&unknown);
    let mut packages: Vec<String> = owners.values().cloned().collect();
    packages.sort();
    packages.dedup();
    let sizes = sizes(&packages);
    let mut apps: Vec<App> = found
        .into_iter()
        .map(|(mut a, _)| {
            if a.kind == Kind::Unknown {
                if let Some(p) = owners.get(&a.path) {
                    a.size = sizes.get(p).cloned().unwrap_or_default();
                    a.kind = Kind::Package(p.clone());
                }
            }
            a
        })
        .collect();
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

/// Removes the app the way the Omarchy launcher does. Ok(true) when a
/// terminal opened to finish it (a package asks for the sudo password there).
pub fn remove(app: &App) -> Result<bool, String> {
    if app.id.contains('/') || app.id.starts_with('-') {
        return Err(tf("Could not remove %1", &[&app.name]));
    }
    if proc::exists("omarchy-remove-launcher-entry") {
        let r = proc::run_timeout("omarchy-remove-launcher-entry", &[&app.id, &app.name], 60_000);
        if r.ok {
            return Ok(r.out.lines().any(|l| l.trim() == "terminal"));
        }
        let err = format!("{}{}", r.out, r.err);
        return Err(tf("Could not remove %1:\n%2", &[&app.name, err.trim()]));
    }
    // Older Omarchy without that command.
    match &app.kind {
        Kind::Launcher | Kind::WebApp | Kind::Terminal => {
            std::fs::remove_file(&app.path).map_err(|e| e.to_string())?;
            Ok(false)
        }
        Kind::Package(p) => crate::system::open_terminal(&format!("sudo pacman -Rns {}", crate::store::shell_quote(p))).map(|_| true),
        Kind::Flatpak(id) => crate::system::open_terminal(&format!("flatpak uninstall {}", crate::store::shell_quote(id))).map(|_| true),
        Kind::Unknown => Err(tf("Don't know how to remove %1", &[&app.name])),
    }
}

pub fn launch(app: &App) -> Res {
    let id = app.id.trim_end_matches(".desktop").to_owned();
    if proc::spawn("gtk-launch", &[&id]) || proc::spawn("uwsm-app", &["--", &app.id]) {
        Ok(None)
    } else {
        Err(tf("Could not start %1", &[&app.name]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_entries() {
        let text = "[Desktop Entry]\nType=Application\nName=Telegram\nName[uk]=Телеграм\nExec=telegram-desktop -- %u\nIcon=telegram\n\n[Desktop Action quit]\nName=Quit\nExec=x\n";
        let e = parse_entry(text);
        assert_eq!(e["Name"], "Telegram");
        assert_eq!(e["Exec"], "telegram-desktop -- %u");
        assert_eq!(localized(&e, "Name", "uk").as_deref(), Some("Телеграм"));
        assert_eq!(localized(&e, "Name", "pt-BR").as_deref(), Some("Telegram"));
        assert_eq!(classify(&e, false), Kind::Unknown);
        assert_eq!(classify(&e, true), Kind::Launcher);
        let web = parse_entry("[Desktop Entry]\nExec=omarchy-launch-webapp https://hey.com\n");
        assert_eq!(classify(&web, true), Kind::WebApp);
        let tui = parse_entry("[Desktop Entry]\nExec=xdg-terminal-exec --app-id=TUI.float -e lazydocker\n");
        assert_eq!(classify(&tui, true), Kind::Terminal);
        let fp = parse_entry("[Desktop Entry]\nX-Flatpak=org.gimp.GIMP\nExec=flatpak run org.gimp.GIMP\n");
        assert_eq!(classify(&fp, false), Kind::Flatpak("org.gimp.GIMP".into()));
    }
}
