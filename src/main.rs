//! kerma — Omarchy settings in every language Omarchy speaks: key bindings,
//! displays, window layouts, appearance, keyboard and mouse, sound, network,
//! Bluetooth, the bar and plugins, security and system, in one window.

mod about;
mod access;
mod apps;
mod audio_extra;
mod backend;
mod bindings;
mod bluetooth;
mod capture;
mod clock;
mod devices;
mod i18n;
mod keys;
mod monitors;
mod network;
mod paths;
mod plugins;
mod power;
mod proc;
mod rules;
mod security;
mod snapshots;
mod storage;
mod store;
mod system;
mod theme;
mod transfer;
mod ui;

use std::os::unix::process::CommandExt;

use serde_json::Value;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const CYCLE_SCRIPT: &str = include_str!("cycle-layout.sh");

fn usage() -> i32 {
    eprintln!(
        "Usage:\n  kerma                        open the settings\n  kerma <page>                 {}\n  kerma apps <app.desktop>     open one app's settings\n  kerma get <option>           e.g. general:gaps_in\n  kerma set <option> <value>   save a Hyprland option\n  kerma reset <option>         hand the value back to your own files\n  kerma bindings               every key binding as JSON\n  kerma layout-cycle [layouts] what Super + L cycles (dwindle scrolling floating)\n  kerma --version",
        ui::PAGE_IDS.join(", ")
    );
    1
}

fn parse_value(text: &str) -> Value {
    match text {
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        _ => text
            .parse::<i64>()
            .map(Value::from)
            .or_else(|_| text.parse::<f64>().map(Value::from))
            .unwrap_or_else(|_| Value::String(text.to_owned())),
    }
}

fn report(r: backend::Res) -> i32 {
    match r {
        Ok(msg) => {
            if let Some(m) = msg {
                println!("{m}");
            }
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// Commands that need no window, for scripts and agents.
fn run_command(args: &[String]) -> i32 {
    i18n::reload();
    let mut b = backend::Backend::new();
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    match a.as_slice() {
        ["get", name] => {
            match b.option(name) {
                Value::String(s) => println!("{s}"),
                Value::Null => println!(),
                v => println!("{v}"),
            }
            0
        }
        ["set", name, value] => report(b.set_option(name, parse_value(value))),
        ["reset", name] => report(b.reset_option(name)),
        ["layout-cycle"] => {
            println!("{}", b.layout_cycle_modes().join(" "));
            0
        }
        ["layout-cycle", modes @ ..] => {
            let modes: Vec<String> = modes.iter().map(|s| s.to_string()).collect();
            report(b.set_layout_cycle_modes(&modes))
        }
        ["bindings"] => {
            let (list, warning) = b.bindings();
            let json: Vec<Value> = list
                .iter()
                .map(|x| {
                    serde_json::json!({
                        "keys": x.keys, "pretty": x.pretty, "description": x.english, "title": x.title,
                        "group": x.group, "groupId": x.group_id, "kind": x.kind, "arg": x.arg,
                        "editable": x.editable, "disabled": x.disabled, "ours": x.ours,
                    })
                })
                .collect();
            println!("{}", serde_json::to_string_pretty(&json).unwrap());
            if let Some(w) = warning {
                eprintln!("{w}");
                return 1;
            }
            0
        }
        ["--version" | "-V"] => {
            println!("kerma {VERSION}");
            0
        }
        _ => usage(),
    }
}

/// Super + L runs this: no window and no GTK, so it stays quick. The
/// layouts to cycle through come from Kerma's settings, and only the three
/// Omarchy knows ever reach the script.
fn cycle_layout(direction: &str) -> i32 {
    let stored = std::fs::read_to_string(paths::settings_file())
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.get("layoutCycle").cloned());
    let modes = match stored {
        Some(Value::Array(a)) => bindings::valid_modes(a.iter().filter_map(Value::as_str)),
        _ => bindings::ALL_LAYOUTS.iter().map(|s| s.to_string()).collect(),
    };
    let err = std::process::Command::new("bash")
        .arg("-c")
        .arg(CYCLE_SCRIPT)
        .arg("kerma")
        .arg(if direction == "back" { "back" } else { "next" })
        .args(&modes)
        .exec();
    eprintln!("kerma: {err}");
    1
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("cycle-layout") {
        std::process::exit(cycle_layout(args.get(1).map(String::as_str).unwrap_or("")));
    }
    let commands = ["get", "set", "reset", "bindings", "layout-cycle", "help", "--help", "-h", "--version", "-V"];
    if let Some(first) = args.first() {
        if commands.contains(&first.as_str()) {
            std::process::exit(run_command(&args));
        }
        if !ui::PAGE_IDS.contains(&first.as_str()) {
            std::process::exit(usage());
        }
    }
    std::process::exit(ui::run(args.first().cloned(), args.get(1).cloned()));
}
