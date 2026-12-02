//! Displays: what Hyprland has now, live previews with a way back, and the
//! settings Kerma keeps for each display.

use serde_json::{json, Value};

use crate::backend::{Backend, Res};
use crate::i18n::{t, tf};
use crate::proc;
use crate::store;

#[derive(Debug, Clone, PartialEq)]
pub struct Monitor {
    pub name: String,
    pub description: String,
    pub model: String,
    /// What the settings are kept under: "desc:…" so they follow the
    /// display to whichever port it is plugged into.
    pub output: String,
    pub mode: String,
    pub modes: Vec<String>,
    pub x: i64,
    pub y: i64,
    pub scale: f64,
    pub transform: i64,
    pub disabled: bool,
}

impl Monitor {
    /// The size it takes in the layout, in logical pixels.
    pub fn logical(&self) -> (f64, f64) {
        let res = self.mode.split('@').next().unwrap_or("");
        let mut it = res.split('x').map(|n| n.parse::<f64>().unwrap_or(1000.0));
        let (w, h) = (it.next().unwrap_or(1920.0), it.next().unwrap_or(1080.0));
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        let (w, h) = (w / scale, h / scale);
        if self.transform % 2 == 1 {
            (h, w)
        } else {
            (w, h)
        }
    }
}

pub fn parse_monitors(json_text: &str) -> Vec<Monitor> {
    let Ok(Value::Array(all)) = serde_json::from_str::<Value>(json_text) else { return Vec::new() };
    all.iter()
        .map(|m| {
            let s = |k: &str| m.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
            let i = |k: &str| m.get(k).and_then(Value::as_i64).unwrap_or(0);
            let description = s("description").trim().to_owned();
            let mode = format!("{}x{}@{:.2}", i("width"), i("height"), m.get("refreshRate").and_then(Value::as_f64).unwrap_or(60.0));
            let mut modes: Vec<String> = Vec::new();
            for md in m.get("availableModes").and_then(Value::as_array).into_iter().flatten() {
                let text = md.as_str().unwrap_or("").replace("Hz", "");
                if !text.is_empty() && !modes.contains(&text) {
                    modes.push(text);
                }
            }
            if !modes.contains(&mode) {
                modes.insert(0, mode.clone());
            }
            Monitor {
                output: if description.is_empty() { s("name") } else { format!("desc:{description}") },
                name: s("name"),
                model: s("model"),
                description,
                mode,
                modes,
                x: i("x"),
                y: i("y"),
                scale: m.get("scale").and_then(Value::as_f64).unwrap_or(1.0),
                transform: i("transform"),
                disabled: m.get("disabled").and_then(Value::as_bool).unwrap_or(false),
            }
        })
        .collect()
}

fn expression(c: &Monitor) -> String {
    let value = if c.disabled {
        json!({"disabled": true})
    } else {
        json!({"mode": c.mode, "position": format!("{}x{}", c.x, c.y), "scale": c.scale, "transform": c.transform})
    };
    let lua = store::monitor_lua(&c.output, &value);
    // monitor_lua drops a zero transform; a preview has to reset it.
    if !c.disabled && c.transform == 0 {
        lua.replacen(" })", ", transform = 0 })", 1)
    } else {
        lua
    }
}

fn eval_all(configs: &[Monitor]) -> Result<(), String> {
    // Enabled displays first, so turning one off never leaves no display on.
    let mut ordered: Vec<&Monitor> = configs.iter().filter(|c| !c.disabled).collect();
    ordered.extend(configs.iter().filter(|c| c.disabled));
    for c in ordered {
        let r = proc::run_timeout("hyprctl", &["eval", &expression(c)], 5000);
        let out = r.out.trim();
        if !r.ok || (!out.is_empty() && out != "ok") {
            return Err(format!("{}{}", r.out, r.err).trim().to_owned());
        }
    }
    Ok(())
}

