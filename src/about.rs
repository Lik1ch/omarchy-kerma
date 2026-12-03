//! About this computer: the hardware, and what the last system updates
//! changed (from pacman's log).

use std::collections::BTreeMap;

use crate::i18n::tf;
use crate::proc;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hardware {
    pub model: String,
    pub cpu: String,
    pub gpus: Vec<String>,
    pub memory_gb: f64,
    pub disk: String,
}

fn read(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_default().trim().to_owned()
}

/// "Lenovo Legion 5 15ACH6H": the vendor and the product's own name, which
/// some makers keep in product_version rather than product_name.
pub fn model_name(vendor: &str, name: &str, version: &str) -> String {
    let junk = |s: &str| s.is_empty() || s.eq_ignore_ascii_case("to be filled by o.e.m.") || s.eq_ignore_ascii_case("default string") || s == "System Product Name";
    let product = if !junk(version) && version.chars().any(|c| c.is_ascii_alphabetic()) && version.contains(' ') { version } else { name };
    let vendor = if vendor.chars().all(|c| !c.is_lowercase()) && vendor.len() > 3 {
        // LENOVO → Lenovo
        let mut v = vendor.to_lowercase();
        v[..1].make_ascii_uppercase();
        v
    } else {
        vendor.to_owned()
    };
    [vendor.as_str(), if junk(product) { "" } else { product }].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" ")
}

/// Graphics cards from lspci, without the bus address and class.
pub fn parse_gpus(lspci: &str) -> Vec<String> {
    lspci
        .lines()
        .filter(|l| ["VGA compatible controller", "3D controller", "Display controller"].iter().any(|k| l.contains(k)))
        .filter_map(|l| l.split_once(": ").map(|x| x.1))
        .map(|l| l.split(" (rev").next().unwrap_or(l).trim().to_owned())
        .collect()
}

pub fn hardware() -> Hardware {
    let cpu = read("/proc/cpuinfo").lines().find_map(|l| l.strip_prefix("model name")?.split_once(':').map(|x| x.1.trim().to_owned())).unwrap_or_default();
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0);
    let mem_kb: f64 = read("/proc/meminfo").lines().find_map(|l| l.strip_prefix("MemTotal:")?.trim().split(' ').next()?.parse().ok()).unwrap_or(0.0);
    let df = proc::run("df", &["-h", "--output=size,avail", "/"]).out;
    // df -h says "1,9T"; people read "1,9 TB".
    let size = |s: &str| match s.char_indices().last() {
        Some((i, u)) if "KMGTP".contains(u) => format!("{} {u}B", &s[..i]),
        _ => s.to_owned(),
    };
    let disk = df.lines().nth(1).map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        tf("%1, %2 free", &[&size(f.first().unwrap_or(&"")), &size(f.get(1).unwrap_or(&""))])
    });
    Hardware {
        model: model_name(&read("/sys/class/dmi/id/sys_vendor"), &read("/sys/class/dmi/id/product_name"), &read("/sys/class/dmi/id/product_version")),
        cpu: if threads > 0 { tf("%1, %2 threads", &[&cpu, &threads.to_string()]) } else { cpu },
        gpus: parse_gpus(&proc::run("lspci", &[]).out),
        memory_gb: (mem_kb / 1024.0 / 1024.0 * 10.0).round() / 10.0,
        disk: disk.unwrap_or_default(),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Update {
    pub date: String,
    /// name → "old → new", or "+ version" when newly installed.
    pub packages: BTreeMap<String, String>,
}

/// Full system upgrades, newest first, each with what it changed.
pub fn parse_pacman_log(text: &str) -> Vec<Update> {
    let mut out: Vec<Update> = Vec::new();
    let mut current: Option<Update> = None;
    for line in text.lines() {
        if line.contains("[PACMAN] starting full system upgrade") {
            if let Some(u) = current.take().filter(|u| !u.packages.is_empty()) {
                out.push(u);
            }
            let date = line.get(1..17).unwrap_or("").replace('T', " ");
            current = Some(Update { date, packages: BTreeMap::new() });
        } else if line.contains("[PACMAN] Running") {
            if let Some(u) = current.take().filter(|u| !u.packages.is_empty()) {
                out.push(u);
            }
        } else if let (Some(u), Some(rest)) = (current.as_mut(), line.split("[ALPM] ").nth(1)) {
            if let Some(p) = rest.strip_prefix("upgraded ") {
                if let Some((name, v)) = p.split_once(" (") {
                    u.packages.insert(name.to_owned(), v.trim_end_matches(')').replace(" -> ", " → "));
                }
            } else if let Some(p) = rest.strip_prefix("installed ") {
                if let Some((name, v)) = p.split_once(" (") {
                    u.packages.insert(name.to_owned(), format!("+ {}", v.trim_end_matches(')')));
                }
            }
        }
    }
    if let Some(u) = current.filter(|u| !u.packages.is_empty()) {
        out.push(u);
    }
    out.reverse();
    out
}

pub fn updates(limit: usize) -> Vec<Update> {
    let mut all = parse_pacman_log(&std::fs::read_to_string("/var/log/pacman.log").unwrap_or_default());
    all.truncate(limit);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_hardware_and_updates() {
        assert_eq!(model_name("LENOVO", "82JU", "Legion 5 15ACH6H"), "Lenovo Legion 5 15ACH6H");
        assert_eq!(model_name("Framework", "Laptop 13 (AMD Ryzen 7040Series)", "A7"), "Framework Laptop 13 (AMD Ryzen 7040Series)");
        let gpus = parse_gpus("01:00.0 VGA compatible controller: NVIDIA Corporation GA106M [GeForce RTX 3060 Mobile / Max-Q] (rev a1)\n00:02.0 Audio device: X\n");
        assert_eq!(gpus, vec!["NVIDIA Corporation GA106M [GeForce RTX 3060 Mobile / Max-Q]"]);
        let log = "[2026-12-02T14:04:11+0100] [PACMAN] starting full system upgrade
[2026-12-02T14:05:00+0100] [ALPM] upgraded bat (0.26.1-3 -> 0.27.0-1)
[2026-12-02T14:05:01+0100] [ALPM] installed foo (1.0-1)
[2026-12-02T15:00:00+0100] [PACMAN] Running 'pacman -S bar'
[2026-12-02T15:00:01+0100] [ALPM] installed bar (2.0-1)
[2026-12-03T17:58:34+0100] [PACMAN] starting full system upgrade
[2026-12-03T17:58:40+0100] [ALPM] upgraded openssl (4.1.0-1 -> 4.1.1-1)";
        let u = parse_pacman_log(log);
        assert_eq!(u.len(), 2);
        assert_eq!(u[0].date, "2026-12-03 17:58");
        assert_eq!(u[1].packages["bat"], "0.26.1-3 → 0.27.0-1");
        assert_eq!(u[1].packages["foo"], "+ 1.0-1");
        assert!(!u[1].packages.contains_key("bar"));
    }
}
