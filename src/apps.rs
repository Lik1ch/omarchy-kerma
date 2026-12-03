//! Installed apps, as the app launcher sees them (desktop entries), and what
//! can be managed for each, like the Apps section of a phone's settings:
//! uninstall, force stop, permissions (Flatpak sandbox and portals), start at
//! login, show in the menu, default for its file types, storage.
//!
//! Removal goes through Omarchy's own `omarchy-remove-launcher-entry`, the
//! command behind "remove" in the Omarchy launcher; uninstalling a package
//! opens a terminal for the sudo password.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::backend::{Backend, Res};
use crate::i18n::{t, tf};
use crate::paths;
use crate::proc;
use crate::store::write_atomically;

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
    pub exec: String,
    pub wm_class: String,
    pub mime_types: Vec<String>,
    /// Hidden from the app menu here (Kerma's NoDisplay override).
    pub hidden: bool,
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

    /// The program the launcher runs, without wrappers and arguments.
    pub fn binary(&self) -> String {
        let words = self.exec.split_whitespace().filter(|w| !w.starts_with('%'));
        for w in words {
            let w = w.trim_matches('"');
            if w == "env" || w.contains('=') || w == "uwsm-app" || w == "uwsm" || w == "app" || w == "--" || w.starts_with('-') {
                continue;
            }
            return Path::new(w).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        }
        String::new()
    }
}

pub fn data_home() -> PathBuf {
    match std::env::var_os("XDG_DATA_HOME") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => paths::home().join(".local/share"),
    }
}

fn cache_home() -> PathBuf {
    match std::env::var_os("XDG_CACHE_HOME") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => paths::home().join(".cache"),
    }
}

pub fn application_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![data_home().join("applications")];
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

/// pacman -Qi fields for packages, in one call.
fn package_info(packages: &[String]) -> HashMap<String, HashMap<String, String>> {
    let mut map: HashMap<String, HashMap<String, String>> = HashMap::new();
    if packages.is_empty() {
        return map;
    }
    let mut args = vec!["-Qi"];
    args.extend(packages.iter().map(String::as_str));
    let out = proc::run_with_env("pacman", &args, 20_000, &[("LC_ALL", "C")]).out;
    let mut name = String::new();
    for line in out.lines() {
        if let Some((k, v)) = line.split_once(" : ") {
            let (k, v) = (k.trim().to_owned(), v.trim().to_owned());
            if k == "Name" {
                name = v.clone();
            }
            map.entry(name.clone()).or_default().insert(k, v);
        }
    }
    map
}

fn pretty_size(text: &str) -> String {
    text.replace("MiB", "MB").replace("KiB", "KB").replace("GiB", "GB")
}

const HIDDEN_KEY: &str = "X-Kerma-Hidden";
const COPY_KEY: &str = "X-Kerma-Copy";

