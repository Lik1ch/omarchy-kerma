//! Wi-Fi, Wi-Fi Direct and other connections. Omarchy runs iwd, which is driven over its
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

// ---- Wi-Fi Direct (iwd's P2P API) ----------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct Peer {
    pub path: String,
    pub name: String,
    pub category: String,
    pub connected: bool,
    pub address: String,
    /// The peer's MAC address (NetworkManager connects by it).
    pub hw: String,
}

#[derive(Debug, Clone, Default)]
pub struct Direct {
    pub path: String,
    pub enabled: bool,
    pub name: String,
    pub peers: Vec<Peer>,
    /// Driven by NetworkManager: always on while Wi-Fi is, named after the
    /// computer, push-button connections only.
    pub nm: bool,
}

pub fn is_nm(path: &str) -> bool {
    path.starts_with("/org/freedesktop/NetworkManager")
}

/// The Wi-Fi Direct device from iwd or NetworkManager, or None where neither
/// runs or the adapter has no P2P.
pub fn direct_state() -> Option<Direct> {
    iwd_direct_state().or_else(nm_direct_state)
}

pub fn set_direct_enabled(device: &str, on: bool) -> Res {
    iwd_set_direct_enabled(device, on)
}

pub fn set_direct_name(device: &str, name: &str) -> Res {
    iwd_set_direct_name(device, name)
}

pub fn direct_discover(device: &str, seconds: u64, stop: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Res {
    if is_nm(device) { nm_direct_discover(device, seconds, stop) } else { iwd_direct_discover(device, seconds, stop) }
}

pub fn direct_connect(peer: &Peer, pin: Option<&str>) -> Res {
    if is_nm(&peer.path) { nm_direct_connect(peer) } else { iwd_direct_connect(peer, pin) }
}

pub fn direct_disconnect(peer: &Peer) -> Res {
    if is_nm(&peer.path) { nm_direct_disconnect(peer) } else { iwd_direct_disconnect(peer) }
}

/// The Wi-Fi Direct device, or None where iwd or the adapter has no P2P.
fn iwd_direct_state() -> Option<Direct> {
    let conn = iwd_connection()?;
    let objs = objects(&conn).ok()?;
    let mut devices = find(&objs, "net.connman.iwd.p2p.Device");
    devices.sort_by_key(|(p, _)| p.as_str().to_owned());
    let (path, d) = devices.first()?;
    let mut peers: Vec<Peer> = find(&objs, "net.connman.iwd.p2p.Peer")
        .into_iter()
        .filter(|(p, _)| p.as_str().starts_with(path.as_str()))
        .map(|(p, props)| Peer {
            path: p.as_str().to_owned(),
            name: prop_str(props, "Name"),
            category: prop_str(props, "DeviceCategory"),
            connected: prop_bool(props, "Connected"),
            address: prop_str(props, "ConnectedIP"),
            hw: String::new(),
        })
        .collect();
    peers.sort_by_key(|p| (!p.connected, p.name.to_lowercase()));
    Some(Direct { path: path.as_str().to_owned(), enabled: prop_bool(d, "Enabled"), name: prop_str(d, "Name"), peers, nm: false })
}

fn direct_proxy<'a>(conn: &'a Connection, path: &'a str, interface: &'a str) -> Result<Proxy<'a>, String> {
    Proxy::new(conn, "net.connman.iwd", path, interface).map_err(|e| e.to_string())
}

fn iwd_set_direct_enabled(device: &str, on: bool) -> Res {
    let conn = iwd_connection().ok_or_else(|| t("iwd is not running"))?;
    direct_proxy(&conn, device, "net.connman.iwd.p2p.Device")?.set_property("Enabled", on).map_err(|e| e.to_string())?;
    Ok(Some(if on { t("Wi-Fi Direct on") } else { t("Wi-Fi Direct off") }))
}

/// The name other devices see this computer as.
fn iwd_set_direct_name(device: &str, name: &str) -> Res {
    let name = name.trim();
    if name.is_empty() || name.len() > 32 {
        return Err(t("The name has to be 1 to 32 characters."));
    }
    let conn = iwd_connection().ok_or_else(|| t("iwd is not running"))?;
    direct_proxy(&conn, device, "net.connman.iwd.p2p.Device")?.set_property("Name", name).map_err(|e| e.to_string())?;
    Ok(Some(t("Name changed")))
}

