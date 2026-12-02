//! Wi-Fi and other connections. Omarchy runs iwd, which is driven over its
//! D-Bus API (a passphrase goes to iwd through an agent, never on a command
//! line); NetworkManager, where someone set it up instead, through nmcli,
//! with the passphrase in a private file that is deleted right after.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use zbus::blocking::{fdo::ObjectManagerProxy, Connection, Proxy};
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

use crate::backend::Res;
use crate::i18n::{t, tf};
use crate::proc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::enum_variant_names)]
pub enum Manager {
    Iwd,
    NetworkManager,
    None,
}

#[derive(Debug, Clone, Default)]
pub struct WifiNetwork {
    /// iwd: the object path; NetworkManager: the SSID.
    pub id: String,
    pub ssid: String,
    /// "open", "psk", "8021x" (iwd's words), or what nmcli says.
    pub security: String,
    pub signal: u8,
    pub connected: bool,
    pub known: bool,
}

impl WifiNetwork {
    pub fn needs_password(&self) -> bool {
        !self.known && !self.security.is_empty() && self.security != "open" && self.security != "--"
    }
}

#[derive(Debug, Clone, Default)]
pub struct KnownNetwork {
    pub id: String,
    pub name: String,
    pub auto_connect: bool,
}

/// A wired, VPN or WireGuard connection (NetworkManager only).
#[derive(Debug, Clone, Default)]
pub struct OtherConnection {
    pub name: String,
    pub kind: String,
    pub active: bool,
}

#[derive(Debug, Clone)]
pub struct State {
    pub manager: Manager,
    pub wifi_enabled: bool,
    pub device: String,
    pub connected_ssid: String,
    pub address: String,
    pub networks: Vec<WifiNetwork>,
    pub known: Vec<KnownNetwork>,
    pub others: Vec<OtherConnection>,
    pub error: Option<String>,
}

impl State {
    fn empty(manager: Manager) -> Self {
        State {
            manager,
            wifi_enabled: false,
            device: String::new(),
            connected_ssid: String::new(),
            address: String::new(),
            networks: Vec::new(),
            known: Vec::new(),
            others: Vec::new(),
            error: None,
        }
    }
}

pub fn detect() -> Manager {
    if iwd_connection().is_some() {
        return Manager::Iwd;
    }
    if proc::run_timeout("nmcli", &["-t", "-f", "RUNNING", "general"], 3000).out.trim() == "running" {
        return Manager::NetworkManager;
    }
    Manager::None
}

/// iwd reports the signal in hundredths of a dBm.
pub fn signal_percent(dbm: f64) -> u8 {
    (2.0 * (dbm + 100.0)).clamp(0.0, 100.0) as u8
}

pub fn ipv4_of(device: &str) -> String {
    if device.is_empty() {
        return String::new();
    }
    let out = proc::run_timeout("ip", &["-j", "-4", "addr", "show", "dev", device], 3000).out;
    serde_json::from_str::<serde_json::Value>(&out)
        .ok()
        .and_then(|v| v.get(0)?.get("addr_info")?.get(0)?.get("local")?.as_str().map(str::to_owned))
        .unwrap_or_default()
}

pub fn state(scan: bool) -> State {
    match detect() {
        Manager::Iwd => iwd_state(scan),
        Manager::NetworkManager => nm_state(scan),
        Manager::None => State { error: Some(t("Neither iwd nor NetworkManager is running.")), ..State::empty(Manager::None) },
    }
}

pub fn set_wifi(manager: Manager, on: bool) -> Res {
    let done = Some(if on { t("Wi-Fi on") } else { t("Wi-Fi off") });
    match manager {
        Manager::Iwd => iwd_set_powered(on).map(|_| done),
        Manager::NetworkManager => {
            crate::system::command("nmcli", &["radio", "wifi", if on { "on" } else { "off" }], done)
        }
        Manager::None => Ok(None),
    }
}

