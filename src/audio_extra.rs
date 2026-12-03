//! The microphone level, measured while a test runs, and EasyEffects for an
//! equalizer and other effects.

use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use crate::backend::Res;
use crate::i18n::t;
use crate::proc;
use crate::system::open_terminal;

/// The loudest sample of a block of 16-bit little-endian audio, 0.0 to 1.0.
pub fn peak(block: &[u8]) -> f32 {
    block.chunks_exact(2).map(|b| (i16::from_le_bytes([b[0], b[1]]) as i32).unsigned_abs()).max().unwrap_or(0) as f32 / 32768.0
}

/// Records from the default microphone and keeps its level in `level`
/// (f32 bits) until the returned process is killed.
pub fn start_meter(level: Arc<AtomicU32>) -> Option<Child> {
    let mut child = Command::new("parec")
        .args(["--device=@DEFAULT_SOURCE@", "--format=s16le", "--rate=16000", "--channels=1", "--latency-msec=40", "--raw", "--client-name=Kerma", "--stream-name=Microphone test"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .stdin(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    std::thread::spawn(move || {
        let mut buf = [0u8; 1280];
        while let Ok(n) = out.read(&mut buf) {
            if n == 0 {
                break;
            }
            level.store(peak(&buf[..n]).to_bits(), Ordering::Relaxed);
        }
    });
    Some(child)
}

pub fn easyeffects_installed() -> bool {
    proc::run("sh", &["-c", "command -v easyeffects"]).ok
}

/// Output presets saved in EasyEffects, by name.
pub fn easyeffects_presets() -> Vec<String> {
    let home = crate::paths::home();
    let mut out: Vec<String> = Vec::new();
    for dir in [crate::paths::data_home().join("easyeffects/output"), home.join(".config/easyeffects/output")] {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "json") {
                if let Some(stem) = p.file_stem().map(|s| s.to_string_lossy().into_owned()) {
                    if !out.contains(&stem) {
                        out.push(stem);
                    }
                }
            }
        }
    }
    out.sort();
    out
}

pub fn open_easyeffects() -> Res {
    if proc::spawn("easyeffects", &[]) {
        Ok(None)
    } else {
        Err(t("Could not start EasyEffects"))
    }
}

pub fn load_preset(name: &str) -> Res {
    if name.contains('/') || name.is_empty() {
        return Ok(None);
    }
    crate::system::command("easyeffects", &["--load-preset", name], None)
}

pub fn install_easyeffects() -> Res {
    open_terminal("omarchy pkg add easyeffects")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_peak() {
        assert_eq!(peak(&[0, 0, 0, 0]), 0.0);
        let loud = (-16384i16).to_le_bytes();
        assert_eq!(peak(&[0, 0, loud[0], loud[1]]), 0.5);
    }
}