/// Looks for Wi-Fi Direct devices until `stop` is set or `seconds` pass.
/// iwd keeps looking only while the caller that asked stays connected, so
/// this holds its own connection for the whole time.
fn iwd_direct_discover(device: &str, seconds: u64, stop: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Res {
    let conn = iwd_connection().ok_or_else(|| t("iwd is not running"))?;
    let p = direct_proxy(&conn, device, "net.connman.iwd.p2p.Device")?;
    p.call_method("RequestDiscovery", &()).map_err(|e| iwd_error(&e))?;
    let until = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
    while std::time::Instant::now() < until && !stop.load(std::sync::atomic::Ordering::Relaxed) {
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    let _ = p.call_method("ReleaseDiscovery", &());
    Ok(None)
}

/// Connects with the push-button method, or with a PIN when the other
/// device shows or asks for one.
fn iwd_direct_connect(peer: &Peer, pin: Option<&str>) -> Res {
    let conn = iwd_connection().ok_or_else(|| t("iwd is not running"))?;
    let wsc = direct_proxy(&conn, &peer.path, "net.connman.iwd.SimpleConfiguration")?;
    let r = match pin {
        Some(pin) => {
            if !(4..=8).contains(&pin.len()) || !pin.chars().all(|c| c.is_ascii_digit()) {
                return Err(t("A PIN is 4 to 8 digits."));
            }
            wsc.call_method("StartPin", &(pin,))
        }
        None => wsc.call_method("PushButton", &()),
    };
    r.map_err(|e| iwd_error(&e))?;
    Ok(Some(tf("Connected to %1", &[&peer.name])))
}

fn iwd_direct_disconnect(peer: &Peer) -> Res {
    let conn = iwd_connection().ok_or_else(|| t("iwd is not running"))?;
    direct_proxy(&conn, &peer.path, "net.connman.iwd.p2p.Peer")?.call_method("Disconnect", &()).map_err(|e| iwd_error(&e))?;
    Ok(Some(tf("“%1” disconnected", &[&peer.name])))
}

// ---- Wi-Fi Direct (NetworkManager's WifiP2P API) ------------------------------

const NM: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const NM_DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const NM_P2P: &str = "org.freedesktop.NetworkManager.Device.WifiP2P";
const NM_DEVICE_TYPE_WIFI_P2P: u32 = 30;

fn nm_proxy<'a>(conn: &'a Connection, path: &'a str, interface: &'a str) -> Result<Proxy<'a>, String> {
    Proxy::new(conn, NM, path, interface).map_err(|e| e.to_string())
}

fn nm_p2p_device(conn: &Connection) -> Option<String> {
    let nm = nm_proxy(conn, NM_PATH, NM).ok()?;
    let devices: Vec<OwnedObjectPath> = nm.get_property("Devices").ok()?;
    devices.into_iter().map(|d| d.as_str().to_owned()).find(|d| {
        nm_proxy(conn, d, NM_DEVICE).ok().and_then(|p| p.get_property::<u32>("DeviceType").ok()) == Some(NM_DEVICE_TYPE_WIFI_P2P)
    })
}

/// The MAC address and IPv4 address of the peer the device is connected to.
fn nm_active_peer(conn: &Connection, device: &str) -> Option<(String, String)> {
    let d = nm_proxy(conn, device, NM_DEVICE).ok()?;
    let ac: OwnedObjectPath = d.get_property("ActiveConnection").ok()?;
    if ac.as_str() == "/" {
        return None;
    }
    let a = nm_proxy(conn, ac.as_str(), "org.freedesktop.NetworkManager.Connection.Active").ok()?;
    if a.get_property::<u32>("State").ok()? != 2 {
        return None;
    }
    let settings: OwnedObjectPath = a.get_property("Connection").ok()?;
    let s = nm_proxy(conn, settings.as_str(), "org.freedesktop.NetworkManager.Settings.Connection").ok()?;
    let all: HashMap<String, HashMap<String, OwnedValue>> = s.call("GetSettings", &()).ok()?;
    let mac = all.get("wifi-p2p").map(|p| prop_str(p, "peer")).unwrap_or_default();
    let address = a
        .get_property::<OwnedObjectPath>("Ip4Config")
        .ok()
        .filter(|p| p.as_str() != "/")
        .and_then(|p| nm_proxy(conn, p.as_str(), "org.freedesktop.NetworkManager.IP4Config").ok()?.get_property::<Vec<HashMap<String, OwnedValue>>>("AddressData").ok())
        .and_then(|list| list.first().map(|a| prop_str(a, "address")))
        .unwrap_or_default();
    Some((mac, address))
}

