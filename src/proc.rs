//! Running other programs: always with an argument list (never a shell
//! line built from text), a deadline, and optional input on stdin.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use crate::i18n::tf;

#[derive(Debug, Default, Clone)]
pub struct Output {
    pub ok: bool,
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
}

pub fn run(program: &str, args: &[&str]) -> Output {
    run_full(program, args, 10_000, None)
}

pub fn run_timeout(program: &str, args: &[&str], timeout_ms: u64) -> Output {
    run_full(program, args, timeout_ms, None)
}

pub fn run_full(program: &str, args: &[&str], timeout_ms: u64, input: Option<&[u8]>) -> Output {
    run_inner(program, args, timeout_ms, input, &[])
}

/// With extra environment variables (LC_ALL=C for output that is parsed).
pub fn run_with_env(program: &str, args: &[&str], timeout_ms: u64, env: &[(&str, &str)]) -> Output {
    run_inner(program, args, timeout_ms, None, env)
}

fn run_inner(program: &str, args: &[&str], timeout_ms: u64, input: Option<&[u8]>, env: &[(&str, &str)]) -> Output {
    use std::os::unix::process::CommandExt;
    let mut child = match Command::new(program)
        .args(args)
        .envs(env.iter().copied())
        .process_group(0)
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => {
            return Output { err: tf("Could not start %1", &[program]), ..Default::default() };
        }
    };
    if let Some(data) = input {
        if let Some(mut stdin) = child.stdin.take() {
            let data = data.to_vec();
            thread::spawn(move || {
                let _ = stdin.write_all(&data);
            });
        }
    }
    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let out_reader = thread::spawn(move || {
        let mut s = Vec::new();
        let _ = stdout.read_to_end(&mut s);
        s
    });
    let err_reader = thread::spawn(move || {
        let mut s = Vec::new();
        let _ = stderr.read_to_end(&mut s);
        s
    });

    let (tx, rx) = mpsc::channel();
    let pid = child.id();
    thread::spawn(move || {
        let status = child.wait();
        let _ = tx.send(status);
    });
    let status = match rx.recv_timeout(Duration::from_millis(timeout_ms)) {
        Ok(s) => s.ok(),
        Err(_) => {
            // Past the deadline: stop it and anything it started, and say so
            // instead of hanging the window.
            unsafe {
                libc::kill(-(pid as i32), libc::SIGKILL);
            }
            let _ = rx.recv_timeout(Duration::from_millis(1000));
            return Output { err: tf("%1 is not responding", &[program]), ..Default::default() };
        }
    };
    let out = String::from_utf8_lossy(&out_reader.join().unwrap_or_default()).into_owned();
    let err = String::from_utf8_lossy(&err_reader.join().unwrap_or_default()).into_owned();
    let code = status.and_then(|s| s.code());
    Output { ok: code == Some(0), code, out, err }
}

/// Starts a program that lives on by itself (a terminal, a picker).
pub fn spawn(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|mut c| {
            // Reaped in the background so it never lingers as a zombie.
            thread::spawn(move || {
                let _ = c.wait();
            });
        })
        .is_ok()
}

pub fn exists(program: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else { return false };
    std::env::split_paths(&path).any(|dir| {
        let p = dir.join(program);
        p.is_file()
            && std::fs::metadata(&p).map(|m| {
                use std::os::unix::fs::PermissionsExt;
                m.permissions().mode() & 0o111 != 0
            }).unwrap_or(false)
    })
}

/// Non-empty trimmed lines.
pub fn lines(text: &str) -> Vec<String> {
    text.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_and_times_out() {
        let r = run("sh", &["-c", "echo hi; echo oops >&2; exit 3"]);
        assert!(!r.ok);
        assert_eq!(r.code, Some(3));
        assert_eq!(r.out.trim(), "hi");
        assert_eq!(r.err.trim(), "oops");
        let r = run_full("cat", &[], 2000, Some(b"piped"));
        assert_eq!(r.out, "piped");
        let r = run_timeout("sleep", &["5"], 200);
        assert!(!r.ok && r.err.contains("sleep"));
        let r = run("no-such-program-kerma", &[]);
        assert!(!r.ok && r.err.contains("no-such-program-kerma"));
    }
}
