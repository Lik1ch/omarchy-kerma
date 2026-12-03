//! Drives and printers: mounting and safely removing drives through
//! UDisks2 (udisksctl), and the printers CUPS knows about.

use serde_json::Value;

use crate::backend::Res;
use crate::i18n::{t, tf};
use crate::proc::{self, lines};
use crate::system::{command, open_terminal};

// ---- Drives ----------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct Volume {
    pub path: String,
    pub label: String,
    pub size: u64,
    pub fstype: String,
    pub mountpoint: String,
    /// The disk it is on: model, and whether it can be unplugged.
    pub disk: String,
    pub disk_path: String,
    pub removable: bool,
}

impl Volume {
    pub fn locked(&self) -> bool {
        self.fstype == "crypto_LUKS"
    }
}

/// Mount points that belong to the running system: never offered.
fn system_mount(m: &str) -> bool {
    m == "/" || m == "[SWAP]" || ["/boot", "/home", "/var", "/usr", "/efi", "/nix", "/opt", "/srv"].iter().any(|p| m == *p || m.starts_with(&format!("{p}/")))
}

/// Volumes worth offering, from `lsblk -J -b`: removable drives, and other
/// disks' partitions with a filesystem, but nothing of the disk the system
/// runs from and no small boot partitions.
pub fn parse_lsblk(text: &str) -> Vec<Volume> {
    let Ok(v) = serde_json::from_str::<Value>(text) else { return Vec::new() };
    let s = |x: &Value, k: &str| x.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
    let b = |x: &Value, k: &str| x.get(k).and_then(Value::as_bool).unwrap_or(false);
    let size = |x: &Value| x.get("size").and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok())).unwrap_or(0);
    fn uses_system(x: &Value) -> bool {
        x.get("mountpoint").and_then(Value::as_str).is_some_and(system_mount)
            || x.get("mountpoints").and_then(Value::as_array).is_some_and(|m| m.iter().filter_map(Value::as_str).any(system_mount))
            || x.get("children").and_then(Value::as_array).is_some_and(|c| c.iter().any(uses_system))
    }
    let mut out = Vec::new();
    for disk in v.get("blockdevices").and_then(Value::as_array).into_iter().flatten() {
        if s(disk, "type") != "disk" || s(disk, "name").starts_with("zram") || uses_system(disk) {
            continue;
        }
        let removable = b(disk, "rm") || b(disk, "hotplug") || s(disk, "tran") == "usb";
        let model = s(disk, "model");
        let children: Vec<&Value> = disk.get("children").and_then(Value::as_array).map(|c| c.iter().collect()).unwrap_or_else(|| vec![disk]);
        for part in children {
            // An unlocked encrypted partition shows its filesystem inside.
            let inner = part.get("children").and_then(Value::as_array).and_then(|c| c.first());
            let vol = inner.filter(|_| s(part, "fstype") == "crypto_LUKS").unwrap_or(part);
            let fstype = s(vol, "fstype");
            if fstype.is_empty() || fstype == "swap" || (!removable && size(part) < 1 << 30) {
                continue;
            }
            out.push(Volume {
                path: s(vol, "path"),
                label: s(vol, "label"),
                size: size(part),
                fstype,
                mountpoint: s(vol, "mountpoint"),
                disk: model.trim().to_owned(),
                disk_path: s(disk, "path"),
                removable,
            });
        }
    }
    out
}

pub fn volumes() -> Vec<Volume> {
    parse_lsblk(&proc::run("lsblk", &["-J", "-b", "-o", "NAME,PATH,LABEL,SIZE,TYPE,MOUNTPOINT,RM,HOTPLUG,TRAN,MODEL,FSTYPE"]).out)
}

pub fn human_size(bytes: u64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1000.0 && i < units.len() - 1 {
        v /= 1000.0;
        i += 1;
    }
    if v >= 10.0 || i == 0 { format!("{v:.0} {}", units[i]) } else { format!("{v:.1} {}", units[i]) }
}

fn valid_device(path: &str) -> bool {
    path.starts_with("/dev/") && path[5..].chars().all(|c| c.is_ascii_alphanumeric() || "/-_".contains(c))
}

pub fn mount(path: &str) -> Res {
    if !valid_device(path) {
        return Ok(None);
    }
    command("udisksctl", &["mount", "--no-user-interaction", "-b", path], Some(t("Drive mounted"))).or_else(|_| {
        // Internal disks may need the password: let polkit ask.
        command("udisksctl", &["mount", "-b", path], Some(t("Drive mounted")))
    })
}

pub fn unmount(path: &str) -> Res {
    if !valid_device(path) {
        return Ok(None);
    }
    let r = proc::run_timeout("udisksctl", &["unmount", "-b", path], 60_000);
    if r.ok {
        Ok(Some(t("Drive unmounted")))
    } else if r.err.contains("target is busy") || r.err.contains("busy") {
        Err(t("The drive is in use. Close the files and windows that use it, then try again."))
    } else {
        Err(r.err.trim().to_owned())
    }
}