pub fn connect(manager: Manager, net: &WifiNetwork, password: Option<String>) -> Res {
    let done = Some(tf("Connected to %1", &[&net.ssid]));
    match manager {
        Manager::Iwd => iwd_connect(&net.id, password).map(|_| done),
        Manager::NetworkManager => nm_connect(&net.ssid, password).map(|_| done),
        Manager::None => Ok(None),
    }
}

pub fn disconnect(manager: Manager, device: &str) -> Res {
    let done = Some(t("Disconnected"));
    match manager {
        Manager::Iwd => iwd_disconnect().map(|_| done),
        Manager::NetworkManager => crate::system::command("nmcli", &["device", "disconnect", device], done),
        Manager::None => Ok(None),
    }
}

pub fn forget(manager: Manager, known: &KnownNetwork) -> Res {
    let done = Some(tf("“%1” forgotten", &[&known.name]));
    match manager {
        Manager::Iwd => iwd_call(&known.id, "net.connman.iwd.KnownNetwork", "Forget").map(|_| done),
        Manager::NetworkManager => crate::system::command("nmcli", &["connection", "delete", "id", &known.id], done),
        Manager::None => Ok(None),
    }
}

pub fn set_auto_connect(manager: Manager, known: &KnownNetwork, on: bool) -> Res {
    match manager {
        Manager::Iwd => {
            let conn = iwd_connection().ok_or_else(|| t("iwd is not running"))?;
            let p = Proxy::new(&conn, "net.connman.iwd", known.id.as_str(), "net.connman.iwd.KnownNetwork")
                .map_err(|e| e.to_string())?;
            p.set_property("AutoConnect", on).map_err(|e| e.to_string())?;
            Ok(None)
        }
        Manager::NetworkManager => crate::system::command(
            "nmcli",
            &["connection", "modify", "id", &known.id, "connection.autoconnect", if on { "yes" } else { "no" }],
            None,
        ),
        Manager::None => Ok(None),
    }
}

pub fn set_other_active(c: &OtherConnection, on: bool) -> Res {
    crate::system::command_timeout(
        "nmcli",
        &["connection", if on { "up" } else { "down" }, "id", &c.name],
        45_000,
        Some(if on { tf("“%1” connected", &[&c.name]) } else { tf("“%1” disconnected", &[&c.name]) }),
    )
}

// ---- iwd ---------------------------------------------------------------------

type Objects = HashMap<OwnedObjectPath, HashMap<zbus::names::OwnedInterfaceName, HashMap<String, OwnedValue>>>;

fn iwd_connection() -> Option<Connection> {
    let conn = Connection::system().ok()?;
    let dbus = zbus::blocking::fdo::DBusProxy::new(&conn).ok()?;
    let name = zbus::names::BusName::try_from("net.connman.iwd").ok()?;
    dbus.name_has_owner(name).ok()?.then_some(conn)
}

fn objects(conn: &Connection) -> Result<Objects, String> {
    let om = ObjectManagerProxy::builder(conn)
        .destination("net.connman.iwd")
        .and_then(|b| b.path("/"))
        .and_then(|b| b.build())
        .map_err(|e| e.to_string())?;
    om.get_managed_objects().map_err(|e| e.to_string())
}

fn prop_str(props: &HashMap<String, OwnedValue>, key: &str) -> String {
    props.get(key).and_then(|v| v.try_clone().ok()).and_then(|v| String::try_from(v).ok()).unwrap_or_default()
}
fn prop_bool(props: &HashMap<String, OwnedValue>, key: &str) -> bool {
    props.get(key).and_then(|v| bool::try_from(v).ok()).unwrap_or(false)
}
fn prop_path(props: &HashMap<String, OwnedValue>, key: &str) -> String {
    props
        .get(key)
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| OwnedObjectPath::try_from(v).ok())
        .map(|p| p.as_str().to_owned())
        .unwrap_or_default()
}

