//! Security and privacy: what is on, and the few changes that don't need a
//! terminal (password, fingerprints, firewall through polkit). Anything else
//! that needs sudo opens in Omarchy's floating terminal.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::backend::Res;
use crate::i18n::t;
use crate::proc;
use crate::system::{command, open_terminal};

#[derive(Debug, Clone, Default)]
pub struct Status {
    pub fingerprint_device: bool,
    pub fingerprint_device_name: String,
    pub enrolled: Vec<String>,
    pub fingerprint_sudo: bool,
    pub fingerprint_lock: bool,
    pub fido2: bool,
    pub firewall: bool,
    pub sshd: bool,
    pub passwordless_sudo: bool,
    /// None when the firmware doesn't say.
    pub secure_boot: Option<bool>,
    pub encrypted: bool,
    pub crash_reports: bool,
}

pub const FINGERS: &[(&str, &str)] = &[
    ("right-index-finger", "Right index finger"),
    ("right-middle-finger", "Right middle finger"),
    ("right-thumb", "Right thumb"),
    ("right-ring-finger", "Right ring finger"),
    ("right-little-finger", "Right little finger"),
    ("left-index-finger", "Left index finger"),
    ("left-middle-finger", "Left middle finger"),
    ("left-thumb", "Left thumb"),
    ("left-ring-finger", "Left ring finger"),
    ("left-little-finger", "Left little finger"),
];

pub fn finger_name(id: &str) -> String {
    FINGERS.iter().find(|(f, _)| *f == id).map(|(_, n)| t(n)).unwrap_or_else(|| id.to_owned())
}

fn file_contains(path: &str, needle: &str) -> bool {
    std::fs::read_to_string(path).map(|t| t.contains(needle)).unwrap_or(false)
}

/// Firmware sets the last byte of the SecureBoot variable to 1 when it is on.
fn secure_boot() -> Option<bool> {
    let dir = std::fs::read_dir("/sys/firmware/efi/efivars").ok()?;
    let entry = dir.filter_map(|e| e.ok()).find(|e| e.file_name().to_string_lossy().starts_with("SecureBoot-"))?;
    let data = std::fs::read(entry.path()).ok()?;
    data.last().map(|b| *b == 1)
}

pub fn user() -> String {
    std::env::var("USER").unwrap_or_default()
}

pub fn status() -> Status {
    let list = proc::run_timeout("fprintd-list", &[&user()], 8000);
    let out = format!("{}{}", list.out, list.err);
    let device_name = regex::Regex::new(r"on (.+) \(").unwrap();
    let finger = regex::Regex::new(r"#\d+:\s*(\S+)").unwrap();
    Status {
        fingerprint_device: out.contains("Using device"),
        fingerprint_device_name: device_name.captures(&out).map(|c| c[1].trim().to_owned()).unwrap_or_default(),
        enrolled: finger.captures_iter(&out).map(|c| c[1].to_owned()).collect(),
        fingerprint_sudo: file_contains("/etc/pam.d/sudo", "pam_fprintd"),
        fingerprint_lock: std::path::Path::new("/etc/pam.d/omarchy-lock-fingerprint").exists(),
        fido2: file_contains("/etc/pam.d/sudo", "pam_u2f"),
        firewall: proc::run("systemctl", &["is-active", "ufw"]).out.trim() == "active",
        sshd: proc::run("systemctl", &["is-active", "sshd"]).out.trim() == "active",
        passwordless_sudo: proc::run("omarchy", &["sudo", "passwordless", "--active"]).ok,
        secure_boot: secure_boot(),
        encrypted: proc::run("lsblk", &["-no", "TYPE"]).out.lines().any(|l| l.trim() == "crypt"),
        crash_reports: !proc::run("omarchy", &["toggle", "enabled", "crash-capture-off"]).ok,
    }
}

