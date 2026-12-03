//! Battery, charge limit, what closing the lid does, and hibernation.
//! Battery facts and the charge limit come from Omarchy's own commands
//! (omarchy-battery-status, omarchy-battery-limit); the lid is systemd-logind's
//! setting, written as one drop-in that loads after Omarchy's.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::backend::Res;
use crate::i18n::t;
use crate::proc;
use crate::system::command;

#[derive(Debug, Clone, Default)]
pub struct Battery {
    pub present: bool,
    pub percentage: String,
    /// charging, discharging, fully-charged, pending-charge, empty…
    pub state: String,
    pub rate: String,
    pub size: String,
    pub time: String,
    pub health: String,
    pub cycles: String,
    pub limit_supported: bool,
    /// on, off, once or mixed.
    pub limit_state: String,
    /// firmware (the laptop's own fixed limit) or threshold.
    pub limit_mode: String,
    pub limit_end: Option<i64>,
}

fn tab_pairs(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
        .collect()
}

pub fn parse_battery(status: &str, limit: &str) -> Battery {
    let s = tab_pairs(status);
    let l = tab_pairs(limit);
    let get = |k: &str| s.get(k).cloned().unwrap_or_default();
    Battery {
        present: !get("percentage").is_empty(),
        percentage: get("percentage"),
        state: get("state"),
        rate: get("rate"),
        size: get("size"),
        time: get("time"),
        health: get("health"),
        cycles: get("cycles"),
        limit_supported: l.get("supported").map(|v| v == "1").unwrap_or(false),
        limit_state: l.get("state").cloned().unwrap_or_default(),
        limit_mode: l.get("mode").cloned().unwrap_or_default(),
        limit_end: l.get("end").and_then(|v| v.parse().ok()).filter(|v| *v > 0 && *v < 100),
    }
}

pub fn battery() -> Battery {
    if !proc::run("omarchy-battery-present", &[]).ok {
        return Battery::default();
    }
    let status = proc::run_timeout("omarchy-battery-status", &["--shell"], 10_000).out;
    let limit = proc::run_timeout("omarchy-battery-limit", &["status", "--shell"], 10_000).out;
    parse_battery(&status, &limit)
}

/// on, off or once.
pub fn set_charge_limit(mode: &str) -> Res {
    let done = match mode {
        "on" => t("Charging stops before full"),
        "once" => t("Charging to full once"),
        _ => t("Charging to full"),
    };
    command("omarchy-battery-limit", &[mode], Some(done))
}

// ---- Lid -------------------------------------------------------------------

/// What logind does when the lid closes; "ignore" still locks, because
/// Omarchy locks on the lid switch itself.
pub const LID_ACTIONS: &[&str] = &["suspend", "hibernate", "ignore", "poweroff"];

pub const KERMA_LID: &str = "/etc/systemd/logind.conf.d/90-kerma-lid.conf";

#[derive(Debug, Clone, PartialEq)]
pub struct Lid {
    pub on_battery: String,
    pub on_power: String,
}

/// Reads key=value lines of the [Login] section, later files winning, the
/// way logind does (main file first, then drop-ins sorted by name, /etc
/// shadowing /usr/lib and /run of the same name).
pub fn read_lid(root: &Path) -> Lid {
    let mut files: Vec<PathBuf> = vec![root.join("etc/systemd/logind.conf")];
    let mut dropins: HashMap<String, PathBuf> = HashMap::new();
    for dir in ["usr/lib/systemd/logind.conf.d", "run/systemd/logind.conf.d", "etc/systemd/logind.conf.d"] {
        if let Ok(entries) = std::fs::read_dir(root.join(dir)) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.ends_with(".conf") {
                    dropins.insert(name, e.path());
                }
            }
        }
    }
    let mut names: Vec<&String> = dropins.keys().collect();
    names.sort();
    files.extend(names.into_iter().map(|n| dropins[n].clone()));

    let mut lid: Option<String> = None;
    let mut power: Option<String> = None;
    for f in files {
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        let mut in_login = false;
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                in_login = line == "[Login]";
                continue;
            }
            if !in_login || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                match k.trim() {
                    "HandleLidSwitch" => lid = Some(v.trim().to_owned()),
                    "HandleLidSwitchExternalPower" => power = Some(v.trim().to_owned()),
                    _ => {}
                }
            }
        }
    }
    let on_battery = lid.unwrap_or_else(|| "suspend".into());
    // Unset, the external-power setting follows the battery one.
    let on_power = power.unwrap_or_else(|| on_battery.clone());
    Lid { on_battery, on_power }
}