/// Every app the launcher shows (and those hidden here), by name.
pub fn scan() -> Vec<App> {
    let dirs = application_dirs();
    let user_dir = dirs[0].clone();
    let language = crate::i18n::language();
    let mut seen: HashSet<String> = HashSet::new();
    let mut hidden: HashSet<String> = HashSet::new();
    let mut found: Vec<App> = Vec::new();
    for dir in &dirs {
        let Ok(read) = std::fs::read_dir(dir) else { continue };
        let mut files: Vec<PathBuf> = read.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "desktop")).collect();
        files.sort();
        for path in files {
            let id = path.file_name().unwrap().to_string_lossy().into_owned();
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            let e = parse_entry(&text);
            let user_file = dir == &user_dir;
            // A copy Kerma made to hide a system app stands in for it: the
            // app itself is read from the system file further down.
            if user_file && e.get(COPY_KEY).is_some_and(|v| v == "true") {
                hidden.insert(id);
                continue;
            }
            // The first folder wins, as in the launcher.
            if !seen.insert(id.clone()) {
                continue;
            }
            let marked = e.get(HIDDEN_KEY).is_some_and(|v| v == "true");
            if e.get("Type").map(String::as_str) != Some("Application")
                || (e.get("NoDisplay").is_some_and(|v| v == "true") && !marked)
                || e.get("Hidden").is_some_and(|v| v == "true")
            {
                continue;
            }
            found.push(App {
                kind: classify(&e, user_file),
                name: localized(&e, "Name", &language).unwrap_or_else(|| id.trim_end_matches(".desktop").to_owned()),
                comment: localized(&e, "Comment", &language).or_else(|| localized(&e, "GenericName", &language)).unwrap_or_default(),
                icon: e.get("Icon").cloned().unwrap_or_default(),
                exec: e.get("Exec").cloned().unwrap_or_default(),
                wm_class: e.get("StartupWMClass").cloned().unwrap_or_default(),
                mime_types: e.get("MimeType").map(|m| m.split(';').filter(|s| !s.is_empty()).map(str::to_owned).collect()).unwrap_or_default(),
                hidden: marked || hidden.contains(&id),
                id,
                path,
                size: String::new(),
            });
        }
    }
    let unknown: Vec<&Path> = found.iter().filter(|a| a.kind == Kind::Unknown).map(|a| a.path.as_path()).collect();
    let owners = owners(&unknown);
    let mut packages: Vec<String> = owners.values().cloned().collect();
    packages.sort();
    packages.dedup();
    let info = package_info(&packages);
    for a in found.iter_mut() {
        if a.kind == Kind::Unknown {
            if let Some(p) = owners.get(&a.path) {
                a.size = info.get(p).and_then(|i| i.get("Installed Size")).map(|s| pretty_size(s)).unwrap_or_default();
                a.kind = Kind::Package(p.clone());
            }
        }
    }
    found.sort_by_key(|a| a.name.to_lowercase());
    found
}

pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty() && !id.starts_with('-') && id.ends_with(".desktop") && id.chars().all(|c| c.is_ascii_alphanumeric() || "._+-@".contains(c))
}

/// Removes the app the way the Omarchy launcher does. Ok(true) when a
/// terminal opened to finish it (a package asks for the sudo password there).
pub fn remove(app: &App) -> Result<bool, String> {
    if !valid_id(&app.id) {
        return Err(tf("Could not remove %1", &[&app.name]));
    }
    // A hiding copy goes first, so the real launcher is what gets removed.
    let _ = set_hidden(app, false);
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

// ---- Details ---------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DirKind {
    Data,
    Cache,
}

#[derive(Debug, Clone)]
pub struct AppDir {
    pub path: PathBuf,
    pub kind: DirKind,
    pub bytes: u64,
}

#[derive(Debug, Clone)]
pub struct Permission {
    /// For `flatpak override`: ("share", "network"), ("socket", "pulseaudio")…
    pub flag: (&'static str, &'static str),
    pub title: String,
    pub subtitle: String,
    pub on: bool,
    pub changed: bool,
}

#[derive(Debug, Clone)]
pub struct PortalPermission {
    pub table: &'static str,
    pub object: &'static str,
    pub title: String,
    /// None: never asked yet.
    pub allowed: Option<bool>,
}

#[derive(Debug, Clone, Default)]
pub struct Details {
    pub version: String,
    pub description: String,
    pub url: String,
    pub installed: String,
    pub pids: Vec<i32>,
    pub default_for: Vec<String>,
    pub dirs: Vec<AppDir>,
    pub permissions: Vec<Permission>,
    pub portals: Vec<PortalPermission>,
    pub has_overrides: bool,
    pub mic: bool,
    pub camera: bool,
}

impl Details {
    pub fn bytes(&self, kind: DirKind) -> u64 {
        self.dirs.iter().filter(|d| d.kind == kind).map(|d| d.bytes).sum()
    }
}

pub fn human_bytes(n: u64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut u = 0;
    while v >= 1000.0 && u < units.len() - 1 {
        v /= 1000.0;
        u += 1;
    }
    if u == 0 {
        format!("{n} B")
    } else {
        format!("{:.1} {}", v, units[u])
    }
}

