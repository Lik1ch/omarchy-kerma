//! System snapshots (Btrfs and Snapper), through omarchy-snapshot: making
//! one, and going back to one. Restoring runs in a terminal, where Omarchy
//! asks for the password and a last confirmation itself.

use serde_json::Value;

use crate::backend::Res;
use crate::i18n::t;
use crate::proc;
use crate::system::open_terminal;

#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub number: u64,
    pub date: String,
    pub description: String,
}

/// `snapper --jsonout list`, newest first, without snapshot 0 (the running
/// system).
pub fn parse_list(text: &str) -> Vec<Snapshot> {
    let Ok(v) = serde_json::from_str::<Value>(text) else { return Vec::new() };
    let mut out: Vec<Snapshot> = v
        .get("root")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let number = s.get("number").and_then(Value::as_u64).filter(|n| *n > 0)?;
            let text = |k: &str| s.get(k).and_then(Value::as_str).unwrap_or("").trim().to_owned();
            Some(Snapshot { number, date: text("date"), description: text("description") })
        })
        .collect();
    out.sort_by_key(|s| std::cmp::Reverse(s.number));
    out
}

/// Snapper is installed and has a configuration for the root subvolume.
pub fn available() -> bool {
    proc::run("snapper", &["--csvout", "list-configs"]).out.lines().skip(1).any(|l| l.split(',').next() == Some("root"))
}

/// Limine restores from its own menu of snapshots; systemd-boot goes back
/// to one picked by number.
pub fn systemd_boot() -> bool {
    proc::run("omarchy-boot-backend", &[]).out.trim() == "systemd-boot"
}

/// Listing needs root, so it asks for the password.
pub fn list() -> Result<Vec<Snapshot>, String> {
    let r = proc::run_timeout("pkexec", &["snapper", "-c", "root", "--jsonout", "list"], 120_000);
    if r.ok {
        Ok(parse_list(&r.out))
    } else {
        Err(t("Could not read the snapshots."))
    }
}

const PAUSE: &str = "; read -rp '\u{23ce} '";

pub fn create() -> Res {
    open_terminal(&format!("omarchy snapshot create{PAUSE}"))
}

/// `None`: let Omarchy ask which one.
pub fn restore(number: Option<u64>) -> Res {
    match number {
        Some(n) => open_terminal(&format!("omarchy snapshot restore {n}")),
        None => open_terminal("omarchy snapshot restore"),
    }
}

pub fn boot_into(number: u64) -> Res {
    open_terminal(&format!("omarchy snapshot boot {number}"))
}

/// Whether the running system was started from a snapshot.
pub fn booted_snapshot() -> Option<u64> {
    let cmdline = std::fs::read_to_string("/proc/cmdline").ok()?;
    let rest = cmdline.split("/.snapshots/").nth(1)?;
    rest.split('/').next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_snapper() {
        let text = r#"{"root": [{"number": 0, "date": "", "description": "current"},
            {"number": 4, "date": "2026-11-30 10:00:01", "description": "4.6.0"},
            {"number": 7, "date": "2026-12-02 09:12:44", "description": "4.6.0rc3"}]}"#;
        let s = parse_list(text);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].number, 7);
        assert_eq!(s[1].description, "4.6.0");
    }
}