/// Unmounts every volume of the disk, then powers it off so it can be
/// unplugged.
pub fn eject(volumes: &[Volume], disk_path: &str) -> Res {
    if !valid_device(disk_path) {
        return Ok(None);
    }
    for v in volumes.iter().filter(|v| v.disk_path == disk_path && !v.mountpoint.is_empty()) {
        unmount(&v.path)?;
    }
    command("udisksctl", &["power-off", "-b", disk_path], Some(t("You can unplug the drive now")))
}

pub fn unlock(path: &str) -> Res {
    if !valid_device(path) {
        return Ok(None);
    }
    open_terminal(&format!("omarchy-drive-unlock {path}"))
}

// ---- Printers --------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct Printer {
    pub name: String,
    pub idle: bool,
    pub enabled: bool,
}

/// `lpstat -p` in the C locale: "printer NAME is idle.  enabled since …".
pub fn parse_lpstat(text: &str) -> Vec<Printer> {
    lines(text)
        .iter()
        .filter_map(|l| {
            let rest = l.strip_prefix("printer ")?;
            let (name, state) = rest.split_once(' ')?;
            Some(Printer { name: name.to_owned(), idle: state.contains("is idle"), enabled: !state.contains("disabled") })
        })
        .collect()
}

fn lp(program: &str, args: &[&str]) -> proc::Output {
    proc::run_with_env(program, args, 10_000, &[("LC_ALL", "C")])
}

pub fn printers() -> (Vec<Printer>, String) {
    let list = parse_lpstat(&lp("lpstat", &["-p"]).out);
    let default = lp("lpstat", &["-d"]).out.split(": ").nth(1).unwrap_or("").trim().to_owned();
    (list, default)
}

fn valid_printer(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.@".contains(c))
}

/// For this user only, so no password is needed.
pub fn set_default_printer(name: &str) -> Res {
    if !valid_printer(name) {
        return Ok(None);
    }
    command("lpoptions", &["-d", name], Some(tf("%1 is the default printer", &[name])))
}

pub fn test_page(name: &str) -> Res {
    if !valid_printer(name) {
        return Ok(None);
    }
    command("lp", &["-d", name, "/usr/share/cups/data/testprint"], Some(t("Test page sent")))
}

pub fn cancel_jobs(name: &str) -> Res {
    if !valid_printer(name) {
        return Ok(None);
    }
    command("cancel", &["-a", name], Some(t("Print jobs cancelled")))
}

pub fn remove_printer(name: &str) -> Res {
    if !valid_printer(name) {
        return Ok(None);
    }
    command("pkexec", &["lpadmin", "-x", name], Some(tf("%1 removed", &[name])))
}

pub fn add_printer() -> Res {
    if proc::spawn("system-config-printer", &[]) {
        Ok(None)
    } else {
        Err(t("Install system-config-printer to add printers."))
    }
}

pub fn cups_running() -> bool {
    proc::run("systemctl", &["is-active", "--quiet", "cups"]).ok || proc::run("systemctl", &["is-active", "--quiet", "cups.socket"]).ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_drives_and_printers() {
        let text = r#"{"blockdevices": [
          {"name":"nvme1n1","path":"/dev/nvme1n1","type":"disk","rm":false,"hotplug":false,"tran":"nvme","model":"PNY","size":2000000000000,"children":[
            {"name":"nvme1n1p1","path":"/dev/nvme1n1p1","type":"part","mountpoint":"/boot","fstype":"vfat","size":2000000000},
            {"name":"nvme1n1p2","path":"/dev/nvme1n1p2","type":"part","fstype":"crypto_LUKS","size":1990000000000,"children":[
              {"name":"root","path":"/dev/mapper/root","type":"crypt","mountpoint":"/","fstype":"btrfs"}]}]},
          {"name":"nvme0n1","path":"/dev/nvme0n1","type":"disk","rm":false,"hotplug":false,"tran":"nvme","model":"WD","size":512000000000,"children":[
            {"name":"nvme0n1p1","path":"/dev/nvme0n1p1","type":"part","fstype":"vfat","size":209715200},
            {"name":"nvme0n1p3","path":"/dev/nvme0n1p3","type":"part","fstype":"ntfs","label":"Windows","size":510000000000}]},
          {"name":"sda","path":"/dev/sda","type":"disk","rm":true,"hotplug":true,"tran":"usb","model":"SanDisk","size":"32000000000","children":[
            {"name":"sda1","path":"/dev/sda1","type":"part","fstype":"exfat","mountpoint":"/run/media/u/STICK","size":"32000000000"}]}]}"#;
        let v = parse_lsblk(text);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].label, "Windows");
        assert!(!v[0].removable);
        assert!(v[1].removable && v[1].mountpoint == "/run/media/u/STICK");
        assert_eq!(human_size(32_000_000_000), "32 GB");
        assert_eq!(human_size(1_500_000_000), "1.5 GB");
        let p = parse_lpstat("printer HP_LaserJet is idle.  enabled since Thu 03 Dec\nprinter Office disabled since Wed -\n");
        assert_eq!(p.len(), 2);
        assert!(p[0].idle && p[0].enabled);
        assert!(!p[1].enabled);
        assert!(!valid_device("/dev/sda; rm -rf"));
    }
}