fn dir_size(path: &Path) -> u64 {
    let out = proc::run_timeout("du", &["-sb", &path.to_string_lossy()], 15_000).out;
    out.split_whitespace().next().and_then(|n| n.parse().ok()).unwrap_or(0)
}

/// Folders an app keeps its settings and cache in, found by name: the
/// Flatpak id, or the package, binary, window class and desktop file names.
/// Only exact (case-insensitive) matches count.
pub fn app_dirs(app: &App) -> Vec<(PathBuf, DirKind)> {
    if let Kind::Flatpak(id) = &app.kind {
        let base = paths::home().join(".var/app").join(id);
        return [("config", DirKind::Data), ("data", DirKind::Data), ("cache", DirKind::Cache)]
            .into_iter()
            .map(|(d, k)| (base.join(d), k))
            .filter(|(p, _)| p.is_dir())
            .collect();
    }
    let mut names: Vec<String> = vec![app.binary(), app.wm_class.clone(), app.id.trim_end_matches(".desktop").to_owned()];
    if let Kind::Package(p) = &app.kind {
        names.push(p.clone());
    }
    // Reverse-DNS ids (org.gnome.Nautilus) also by their last part.
    if let Some(last) = app.id.trim_end_matches(".desktop").rsplit('.').next() {
        names.push(last.to_owned());
    }
    let names: HashSet<String> = names.into_iter().filter(|n| n.len() >= 3).map(|n| n.to_lowercase()).collect();
    // Shared folders no single app owns.
    let never = ["omarchy", "hypr", "systemd", "fontconfig", "gtk-3.0", "gtk-4.0", "pulse", "dconf", "applications", "icons", "kerma", "mimeapps.list"];
    let mut out = Vec::new();
    for (root, kind) in [(paths::config_home(), DirKind::Data), (data_home(), DirKind::Data), (cache_home(), DirKind::Cache)] {
        let Ok(read) = std::fs::read_dir(&root) else { continue };
        for e in read.flatten() {
            let n = e.file_name().to_string_lossy().to_lowercase();
            if names.contains(&n) && !never.contains(&n.as_str()) && e.path().is_dir() {
                out.push((e.path(), kind.clone()));
            }
        }
    }
    out
}

fn running_pids(app: &App) -> Vec<i32> {
    if let Kind::Flatpak(id) = &app.kind {
        let out = proc::run_timeout("flatpak", &["ps", "--columns=application,pid"], 5000).out;
        return out
            .lines()
            .filter_map(|l| {
                let mut f = l.split_whitespace();
                (f.next()? == id).then(|| f.next()?.parse().ok()).flatten()
            })
            .collect();
    }
    let binary = app.binary();
    // Web apps and terminal apps run inside a browser or terminal shared
    // with other windows, so they are not stopped by name.
    if binary.is_empty() || matches!(app.kind, Kind::WebApp | Kind::Terminal) {
        return Vec::new();
    }
    // /proc/<pid>/comm is cut to 15 bytes.
    let comm: String = binary.chars().take(15).collect();
    let me = std::process::id() as i32;
    std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let pid: i32 = e.file_name().to_string_lossy().parse().ok()?;
            let c = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
            (c.trim() == comm && pid != me).then_some(pid)
        })
        .collect()
}

pub fn force_stop(app: &App, pids: &[i32]) -> Res {
    if let Kind::Flatpak(id) = &app.kind {
        return crate::system::command("flatpak", &["kill", id], Some(tf("%1 stopped", &[&app.name])));
    }
    for pid in pids {
        unsafe {
            libc::kill(*pid, libc::SIGTERM);
        }
    }
    Ok(Some(tf("%1 stopped", &[&app.name])))
}

fn mimeapps() -> PathBuf {
    paths::config_home().join("mimeapps.list")
}

/// The file types the user's mimeapps.list opens with this app by default.
fn default_for(app: &App) -> Vec<String> {
    let text = std::fs::read_to_string(mimeapps()).unwrap_or_default();
    let mut section = String::new();
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            section = line.to_owned();
            continue;
        }
        if section != "[Default Applications]" {
            continue;
        }
        if let Some((mime, apps)) = line.split_once('=') {
            if apps.split(';').next().map(str::trim) == Some(app.id.as_str()) {
                out.push(mime.trim().to_owned());
            }
        }
    }
    out
}

