//! Bluetooth through bluetoothctl: the adapter, scanning, and pairing,
//! connecting and removing devices.

use crate::backend::Res;
use crate::i18n::{t, tf};
use crate::proc;
use crate::system::command_timeout;

#[derive(Debug, Clone, Default)]
pub struct Device {
    pub address: String,
    pub name: String,
    pub icon: String,
    pub paired: bool,
    pub trusted: bool,
    pub connected: bool,
    pub battery: Option<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct State {
    pub adapter: bool,
    pub powered: bool,
    pub devices: Vec<Device>,
}

fn valid_address(a: &str) -> bool {
    let parts: Vec<&str> = a.split(':').collect();
    parts.len() == 6 && parts.iter().all(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_hexdigit()))
}

/// "Device AA:BB:CC:DD:EE:FF Name" lines.
pub fn parse_devices(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|l| {
            let rest = l.trim().strip_prefix("Device ")?;
            let (addr, name) = rest.split_once(' ').unwrap_or((rest, ""));
            valid_address(addr).then(|| (addr.to_owned(), name.trim().to_owned()))
        })
        .collect()
}

pub fn parse_info(address: &str, name: &str, text: &str) -> Device {
    let mut d = Device { address: address.to_owned(), name: name.to_owned(), ..Default::default() };
    for line in text.lines() {
        let Some((k, v)) = line.trim().split_once(':') else { continue };
        let v = v.trim();
        match k.trim() {
            "Name" | "Alias" if !v.is_empty() => d.name = v.to_owned(),
            "Icon" => d.icon = v.to_owned(),
            "Paired" => d.paired = v == "yes",
            "Trusted" => d.trusted = v == "yes",
            "Connected" => d.connected = v == "yes",
            // "Battery Percentage: 0x55 (85)"
            "Battery Percentage" => {
                d.battery = v.split('(').nth(1).and_then(|s| s.trim_end_matches(')').parse().ok());
            }
            _ => {}
        }
    }
    if d.name.is_empty() {
        d.name = address.to_owned();
    }
    d
}

fn ctl(args: &[&str], timeout: u64) -> proc::Output {
    proc::run_timeout("bluetoothctl", args, timeout)
}

pub fn state() -> State {
    let show = ctl(&["show"], 5000);
    let text = format!("{}{}", show.out, show.err);
    if !show.ok || text.contains("No default controller") {
        return State::default();
    }
    let powered = text.lines().any(|l| l.trim() == "Powered: yes");
    let mut devices: Vec<Device> = parse_devices(&ctl(&["devices"], 5000).out)
        .into_iter()
        .map(|(a, n)| parse_info(&a, &n, &ctl(&["info", &a], 5000).out))
        .collect();
    // Connected first, then paired, then the rest by name.
    devices.sort_by_key(|d| (!d.connected, !d.paired, d.name.to_lowercase()));
    State { adapter: true, powered, devices }
}

pub fn set_powered(on: bool) -> Res {
    if on {
        // An adapter switched off with rfkill has to be unblocked first.
        proc::run_timeout("rfkill", &["unblock", "bluetooth"], 3000);
    }
    command_timeout("bluetoothctl", &["power", if on { "on" } else { "off" }], 10_000,
        Some(if on { t("Bluetooth on") } else { t("Bluetooth off") }))
}

/// Looks for devices for a few seconds.
pub fn scan(seconds: u32) {
    ctl(&["--timeout", &seconds.to_string(), "scan", "on"], (seconds as u64 + 5) * 1000);
}

fn checked(address: &str) -> Result<(), String> {
    if valid_address(address) {
        Ok(())
    } else {
        Err(tf("Not a Bluetooth address: %1", &[address]))
    }
}

/// Pairs, trusts (so it reconnects by itself) and connects.
pub fn pair(d: &Device) -> Res {
    checked(&d.address)?;
    let r = ctl(&["--agent", "NoInputNoOutput", "--timeout", "25", "pair", &d.address], 35_000);
    let text = format!("{}{}", r.out, r.err);
    if !text.contains("Pairing successful") && !text.contains("AlreadyExists") {
        return Err(tf("Could not pair with %1:\n%2", &[&d.name, last_line(&text)]));
    }
    ctl(&["trust", &d.address], 5000);
    connect(d)
}

pub fn connect(d: &Device) -> Res {
    checked(&d.address)?;
    let r = ctl(&["--timeout", "15", "connect", &d.address], 25_000);
    let text = format!("{}{}", r.out, r.err);
    if text.contains("Connection successful") {
        Ok(Some(tf("%1 connected", &[&d.name])))
    } else {
        Err(tf("Could not connect %1:\n%2", &[&d.name, last_line(&text)]))
    }
}

pub fn disconnect(d: &Device) -> Res {
    checked(&d.address)?;
    command_timeout("bluetoothctl", &["disconnect", &d.address], 15_000, Some(tf("%1 disconnected", &[&d.name])))
}

pub fn remove(d: &Device) -> Res {
    checked(&d.address)?;
    command_timeout("bluetoothctl", &["remove", &d.address], 15_000, Some(tf("%1 removed", &[&d.name])))
}

pub fn set_trusted(d: &Device, on: bool) -> Res {
    checked(&d.address)?;
    command_timeout("bluetoothctl", &[if on { "trust" } else { "untrust" }, &d.address], 5000, None)
}

fn last_line(text: &str) -> &str {
    text.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("")
}

pub fn icon_name(icon: &str) -> &'static str {
    match icon {
        i if i.starts_with("audio-headset") || i.starts_with("audio-headphones") => "audio-headphones-symbolic",
        i if i.starts_with("audio") => "audio-speakers-symbolic",
        "input-keyboard" => "input-keyboard-symbolic",
        "input-mouse" => "input-mouse-symbolic",
        "input-gaming" => "input-gaming-symbolic",
        "input-tablet" => "input-tablet-symbolic",
        "phone" => "phone-symbolic",
        "computer" => "computer-symbolic",
        _ => "bluetooth-symbolic",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bluetoothctl() {
        let list = parse_devices("Device 12:34:56:78:9A:BC WH-1000XM4\nDevice bad Name\nController 00:11:22:33:44:55 laptop\n");
        assert_eq!(list, vec![("12:34:56:78:9A:BC".to_owned(), "WH-1000XM4".to_owned())]);
        let info = "Device 12:34:56:78:9A:BC (public)\n\tName: WH-1000XM4\n\tIcon: audio-headset\n\tPaired: yes\n\tTrusted: yes\n\tConnected: no\n\tBattery Percentage: 0x55 (85)\n";
        let d = parse_info("12:34:56:78:9A:BC", "", info);
        assert_eq!(d.name, "WH-1000XM4");
        assert!(d.paired && d.trusted && !d.connected);
        assert_eq!(d.battery, Some(85));
        assert_eq!(icon_name(&d.icon), "audio-headphones-symbolic");
        assert!(checked("12:34:56:78:9A:BC; rm").is_err());
    }
}