fn find<'a>(objs: &'a Objects, interface: &str) -> Vec<(&'a OwnedObjectPath, &'a HashMap<String, OwnedValue>)> {
    objs.iter()
        .filter_map(|(path, ifaces)| ifaces.iter().find(|(n, _)| n.as_str() == interface).map(|(_, p)| (path, p)))
        .collect()
}

/// The first Wi-Fi device in station mode.
fn iwd_station(objs: &Objects) -> Option<(String, String, bool)> {
    let mut devices = find(objs, "net.connman.iwd.Device");
    devices.sort_by_key(|(p, _)| p.as_str().to_owned());
    devices
        .iter()
        .find(|(_, d)| prop_str(d, "Mode") == "station")
        .or(devices.first())
        .map(|(p, d)| (p.as_str().to_owned(), prop_str(d, "Name"), prop_bool(d, "Powered")))
}

fn iwd_state(scan: bool) -> State {
    let mut st = State::empty(Manager::Iwd);
    let Some(conn) = iwd_connection() else { return st };
    let objs = match objects(&conn) {
        Ok(o) => o,
        Err(e) => {
            st.error = Some(e);
            return st;
        }
    };
    let Some((path, name, powered)) = iwd_station(&objs) else {
        st.error = Some(t("No Wi-Fi adapter found."));
        return st;
    };
    st.device = name;
    st.wifi_enabled = powered;

    for (p, k) in find(&objs, "net.connman.iwd.KnownNetwork") {
        st.known.push(KnownNetwork {
            id: p.as_str().to_owned(),
            name: prop_str(k, "Name"),
            auto_connect: prop_bool(k, "AutoConnect"),
        });
    }
    st.known.sort_by_key(|k| k.name.to_lowercase());

    if !powered {
        return st;
    }
    let Ok(station) = Proxy::new(&conn, "net.connman.iwd", path.as_str(), "net.connman.iwd.Station") else { return st };
    if scan {
        // A scan takes a few seconds; wait for it, but not forever.
        if station.call_method("Scan", &()).is_ok() {
            for _ in 0..40 {
                std::thread::sleep(std::time::Duration::from_millis(250));
                if !station.get_property::<bool>("Scanning").unwrap_or(false) {
                    break;
                }
            }
        }
    }
    let objs = objects(&conn).unwrap_or(objs);
    let networks: HashMap<String, &HashMap<String, OwnedValue>> =
        find(&objs, "net.connman.iwd.Network").into_iter().map(|(p, n)| (p.as_str().to_owned(), n)).collect();
    let ordered: Vec<(OwnedObjectPath, i16)> = station.call("GetOrderedNetworks", &()).unwrap_or_default();
    for (p, signal) in ordered {
        let Some(n) = networks.get(p.as_str()) else { continue };
        let net = WifiNetwork {
            id: p.as_str().to_owned(),
            ssid: prop_str(n, "Name"),
            security: prop_str(n, "Type"),
            signal: signal_percent(signal as f64 / 100.0),
            connected: prop_bool(n, "Connected"),
            known: !prop_path(n, "KnownNetwork").is_empty(),
        };
        if net.connected {
            st.connected_ssid = net.ssid.clone();
        }
        st.networks.push(net);
    }
    st.address = ipv4_of(&st.device);
    st
}

fn iwd_set_powered(on: bool) -> Result<(), String> {
    let conn = iwd_connection().ok_or_else(|| t("iwd is not running"))?;
    let objs = objects(&conn)?;
    let (path, _, _) = iwd_station(&objs).ok_or_else(|| t("No Wi-Fi adapter found."))?;
    let p = Proxy::new(&conn, "net.connman.iwd", path.as_str(), "net.connman.iwd.Device").map_err(|e| e.to_string())?;
    p.set_property("Powered", on).map_err(|e| e.to_string())
}