pub fn make_default(app: &App) -> Res {
    if app.mime_types.is_empty() || !valid_id(&app.id) {
        return Ok(None);
    }
    let mut args = vec!["default", app.id.as_str()];
    args.extend(app.mime_types.iter().map(String::as_str));
    crate::system::command("xdg-mime", &args, Some(tf("%1 opens its file types by default", &[&app.name])))
}

/// Flatpak's own sandbox: what the app was built with plus the user's
/// overrides ("!x" in an override takes x away).
fn parse_context(text: &str) -> HashMap<String, Vec<String>> {
    let mut map = HashMap::new();
    let mut in_context = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_context = line == "[Context]";
            continue;
        }
        if in_context {
            if let Some((k, v)) = line.split_once('=') {
                map.insert(k.trim().to_owned(), v.split(';').filter(|s| !s.is_empty()).map(str::to_owned).collect());
            }
        }
    }
    map
}

const SANDBOX: &[(&str, &str, &str, &str, &str)] = &[
    // (context key, value, override flag, title, subtitle)
    ("shared", "network", "share", "Network", "Internet and local network"),
    ("sockets", "pulseaudio", "socket", "Sound and microphone", "Play sound and record from microphones"),
    ("filesystems", "home", "filesystem", "Home folder", "Read and change your files"),
    ("filesystems", "host", "filesystem", "All files", "Every file on the computer"),
    ("devices", "all", "device", "Devices", "Cameras, game controllers and other devices"),
    ("allow", "bluetooth", "allow", "Bluetooth", "Talk to Bluetooth devices directly"),
    ("sockets", "x11", "socket", "Old display system (X11)", "Can see other X11 windows and keystrokes"),
];

const PORTALS: &[(&str, &str, &str)] =
    &[("devices", "camera", "Camera"), ("background", "background", "Run in the background"), ("notifications", "notification", "Notifications"), ("location", "location", "Location")];

fn flatpak_permissions(id: &str) -> (Vec<Permission>, Vec<PortalPermission>, bool) {
    let base = parse_context(&proc::run_timeout("flatpak", &["info", "--show-permissions", id], 10_000).out);
    let over = parse_context(&proc::run_timeout("flatpak", &["override", "--user", "--show", id], 10_000).out);
    let has = |m: &HashMap<String, Vec<String>>, k: &str, v: &str| m.get(k).is_some_and(|l| l.iter().any(|x| x == v));
    let permissions = SANDBOX
        .iter()
        .map(|(k, v, flag, title, sub)| {
            let removed = has(&over, k, &format!("!{v}"));
            let added = has(&over, k, v);
            Permission {
                flag: (flag, v),
                title: t(title),
                subtitle: t(sub),
                on: added || (has(&base, k, v) && !removed),
                changed: added || removed,
            }
        })
        .collect();
    // Portal answers live in the permission store, per table.
    let mut portals = Vec::new();
    let out = proc::run_timeout("flatpak", &["permission-show", id], 10_000).out;
    for (table, object, title) in PORTALS {
        let allowed = out.lines().find_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            (f.len() >= 4 && f[0] == *table && f[1] == *object && f[2] == id).then(|| f[3].starts_with("yes"))
        });
        portals.push(PortalPermission { table, object, title: t(title), allowed });
    }
    (permissions, portals, !over.is_empty())
}

pub fn set_permission(app: &App, p: &Permission, on: bool) -> Res {
    let Kind::Flatpak(id) = &app.kind else { return Ok(None) };
    let (flag, value) = p.flag;
    let arg = if on { format!("--{flag}={value}") } else { format!("--no{flag}={value}") };
    // --share/--unshare are the one pair that is not --x/--nox.
    let arg = if flag == "share" && !on { format!("--unshare={value}") } else if flag == "allow" && !on { format!("--disallow={value}") } else { arg };
    crate::system::command("flatpak", &["override", "--user", &arg, id], Some(t("Takes effect the next time the app starts")))
}