/// passwd talks to a terminal, so it runs under script(1) for a pty, and
/// each password is written when its prompt appears. The C locale keeps the
/// prompts predictable; a quality complaint ends it rather than looping.
/// The passwords only ever travel over the pipe, never on a command line.
pub fn change_password(current: &str, next: &str) -> (bool, String) {
    let mut child = match Command::new("script")
        .args(["-qec", "passwd", "/dev/null"])
        .env("LC_ALL", "C")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => return (false, t("Could not change the password.")),
    };
    let mut stdin = child.stdin.take().unwrap();
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    for mut stream in [Box::new(child.stdout.take().unwrap()) as Box<dyn Read + Send>, Box::new(child.stderr.take().unwrap())] {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let mut buf = [0u8; 1024];
            while let Ok(n) = stream.read(&mut buf) {
                if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
    }
    drop(tx);

    let mut answers = vec![current.to_owned(), next.to_owned(), next.to_owned()].into_iter();
    let mut output = String::new();
    let mut seen = 0;
    let mut failure = String::new();
    let deadline = Instant::now() + Duration::from_secs(30);
    let prompt = regex::Regex::new(r"(?i)password: *$").unwrap();
    loop {
        if Instant::now() > deadline {
            let _ = child.kill();
            break;
        }
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(chunk) => output.push_str(&String::from_utf8_lossy(&chunk)),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        if let Some(i) = output.find("BAD PASSWORD: ") {
            failure = output[i + 14..].lines().next().unwrap_or("").trim().to_owned();
            let _ = child.kill();
            break;
        }
        let fresh = &output[seen..];
        if prompt.is_match(fresh.trim_end_matches(['\r', '\n']).trim_end()) || fresh.ends_with(": ") {
            seen = output.len();
            match answers.next() {
                Some(a) => {
                    let _ = stdin.write_all(format!("{a}\n").as_bytes());
                    let _ = stdin.flush();
                }
                None => {
                    let _ = child.kill();
                    break;
                }
            }
        }
    }
    drop(stdin);
    let code = child.wait().ok().and_then(|s| s.code());
    let ok = code == Some(0) && output.contains("successfully");
    let message = if ok {
        t("Password changed.")
    } else if !failure.is_empty() {
        let reasons = [
            ("The password is shorter than", "The password is too short."),
            ("is a palindrome", "The password is a palindrome."),
            ("too similar to the old one", "The new password is too similar to the old one."),
            ("dictionary word", "The password is based on a dictionary word."),
            ("too simplistic", "The password is too simple."),
            ("fewer than", "The password has too few different characters."),
        ];
        reasons
            .iter()
            .find(|(k, _)| failure.contains(k))
            .map(|(_, m)| t(m))
            .unwrap_or_else(|| crate::i18n::tf("The password was rejected: %1", &[&failure]))
    } else if output.contains("Authentication token manipulation") || output.contains("Authentication failure") {
        t("The current password is wrong.")
    } else if output.contains("do not match") {
        t("The passwords don't match.")
    } else {
        t("Could not change the password.")
    };
    (ok, message)
}

pub enum EnrollEvent {
    Progress(String, i32),
    Done(bool, String),
}

/// Runs fprintd-enroll; `send` gets each step and the end. Returns the child
/// process id so it can be cancelled.
pub fn enroll_finger(finger: &str, send: impl Fn(EnrollEvent) + Send + 'static) -> Option<u32> {
    let mut child = Command::new("fprintd-enroll")
        .args(["-f", finger])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let pid = child.id();
    let stdout = child.stdout.take().unwrap();
    send(EnrollEvent::Progress(t("Touch the fingerprint sensor"), 0));
    std::thread::spawn(move || {
        use std::io::BufRead;
        let mut passed = 0;
        let mut last = String::new();
        for line in std::io::BufReader::new(stdout).lines().map_while(Result::ok) {
            let line = line.trim().to_owned();
            let Some(result) = line.strip_prefix("Enroll result:") else { continue };
            let result = result.trim().to_owned();
            let text = match result.as_str() {
                "enroll-stage-passed" => "Good! Touch the sensor again",
                "enroll-retry-scan" => "Could not read it, try again",
                "enroll-swipe-too-short" => "Too fast, try again",
                "enroll-finger-not-centered" => "Center your finger on the sensor",
                "enroll-remove-and-retry" => "Lift your finger and touch again",
                "enroll-completed" => "Fingerprint enrolled",
                "enroll-failed" => "Could not enroll the fingerprint",
                "enroll-data-full" => "The sensor's memory is full",
                "enroll-duplicate" => "This finger is already enrolled",
                _ => "",
            };
            if result == "enroll-stage-passed" {
                passed += 1;
            }
            send(EnrollEvent::Progress(if text.is_empty() { result.clone() } else { t(text) }, passed));
            last = result;
        }
        let ok = child.wait().ok().and_then(|s| s.code()) == Some(0) && last == "enroll-completed";
        let message = match last.as_str() {
            "enroll-duplicate" => t("This finger is already enrolled."),
            "enroll-data-full" => t("The sensor's memory is full — delete an old fingerprint."),
            _ if ok => t("Fingerprint enrolled."),
            _ => t("Fingerprint enrollment did not finish."),
        };
        send(EnrollEvent::Done(ok, message));
    });
    Some(pid)
}