pub fn lid() -> Lid {
    read_lid(Path::new("/"))
}

pub fn lid_dropin(l: &Lid) -> String {
    format!(
        "# Written by Kerma (Settings): what closing the laptop lid does.\n\
         # Delete this file to go back to Omarchy's behaviour.\n\
         [Login]\nHandleLidSwitch={}\nHandleLidSwitchExternalPower={}\n",
        l.on_battery, l.on_power
    )
}

/// Writes the drop-in as root (one polkit prompt) and asks logind to read
/// its settings again.
pub fn set_lid(l: &Lid) -> Res {
    if !LID_ACTIONS.contains(&l.on_battery.as_str()) || !LID_ACTIONS.contains(&l.on_power.as_str()) {
        return Err(t("Unknown action"));
    }
    let script = format!(
        "install -d -m 755 /etc/systemd/logind.conf.d && cat > {KERMA_LID} && chmod 644 {KERMA_LID} && systemctl kill -s HUP systemd-logind"
    );
    let r = proc::run_full("pkexec", &["sh", "-c", &script], 120_000, Some(lid_dropin(l).as_bytes()));
    if r.ok {
        Ok(Some(t("Saved")))
    } else if r.code == Some(126) || r.code == Some(127) {
        Err(t("Not changed: permission was not given"))
    } else {
        Err(format!("{}{}", r.out, r.err).trim().to_owned())
    }
}

// ---- Hibernation -------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum Hibernation {
    Ready,
    /// The kernel refuses it (Secure Boot lockdown and the like).
    Blocked,
    /// Turned off by Omarchy on this machine.
    Disabled,
    NotSetUp,
}

pub fn hibernation() -> Hibernation {
    if proc::run("omarchy-hibernation-available", &[]).ok {
        return Hibernation::Ready;
    }
    if proc::run("omarchy-sleep-disabled", &[]).ok {
        return Hibernation::Disabled;
    }
    let states = std::fs::read_to_string("/sys/power/state").unwrap_or_default();
    if !states.split_whitespace().any(|s| s == "disk") {
        return Hibernation::Blocked;
    }
    Hibernation::NotSetUp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_battery() {
        let status = "percentage\t87%\nstate\tdischarging\nrate\t9.1W\nsize\t54Wh\ntime\t4h 10m\nhealth\t90%\ncycles\t31\n";
        let limit = "state\ton\nsupported\t1\nmode\tthreshold\nend\t80\nstart\t0\n";
        let b = parse_battery(status, limit);
        assert!(b.present && b.limit_supported);
        assert_eq!((b.percentage.as_str(), b.limit_end), ("87%", Some(80)));
        let b = parse_battery("", "state\tunsupported\nsupported\t0\n");
        assert!(!b.present && !b.limit_supported);
    }

    #[test]
    fn reads_lid_like_logind() {
        let root = std::env::temp_dir().join(format!("kerma-lid-{}", std::process::id()));
        let etc = root.join("etc/systemd/logind.conf.d");
        std::fs::create_dir_all(&etc).unwrap();
        std::fs::write(root.join("etc/systemd/logind.conf"), "[Login]\n#HandleLidSwitch=poweroff\n").unwrap();
        assert_eq!(read_lid(&root), Lid { on_battery: "suspend".into(), on_power: "suspend".into() });
        std::fs::write(etc.join("30-lid-external-power.conf"), "[Login]\nHandleLidSwitchExternalPower=ignore\n").unwrap();
        assert_eq!(read_lid(&root).on_power, "ignore");
        std::fs::write(etc.join("90-kerma-lid.conf"), lid_dropin(&Lid { on_battery: "hibernate".into(), on_power: "suspend".into() })).unwrap();
        assert_eq!(read_lid(&root), Lid { on_battery: "hibernate".into(), on_power: "suspend".into() });
        std::fs::remove_dir_all(&root).unwrap();
    }
}