pub fn set_portal(app: &App, p: &PortalPermission, allow: bool) -> Res {
    let Kind::Flatpak(id) = &app.kind else { return Ok(None) };
    crate::system::command("flatpak", &["permission-set", p.table, p.object, id, if allow { "yes" } else { "no" }], None)
}

pub fn reset_permissions(app: &App) -> Res {
    let Kind::Flatpak(id) = &app.kind else { return Ok(None) };
    crate::system::command("flatpak", &["override", "--user", "--reset", id], Some(t("Permissions reset")))
}

pub fn details(app: &App) -> Details {
    let mut d = Details::default();
    match &app.kind {
        Kind::Package(p) => {
            if let Some(i) = package_info(std::slice::from_ref(p)).remove(p) {
                d.version = i.get("Version").cloned().unwrap_or_default();
                d.description = i.get("Description").cloned().unwrap_or_default();
                d.url = i.get("URL").cloned().filter(|u| u != "None").unwrap_or_default();
                d.installed = i.get("Install Date").cloned().unwrap_or_default();
            }
        }
        Kind::Flatpak(id) => {
            let out = proc::run_with_env("flatpak", &["info", id], 10_000, &[("LC_ALL", "C")]).out;
            for line in out.lines() {
                if let Some((k, v)) = line.split_once(':') {
                    match k.trim() {
                        "Version" => d.version = v.trim().to_owned(),
                        "Installed" => d.installed = v.trim().to_owned(),
                        _ => {}
                    }
                }
            }
            let (perms, portals, has) = flatpak_permissions(id);
            d.permissions = perms;
            d.portals = portals;
            d.has_overrides = has;
        }
        _ => {}
    }
    d.pids = running_pids(app);
    d.default_for = default_for(app);
    d.dirs = app_dirs(app).into_iter().map(|(path, kind)| AppDir { bytes: dir_size(&path), path, kind }).collect();
    // Who uses the microphone or camera, matched by program name.
    let name = app.binary().to_lowercase();
    if !name.is_empty() {
        d.mic = crate::security::mic_users().iter().any(|u| u.to_lowercase().contains(&name));
        d.camera = crate::security::camera_users().iter().any(|u| u.to_lowercase().starts_with(&name.chars().take(15).collect::<String>()));
    }
    d
}

/// Empties the cache folders, or (data) the app's settings and data too.
pub fn clear(app: &App, kind: DirKind) -> Res {
    for (path, k) in app_dirs(app) {
        // Clearing data takes the cache with it, like on a phone.
        if kind == DirKind::Cache && k != DirKind::Cache {
            continue;
        }
        // Only folders inside the home folder, never a symlink out of it.
        if !path.starts_with(paths::home()) || path.symlink_metadata().map(|m| m.file_type().is_symlink()).unwrap_or(true) {
            continue;
        }
        std::fs::remove_dir_all(&path).map_err(|e| tf("Could not delete %1: %2", &[&paths::tilde(&path), &e.to_string()]))?;
    }
    Ok(Some(if kind == DirKind::Cache { t("Cache cleared") } else { t("App data cleared") }))
}

// ---- Show in menu, start at login --------------------------------------------