/// Pulls a dragged display onto the nearest edge of another, then shifts
/// the whole layout so it starts at 0,0 like Hyprland expects.
pub fn snap(cfgs: &mut [Monitor], i: usize, x: f64, y: f64) {
    let (mw, mh) = cfgs[i].logical();
    let threshold = 80.0;
    let (mut bx, mut by, mut best_x, mut best_y) = (x, y, threshold, threshold);
    for (j, o) in cfgs.iter().enumerate() {
        if j == i || o.disabled {
            continue;
        }
        let (ow, oh) = o.logical();
        let (ox, oy) = (o.x as f64, o.y as f64);
        for cx in [ox + ow, ox - mw, ox, ox + ow - mw] {
            if (cx - x).abs() < best_x {
                best_x = (cx - x).abs();
                bx = cx;
            }
        }
        for cy in [oy + oh, oy - mh, oy, oy + oh - mh] {
            if (cy - y).abs() < best_y {
                best_y = (cy - y).abs();
                by = cy;
            }
        }
    }
    cfgs[i].x = bx.round() as i64;
    cfgs[i].y = by.round() as i64;
    let min_x = cfgs.iter().filter(|c| !c.disabled).map(|c| c.x).min().unwrap_or(0);
    let min_y = cfgs.iter().filter(|c| !c.disabled).map(|c| c.y).min().unwrap_or(0);
    for c in cfgs.iter_mut() {
        c.x -= min_x;
        c.y -= min_y;
    }
}

impl Backend {
    pub fn monitors(&self) -> Vec<Monitor> {
        parse_monitors(&self.hyprctl(&["-j", "monitors", "all"]))
    }

    pub fn has_monitor_overrides(&self) -> bool {
        !self.store.monitors().is_empty()
    }

    /// Applies the settings live and remembers what was there before.
    pub fn preview_monitors(&mut self, configs: &[Monitor]) -> Res {
        if !self.hyprland {
            return Err(t("Hyprland is not running"));
        }
        if configs.iter().all(|c| c.disabled) {
            return Err(t("At least one display has to stay on."));
        }
        self.monitor_snapshot = self.monitors();
        if let Err(e) = eval_all(configs) {
            self.revert_monitors();
            return Err(tf("Hyprland did not accept the display settings:\n%1", &[&e]));
        }
        Ok(None)
    }

    pub fn revert_monitors(&mut self) {
        if !self.monitor_snapshot.is_empty() {
            let _ = eval_all(&self.monitor_snapshot);
        }
        self.monitor_snapshot.clear();
    }

    pub fn keep_monitors(&mut self, configs: &[Monitor]) -> Res {
        self.monitor_snapshot.clear();
        let previous = self.store.data.clone();
        let mut stored = self.store.monitors();
        for c in configs {
            let v = if c.disabled {
                json!({"disabled": true})
            } else {
                json!({"mode": c.mode, "position": format!("{}x{}", c.x, c.y), "scale": c.scale, "transform": c.transform})
            };
            stored.insert(c.output.clone(), v);
        }
        self.store.set_monitors(stored);
        self.apply(previous, Some(t("Display settings saved")))
    }

    pub fn reset_monitors(&mut self) -> Res {
        let previous = self.store.data.clone();
        self.store.set_monitors(Default::default());
        let r = self.apply(previous, Some(t("Displays handed back to your files")));
        // Monitor rules only take effect on a reload that includes monitors.
        if r.is_ok() {
            self.hyprctl(&["reload"]);
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_snaps() {
        let text = r#"[{"name":"eDP-1","description":"BOE 0x0A1C","model":"0x0A1C","width":1920,"height":1080,"refreshRate":165.0,
            "x":0,"y":0,"scale":1.25,"transform":0,"disabled":false,"availableModes":["1920x1080@165.00Hz","1920x1080@60.00Hz"]},
            {"name":"HDMI-A-1","description":"","model":"X","width":2560,"height":1440,"refreshRate":59.95,
            "x":3000,"y":500,"scale":1.0,"transform":1,"disabled":false,"availableModes":[]}]"#;
        let mut m = parse_monitors(text);
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].output, "desc:BOE 0x0A1C");
        assert_eq!(m[0].mode, "1920x1080@165.00");
        assert_eq!(m[0].modes, vec!["1920x1080@165.00", "1920x1080@60.00"]);
        assert_eq!(m[1].output, "HDMI-A-1");
        assert_eq!(m[0].logical(), (1536.0, 864.0));
        assert_eq!(m[1].logical(), (1440.0, 2560.0));
        // Dropped near the right edge of the laptop: it sticks to it.
        snap(&mut m, 1, 1500.0, 30.0);
        assert_eq!((m[1].x, m[1].y), (1536, 0));
        assert_eq!((m[0].x, m[0].y), (0, 0));
        assert!(expression(&m[0]).contains("transform = 0"));
        assert!(expression(&m[1]).contains("transform = 1"));
    }
}