fn nm_direct_state() -> Option<Direct> {
    let conn = Connection::system().ok()?;
    let path = nm_p2p_device(&conn)?;
    let enabled = nm_proxy(&conn, NM_PATH, NM).ok()?.get_property::<bool>("WirelessEnabled").unwrap_or(false);
    let (mac, address) = nm_active_peer(&conn, &path).unwrap_or_default();
    let list: Vec<OwnedObjectPath> = nm_proxy(&conn, &path, NM_P2P).ok()?.get_property("Peers").unwrap_or_default();
    let mut peers: Vec<Peer> = list
        .iter()
        .filter_map(|p| {
            let pr = nm_proxy(&conn, p.as_str(), "org.freedesktop.NetworkManager.WifiP2PPeer").ok()?;
            let hw: String = pr.get_property("HwAddress").unwrap_or_default();
            let connected = !mac.is_empty() && hw.eq_ignore_ascii_case(&mac);
            Some(Peer {
                path: p.as_str().to_owned(),
                name: pr.get_property("Name").unwrap_or_default(),
                category: String::new(),
                connected,
                address: if connected { address.clone() } else { String::new() },
                hw,
            })
        })
        .collect();
    peers.sort_by_key(|p| (!p.connected, p.name.to_lowercase()));
    // NetworkManager hands the computer's host name to other devices.
    let name = std::fs::read_to_string("/etc/hostname").map(|h| h.trim().to_owned()).unwrap_or_default();
    Some(Direct { path, enabled, name, peers, nm: true })
}