/// Hides the app from the menu with NoDisplay, in a copy in the user's own
/// applications folder (or in the user's own file), marked so it can be undone.
pub fn set_hidden(app: &App, hide: bool) -> Res {
    if !valid_id(&app.id) {
        return Ok(None);
    }
    let user = data_home().join("applications").join(&app.id);
    let own = app.path == user;
    if hide {
        let text = std::fs::read_to_string(&app.path).map_err(|e| e.to_string())?;
        let mut lines: Vec<String> = Vec::new();
        let mut done = false;
        for line in text.lines() {
            if line.starts_with("NoDisplay=") || line.starts_with(HIDDEN_KEY) || line.starts_with(COPY_KEY) {
                continue;
            }
            lines.push(line.to_owned());
            if line.trim() == "[Desktop Entry]" && !done {
                lines.push("NoDisplay=true".into());
                lines.push(format!("{}=true", if own { HIDDEN_KEY } else { COPY_KEY }));
                done = true;
            }
        }
        write_atomically(&user, (lines.join("\n") + "\n").as_bytes())?;
        Ok(Some(tf("%1 hidden from the app menu", &[&app.name])))
    } else {
        let text = std::fs::read_to_string(&user).unwrap_or_default();
        let e = parse_entry(&text);
        if e.get(COPY_KEY).is_some_and(|v| v == "true") {
            let _ = std::fs::remove_file(&user);
        } else if e.get(HIDDEN_KEY).is_some_and(|v| v == "true") {
            let kept: Vec<&str> = text.lines().filter(|l| !l.starts_with("NoDisplay=") && !l.starts_with(HIDDEN_KEY)).collect();
            write_atomically(&user, (kept.join("\n") + "\n").as_bytes())?;
        } else {
            return Ok(None);
        }
        Ok(Some(tf("%1 shown in the app menu", &[&app.name])))
    }
}

impl Backend {
    pub fn autostart(&self) -> Vec<String> {
        self.store.data.get("autostart").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect()).unwrap_or_default()
    }

    /// Start at login the Omarchy way: o.launch_on_start in kerma.lua.
    pub fn set_autostart(&mut self, app: &App, on: bool) -> Res {
        if !valid_id(&app.id) {
            return Ok(None);
        }
        let previous = self.store.data.clone();
        let mut list = self.autostart();
        list.retain(|i| i != &app.id);
        if on {
            list.push(app.id.clone());
        }
        self.store.data.insert("autostart".into(), serde_json::json!(list));
        self.apply(previous, Some(if on { tf("%1 starts when you log in", &[&app.name]) } else { tf("%1 no longer starts when you log in", &[&app.name]) }))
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

    fn app(exec: &str) -> App {
        App {
            path: PathBuf::new(), id: "x.desktop".into(), name: "X".into(), comment: String::new(), icon: String::new(),
            kind: Kind::Unknown, size: String::new(), exec: exec.into(), wm_class: String::new(), mime_types: vec![], hidden: false,
        }
    }

    #[test]
    fn finds_the_binary() {
        assert_eq!(app("/usr/bin/telegram-desktop -- %u").binary(), "telegram-desktop");
        assert_eq!(app("env GDK_BACKEND=x11 uwsm-app -- obs").binary(), "obs");
        assert_eq!(app("\"/opt/My App/app\" %F").binary(), "My");
        assert!(valid_id("org.gnome.Nautilus.desktop"));
        assert!(!valid_id("../x.desktop"));
        assert_eq!(human_bytes(1_500_000), "1.5 MB");
    }

    #[test]
    fn flatpak_context() {
        let base = parse_context("[Application]\nname=x\n\n[Context]\nshared=network;ipc;\nsockets=x11;pulseaudio;\n");
        assert_eq!(base["shared"], vec!["network", "ipc"]);
        let over = parse_context("[Context]\nshared=!network;\n");
        assert_eq!(over["shared"], vec!["!network"]);
    }

    #[test]
    fn hides_and_shows() {
        let dir = tempfile::tempdir().unwrap();
        let _g = crate::i18n::TEST_LOCK.lock().unwrap();
        std::env::set_var("XDG_DATA_HOME", dir.path());
        let sys = dir.path().join("sys.desktop");
        std::fs::write(&sys, "[Desktop Entry]\nType=Application\nName=Foo\nExec=foo\n").unwrap();
        let mut a = app("foo");
        a.id = "foo.desktop".into();
        a.path = sys;
        set_hidden(&a, true).unwrap();
        let copy = dir.path().join("applications/foo.desktop");
        let text = std::fs::read_to_string(&copy).unwrap();
        assert!(text.contains("NoDisplay=true") && text.contains("X-Kerma-Copy=true"), "{text}");
        set_hidden(&a, false).unwrap();
        assert!(!copy.exists());
        std::env::remove_var("XDG_DATA_HOME");
    }
}