fn iwd_call(path: &str, interface: &str, method: &str) -> Result<(), String> {
    let conn = iwd_connection().ok_or_else(|| t("iwd is not running"))?;
    let p = Proxy::new(&conn, "net.connman.iwd", path, interface).map_err(|e| e.to_string())?;
    p.call_method(method, &()).map(|_| ()).map_err(|e| iwd_error(&e))
}

fn iwd_disconnect() -> Result<(), String> {
    let conn = iwd_connection().ok_or_else(|| t("iwd is not running"))?;
    let objs = objects(&conn)?;
    let (path, _, _) = iwd_station(&objs).ok_or_else(|| t("No Wi-Fi adapter found."))?;
    iwd_call(&path, "net.connman.iwd.Station", "Disconnect")
}

fn iwd_error(e: &zbus::Error) -> String {
    let text = e.to_string();
    if text.contains("net.connman.iwd.Failed") || text.contains("InvalidFormat") {
        t("Could not connect. Check the password.")
    } else if text.contains("net.connman.iwd.Aborted") {
        t("Connecting was cancelled.")
    } else if text.contains("NotFound") {
        t("The network is out of range.")
    } else {
        text
    }
}

/// Answers iwd's questions while connecting: the passphrase it was given,
/// once.
struct Agent {
    passphrase: Arc<Mutex<Option<String>>>,
}

#[zbus::interface(name = "net.connman.iwd.Agent")]
impl Agent {
    fn release(&self) {}

    fn request_passphrase(&self, _network: OwnedObjectPath) -> zbus::fdo::Result<String> {
        self.passphrase
            .lock()
            .unwrap()
            .take()
            .ok_or_else(|| zbus::fdo::Error::Failed("net.connman.iwd.Agent.Error.Canceled".into()))
    }

    fn cancel(&self, _reason: String) {}
}

const AGENT_PATH: &str = "/io/github/lik1ch/kerma/agent";

fn iwd_connect(network: &str, password: Option<String>) -> Result<(), String> {
    let conn = iwd_connection().ok_or_else(|| t("iwd is not running"))?;
    let manager =
        Proxy::new(&conn, "net.connman.iwd", "/net/connman/iwd", "net.connman.iwd.AgentManager").map_err(|e| e.to_string())?;
    let agent_path = zbus::zvariant::ObjectPath::try_from(AGENT_PATH).unwrap();
    let have_agent = password.is_some();
    if have_agent {
        conn.object_server()
            .at(AGENT_PATH, Agent { passphrase: Arc::new(Mutex::new(password)) })
            .map_err(|e| e.to_string())?;
        manager.call_method("RegisterAgent", &(&agent_path,)).map_err(|e| e.to_string())?;
    }
    let result = Proxy::new(&conn, "net.connman.iwd", network, "net.connman.iwd.Network")
        .map_err(|e| e.to_string())
        .and_then(|p| p.call_method("Connect", &()).map(|_| ()).map_err(|e| iwd_error(&e)));
    if have_agent {
        let _ = manager.call_method("UnregisterAgent", &(&agent_path,));
        let _ = conn.object_server().remove::<Agent, _>(AGENT_PATH);
    }
    result
}

// ---- NetworkManager ----------------------------------------------------------

/// Splits an `nmcli -t` line on unescaped ':'.
pub fn split_terse(line: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(n) = chars.next() {
                    out.last_mut().unwrap().push(n);
                }
            }
            ':' => out.push(String::new()),
            c => out.last_mut().unwrap().push(c),
        }
    }
    out
}