fn nm_direct_discover(device: &str, seconds: u64, stop: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Res {
    let conn = Connection::system().map_err(|e| e.to_string())?;
    let p = nm_proxy(&conn, device, NM_P2P)?;
    let mut opts: HashMap<&str, zbus::zvariant::Value> = HashMap::new();
    opts.insert("timeout", zbus::zvariant::Value::I32(seconds.clamp(1, 600) as i32));
    p.call_method("StartFind", &(opts,)).map_err(|e| e.to_string())?;
    let until = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
    while std::time::Instant::now() < until && !stop.load(std::sync::atomic::Ordering::Relaxed) {
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    let _ = p.call_method("StopFind", &());
    Ok(None)
}

/// Adds a throwaway connection to the peer and waits until the other device
/// accepts it (push button) or gives up.
fn nm_direct_connect(peer: &Peer) -> Res {
    use zbus::zvariant::{ObjectPath, Value};
    let fail = |why: String| tf("Could not connect %1:\n%2", &[&peer.name, why.trim()]);
    let conn = Connection::system().map_err(|e| e.to_string())?;
    let device = nm_p2p_device(&conn).ok_or_else(|| t("This Wi-Fi adapter doesn't support Wi-Fi Direct."))?;
    let mut connection: HashMap<&str, Value> = HashMap::new();
    connection.insert("type", Value::from("wifi-p2p"));
    connection.insert("id", Value::from(format!("Wi-Fi Direct {}", peer.name)));
    connection.insert("autoconnect", Value::from(false));
    let mut p2p: HashMap<&str, Value> = HashMap::new();
    p2p.insert("peer", Value::from(peer.hw.as_str()));
    let settings: HashMap<&str, HashMap<&str, Value>> = HashMap::from([("connection", connection), ("wifi-p2p", p2p)]);
    let mut opts: HashMap<&str, Value> = HashMap::new();
    opts.insert("persist", Value::from("volatile"));
    let dev = ObjectPath::try_from(device.as_str()).map_err(|e| e.to_string())?;
    let specific = ObjectPath::try_from(peer.path.as_str()).map_err(|e| e.to_string())?;
    let (_, active, _): (OwnedObjectPath, OwnedObjectPath, HashMap<String, OwnedValue>) = nm_proxy(&conn, NM_PATH, NM)?
        .call("AddAndActivateConnection2", &(settings, dev, specific, opts))
        .map_err(|e| fail(e.to_string()))?;
    let until = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while std::time::Instant::now() < until {
        let state = nm_proxy(&conn, active.as_str(), "org.freedesktop.NetworkManager.Connection.Active")
            .ok()
            .and_then(|a| a.get_property::<u32>("State").ok());
        match state {
            Some(2) => return Ok(Some(tf("Connected to %1", &[&peer.name]))),
            Some(0 | 1) => std::thread::sleep(std::time::Duration::from_millis(500)),
            _ => return Err(t("Connecting was cancelled.")),
        }
    }
    let _ = nm_proxy(&conn, NM_PATH, NM)?.call_method("DeactivateConnection", &(active,));
    Err(t("Connecting was cancelled."))
}

fn nm_direct_disconnect(peer: &Peer) -> Res {
    let conn = Connection::system().map_err(|e| e.to_string())?;
    let device = nm_p2p_device(&conn).ok_or_else(|| t("This Wi-Fi adapter doesn't support Wi-Fi Direct."))?;
    nm_proxy(&conn, &device, NM_DEVICE)?.call_method("Disconnect", &()).map_err(|e| e.to_string())?;
    Ok(Some(tf("“%1” disconnected", &[&peer.name])))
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
#[allow(clippy::misnamed_getters)]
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

    // ---- A stand-in iwd on a private bus, to check the D-Bus side ----------
    // (Its getters read shared state, not fields of the same name.)

    use std::sync::{Arc, Mutex};
    use zbus::zvariant::OwnedObjectPath;

    #[derive(Default)]
    struct Shared {
        powered: bool,
        connected: bool,
        passphrase: Option<String>,
        agent: Option<(String, String)>,
        p2p_enabled: bool,
        p2p_name: String,
        discovering: bool,
        peer_connected: bool,
        pin: Option<String>,
        forgotten: bool,
    }
    type S = Arc<Mutex<Shared>>;

    const DEV: &str = "/net/connman/iwd/0/4";
    const NET: &str = "/net/connman/iwd/0/4/486f6d65_psk";
    const OPEN: &str = "/net/connman/iwd/0/4/43616665_open";
    const KNOWN: &str = "/net/connman/iwd/486f6d65_psk";
    const P2P: &str = "/net/connman/iwd/0";
    const PEER: &str = "/net/connman/iwd/0/p2p_peers/aa_bb_cc_dd_ee_ff";

    struct FDevice(S);
    #[zbus::interface(name = "net.connman.iwd.Device")]
    impl FDevice {
        #[zbus(property)]
        fn name(&self) -> String { "wlan0".into() }
        #[zbus(property)]
        fn mode(&self) -> String { "station".into() }
        #[zbus(property)]
        fn powered(&self) -> bool { self.0.lock().unwrap().powered }
        #[zbus(property)]
        fn set_powered(&mut self, v: bool) { self.0.lock().unwrap().powered = v; }
    }

    struct FStation;
    #[zbus::interface(name = "net.connman.iwd.Station")]
    impl FStation {
        fn scan(&self) {}
        fn disconnect(&self) {}
        #[zbus(property)]
        fn scanning(&self) -> bool { false }
        fn get_ordered_networks(&self) -> Vec<(OwnedObjectPath, i16)> {
            vec![(OwnedObjectPath::try_from(NET).unwrap(), -4500), (OwnedObjectPath::try_from(OPEN).unwrap(), -8000)]
        }
    }

    struct FNetwork(S);
    #[zbus::interface(name = "net.connman.iwd.Network")]
    impl FNetwork {
        #[zbus(property)]
        fn name(&self) -> String { "Home".into() }
        #[zbus(property, name = "Type")]
        fn kind(&self) -> String { "psk".into() }
        #[zbus(property)]
        fn connected(&self) -> bool { self.0.lock().unwrap().connected }
        #[zbus(property)]
        fn known_network(&self) -> OwnedObjectPath { OwnedObjectPath::try_from(KNOWN).unwrap() }
        /// Asks the registered agent for the passphrase, like iwd does.
        async fn connect(&self, #[zbus(connection)] conn: &zbus::Connection) -> zbus::fdo::Result<()> {
            let agent = self.0.lock().unwrap().agent.clone();
            let Some((sender, path)) = agent else { return Err(zbus::fdo::Error::Failed("no agent".into())) };
            let reply = conn
                .call_method(Some(sender.as_str()), path.as_str(), Some("net.connman.iwd.Agent"), "RequestPassphrase", &(OwnedObjectPath::try_from(NET).unwrap(),))
                .await?;
            let pass: String = reply.body().deserialize()?;
            let mut s = self.0.lock().unwrap();
            s.connected = pass == "hunter2-secret";
            s.passphrase = Some(pass);
            Ok(())
        }
    }

    struct FOpen;
    #[zbus::interface(name = "net.connman.iwd.Network")]
    impl FOpen {
        #[zbus(property)]
        fn name(&self) -> String { "Cafe".into() }
        #[zbus(property, name = "Type")]
        fn kind(&self) -> String { "open".into() }
        #[zbus(property)]
        fn connected(&self) -> bool { false }
        fn connect(&self) {}
    }

    struct FKnown(S);
    #[zbus::interface(name = "net.connman.iwd.KnownNetwork")]
    impl FKnown {
        #[zbus(property)]
        fn name(&self) -> String { "Home".into() }
        #[zbus(property)]
        fn auto_connect(&self) -> bool { true }
        fn forget(&self) { self.0.lock().unwrap().forgotten = true; }
    }

    struct FAgents(S);
    #[zbus::interface(name = "net.connman.iwd.AgentManager")]
    impl FAgents {
        fn register_agent(&self, path: OwnedObjectPath, #[zbus(header)] hdr: zbus::message::Header<'_>) {
            let sender = hdr.sender().map(|s| s.to_string()).unwrap_or_default();
            self.0.lock().unwrap().agent = Some((sender, path.as_str().to_owned()));
        }
        fn unregister_agent(&self, _path: OwnedObjectPath) { self.0.lock().unwrap().agent = None; }
    }

    struct FP2p(S);
    #[zbus::interface(name = "net.connman.iwd.p2p.Device")]
    impl FP2p {
        #[zbus(property)]
        fn enabled(&self) -> bool { self.0.lock().unwrap().p2p_enabled }
        #[zbus(property)]
        fn set_enabled(&mut self, v: bool) { self.0.lock().unwrap().p2p_enabled = v; }
        #[zbus(property)]
        fn name(&self) -> String { self.0.lock().unwrap().p2p_name.clone() }
        #[zbus(property)]
        fn set_name(&mut self, v: String) { self.0.lock().unwrap().p2p_name = v; }
        fn request_discovery(&self) { self.0.lock().unwrap().discovering = true; }
        fn release_discovery(&self) { self.0.lock().unwrap().discovering = false; }
    }

    struct FPeer(S);
    #[zbus::interface(name = "net.connman.iwd.p2p.Peer")]
    impl FPeer {
        #[zbus(property)]
        fn name(&self) -> String { "Galaxy S24".into() }
        #[zbus(property)]
        fn device_category(&self) -> String { "telephone".into() }
        #[zbus(property)]
        fn connected(&self) -> bool { self.0.lock().unwrap().peer_connected }
        #[zbus(property, name = "ConnectedIP")]
        fn connected_ip(&self) -> String { if self.0.lock().unwrap().peer_connected { "192.168.49.1".into() } else { String::new() } }
        fn disconnect(&self) { self.0.lock().unwrap().peer_connected = false; }
    }

    struct FWsc(S);
    #[zbus::interface(name = "net.connman.iwd.SimpleConfiguration")]
    impl FWsc {
        fn push_button(&self) { self.0.lock().unwrap().peer_connected = true; }
        fn start_pin(&self, pin: String) {
            let mut s = self.0.lock().unwrap();
            s.peer_connected = true;
            s.pin = Some(pin);
        }
    }

    #[test]
    fn talks_to_iwd_over_dbus() {
        if !crate::proc::exists("dbus-daemon") {
            return;
        }
        let mut daemon = std::process::Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address"])
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut address = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(daemon.stdout.take().unwrap()), &mut address).unwrap();
        // Only this test reads the system bus address.
        std::env::set_var("DBUS_SYSTEM_BUS_ADDRESS", address.trim());

        let s: S = Arc::new(Mutex::new(Shared { powered: true, p2p_name: "legion".into(), ..Default::default() }));
        let _server = zbus::blocking::connection::Builder::address(address.trim())
            .unwrap()
            .name("net.connman.iwd")
            .unwrap()
            .serve_at("/", zbus::fdo::ObjectManager)
            .unwrap()
            .serve_at("/net/connman/iwd", FAgents(s.clone()))
            .unwrap()
            .serve_at(DEV, FDevice(s.clone()))
            .unwrap()
            .serve_at(DEV, FStation)
            .unwrap()
            .serve_at(NET, FNetwork(s.clone()))
            .unwrap()
            .serve_at(OPEN, FOpen)
            .unwrap()
            .serve_at(KNOWN, FKnown(s.clone()))
            .unwrap()
            .serve_at(P2P, FP2p(s.clone()))
            .unwrap()
            .serve_at(PEER, FPeer(s.clone()))
            .unwrap()
            .serve_at(PEER, FWsc(s.clone()))
            .unwrap()
            .build()
            .unwrap();

        assert_eq!(detect(), Manager::Iwd);
        let st = state(true);
        assert!(st.error.is_none(), "{:?}", st.error);
        assert!(st.wifi_enabled);
        assert_eq!(st.device, "wlan0");
        assert_eq!(st.networks.len(), 2);
        assert_eq!((st.networks[0].ssid.as_str(), st.networks[0].signal, st.networks[0].known), ("Home", 100, true));
        assert_eq!((st.networks[1].ssid.as_str(), st.networks[1].signal, st.networks[1].known), ("Cafe", 40, false));
        assert!(st.networks[1].security == "open" && !st.networks[1].needs_password());
        assert_eq!(st.known.len(), 1);

        // The passphrase reaches iwd through the agent.
        let home = st.networks[0].clone();
        connect(Manager::Iwd, &home, Some("hunter2-secret".into())).unwrap();
        assert_eq!(s.lock().unwrap().passphrase.as_deref(), Some("hunter2-secret"));
        assert!(s.lock().unwrap().agent.is_none(), "the agent is unregistered afterwards");
        assert_eq!(state(false).connected_ssid, "Home");

        set_wifi(Manager::Iwd, false).unwrap();
        assert!(!s.lock().unwrap().powered);
        forget(Manager::Iwd, &st.known[0]).unwrap();
        assert!(s.lock().unwrap().forgotten);

        // Wi-Fi Direct.
        let d = direct_state().unwrap();
        assert_eq!((d.path.as_str(), d.enabled, d.name.as_str()), (P2P, false, "legion"));
        set_direct_enabled(&d.path, true).unwrap();
        set_direct_name(&d.path, "my-laptop").unwrap();
        assert!(set_direct_name(&d.path, "").is_err());
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (dev, stop2) = (d.path.clone(), stop.clone());
        let search = std::thread::spawn(move || direct_discover(&dev, 30, stop2));
        std::thread::sleep(std::time::Duration::from_millis(400));
        assert!(s.lock().unwrap().discovering);
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        search.join().unwrap().unwrap();
        assert!(!s.lock().unwrap().discovering);
        let d = direct_state().unwrap();
        assert!(d.enabled && d.name == "my-laptop");
        assert_eq!(d.peers.len(), 1);
        let peer = d.peers[0].clone();
        assert_eq!((peer.name.as_str(), peer.category.as_str(), peer.connected), ("Galaxy S24", "telephone", false));
        assert!(direct_connect(&peer, Some("12ab")).is_err());
        direct_connect(&peer, Some("12345670")).unwrap();
        assert_eq!(s.lock().unwrap().pin.as_deref(), Some("12345670"));
        let peer = direct_state().unwrap().peers[0].clone();
        assert!(peer.connected && peer.address == "192.168.49.1");
        direct_disconnect(&peer).unwrap();
        direct_connect(&peer, None).unwrap();
        assert!(s.lock().unwrap().peer_connected);

        let _ = daemon.kill();
        let _ = daemon.wait();
    }
}