pub fn cancel_enroll(pid: u32) {
    unsafe {
        libc::kill(pid as i32, libc::SIGTERM);
    }
}

pub fn delete_finger(finger: &str) -> Res {
    let r = proc::run_timeout("fprintd-delete", &[&user(), "-f", finger], 10_000);
    if r.ok {
        Ok(Some(t("Fingerprint deleted")))
    } else {
        Err(crate::i18n::tf("Could not delete the fingerprint:\n%1", &[format!("{}{}", r.out, r.err).trim()]))
    }
}

/// The fixed set of commands that open in a terminal; nothing else can be
/// passed through.
pub fn run_in_terminal(action: &str) -> Res {
    let cmd = match action {
        "fingerprint-setup" => "omarchy-setup-security-fingerprint",
        "fingerprint-remove" => "omarchy-remove-security-fingerprint",
        "fido2-setup" => "omarchy-setup-security-fido2",
        "fido2-remove" => "omarchy-remove-security-fido2",
        "sshd-setup" => "omarchy-setup-security-sshd",
        "sshd-remove" => "omarchy-remove-security-sshd",
        "drive-password" => "omarchy-drive-password",
        "sudo-15" => "omarchy-sudo-passwordless 15",
        "sudo-off" => "omarchy-sudo-passwordless --disable",
        "firewall-status" => "sudo ufw status verbose; read -rp 'Press Enter to close'",
        "update" => "omarchy-update",
        "hibernation-setup" => "omarchy-hibernation-setup",
        "hibernation-remove" => "omarchy-hibernation-remove",
        _ => return Ok(None),
    };
    open_terminal(cmd)
}

pub fn set_firewall(on: bool) -> Res {
    command("pkexec", &["ufw", if on { "enable" } else { "disable" }], Some(if on { t("Firewall on") } else { t("Firewall off") }))
}

pub fn set_crash_reports(on: bool) -> Res {
    let current = !proc::run("omarchy", &["toggle", "enabled", "crash-capture-off"]).ok;
    if on == current {
        return Ok(None);
    }
    command("omarchy", &["toggle", "crash", "capture"], None)
}

pub fn lock_now() {
    proc::spawn("omarchy", &["system", "lock"]);
}

/// Apps holding the microphone (PipeWire recording streams) right now.
pub fn mic_users() -> Vec<String> {
    let mut names = Vec::new();
    let out = proc::run("pactl", &["-f", "json", "list", "source-outputs"]).out;
    if let Ok(serde_json::Value::Array(list)) = serde_json::from_str(&out) {
        for o in list {
            let props = &o["properties"];
            let name = props["application.name"].as_str().or(props["application.process.binary"].as_str()).unwrap_or("");
            if !name.is_empty() && !names.iter().any(|n| n == name) {
                names.push(name.to_owned());
            }
        }
    }
    names
}

/// Apps with a camera device (/dev/video*) open right now.
pub fn camera_users() -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for entry in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let pid = entry.file_name().to_string_lossy().into_owned();
        if !pid.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Ok(fds) = std::fs::read_dir(format!("/proc/{pid}/fd")) else { continue };
        let uses = fds.flatten().any(|fd| {
            std::fs::read_link(fd.path()).map(|p| p.to_string_lossy().starts_with("/dev/video")).unwrap_or(false)
        });
        if uses {
            if let Ok(comm) = std::fs::read_to_string(format!("/proc/{pid}/comm")) {
                let n = comm.trim().to_owned();
                if !names.contains(&n) {
                    names.push(n);
                }
            }
        }
    }
    names
}

pub fn clear_recent_files() -> Res {
    let path = crate::paths::home().join(".local/share/recently-used.xbel");
    if !path.exists() {
        return Ok(Some(t("Recent files cleared")));
    }
    let empty = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xbel version=\"1.0\" xmlns:bookmark=\"http://www.freedesktop.org/standards/desktop-bookmarks\" xmlns:mime=\"http://www.freedesktop.org/standards/shared-mime-info\">\n</xbel>\n";
    crate::store::write_atomically(&path, empty.as_bytes())?;
    Ok(Some(t("Recent files cleared")))
}