fn nm_state(scan: bool) -> State {
    let mut st = State::empty(Manager::NetworkManager);
    st.wifi_enabled = proc::run_timeout("nmcli", &["-t", "radio", "wifi"], 5000).out.trim() == "enabled";
    for line in proc::run_timeout("nmcli", &["-t", "-f", "DEVICE,TYPE,STATE", "device"], 5000).out.lines() {
        let f = split_terse(line);
        if f.get(1).map(String::as_str) == Some("wifi") {
            st.device = f[0].clone();
            break;
        }
    }
    let conns = proc::run_timeout("nmcli", &["-t", "-f", "NAME,TYPE,ACTIVE,DEVICE,AUTOCONNECT", "connection", "show"], 10_000);
    for line in conns.out.lines() {
        let f = split_terse(line);
        if f.len() < 4 {
            continue;
        }
        let kind = f[1].clone();
        if kind == "802-11-wireless" || kind == "wifi" {
            st.known.push(KnownNetwork { id: f[0].clone(), name: f[0].clone(), auto_connect: f.get(4).is_some_and(|a| a == "yes") });
        } else if ["802-3-ethernet", "ethernet", "vpn", "wireguard"].contains(&kind.as_str()) {
            st.others.push(OtherConnection {
                name: f[0].clone(),
                kind: match kind.as_str() {
                    "802-3-ethernet" | "ethernet" => "ethernet".into(),
                    k => k.into(),
                },
                active: f[2] == "yes",
            });
        }
    }
    if st.wifi_enabled {
        let list = proc::run_timeout(
            "nmcli",
            &["-t", "-f", "IN-USE,SSID,SECURITY,SIGNAL", "device", "wifi", "list", "--rescan", if scan { "yes" } else { "auto" }],
            20_000,
        );
        let known: Vec<String> = st.known.iter().map(|k| k.name.clone()).collect();
        for line in list.out.lines() {
            let f = split_terse(line);
            if f.len() < 4 || f[1].is_empty() || st.networks.iter().any(|n| n.ssid == f[1]) {
                continue;
            }
            let net = WifiNetwork {
                id: f[1].clone(),
                ssid: f[1].clone(),
                security: if f[2].is_empty() || f[2] == "--" { "open".into() } else { f[2].clone() },
                signal: f[3].parse().unwrap_or(0),
                connected: f[0] == "*",
                known: known.contains(&f[1]),
            };
            if net.connected {
                st.connected_ssid = net.ssid.clone();
            }
            st.networks.push(net);
        }
    }
    st.address = ipv4_of(&st.device);
    st
}

fn nm_connect(ssid: &str, password: Option<String>) -> Result<(), String> {
    let run = |args: &[&str]| {
        let r = proc::run_timeout("nmcli", args, 45_000);
        if r.ok {
            Ok(())
        } else if r.err.contains("Secrets were required") || r.err.contains("802-11-wireless-security.psk") {
            Err(t("Could not connect. Check the password."))
        } else {
            Err(format!("{}{}", r.out, r.err).trim().to_owned())
        }
    };
    let Some(pass) = password else {
        return run(&["device", "wifi", "connect", ssid]);
    };
    // A private folder only this user can read; the file goes with it.
    let dir = std::env::temp_dir().join(format!("kerma-{}-{}", std::process::id(), rand_suffix()));
    std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    let file = dir.join("secret");
    let result = (|| {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
        let mut f = opts.open(&file).map_err(|e| e.to_string())?;
        use std::io::Write;
        f.write_all(format!("802-11-wireless-security.psk:{pass}\n").as_bytes()).map_err(|e| e.to_string())?;
        drop(f);
        run(&["device", "wifi", "connect", ssid, "passwd-file", &file.to_string_lossy()])
    })();
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_dir(&dir);
    result
}

fn rand_suffix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() as u64).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terse_and_signal() {
        assert_eq!(split_terse(r"*:My\:Net:WPA2:78"), vec!["*", "My:Net", "WPA2", "78"]);
        assert_eq!(split_terse(r"a\\b:c"), vec![r"a\b", "c"]);
        assert_eq!(signal_percent(-60.0), 80);
        assert_eq!(signal_percent(-120.0), 0);
        assert_eq!(signal_percent(-30.0), 100);
        let n = WifiNetwork { security: "psk".into(), ..Default::default() };
        assert!(n.needs_password());
        let n = WifiNetwork { security: "psk".into(), known: true, ..Default::default() };
        assert!(!n.needs_password());
    }
}
