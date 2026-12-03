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
    /// The port of the display this one shows a copy of, or empty.
    pub mirror: String,
    pub ten_bit: bool,
    pub hdr: bool,
    /// Variable refresh rate: -1 as set for all displays, 0 off, 1 on,
    /// 2 only for fullscreen windows.
    pub vrr: i64,
}

impl Monitor {
    /// On, with a picture of its own: drawn on the arrangement.
    pub fn shown(&self) -> bool {
        !self.disabled && self.mirror.is_empty()
    }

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
                mirror: Some(s("mirrorOf")).filter(|v| !v.is_empty() && v != "none").unwrap_or_default(),
                ten_bit: s("currentFormat").contains("2101010"),
                hdr: s("colorManagementPreset").starts_with("hdr"),
                vrr: -1,
            }
        })
        .collect()
}

/// What Kerma keeps for a display: only what differs from Hyprland's own.
pub fn stored_value(c: &Monitor) -> Value {
    if c.disabled {
        return json!({"disabled": true});
    }
    let mut v = json!({"mode": c.mode, "position": format!("{}x{}", c.x, c.y), "scale": c.scale, "transform": c.transform});
    if !c.mirror.is_empty() {
        v["mirror"] = json!(c.mirror);
    }
    if c.ten_bit || c.hdr {
        v["bitdepth"] = json!(10);
    }
    if c.hdr {
        v["cm"] = json!("hdr");
    }
    if c.vrr >= 0 {
        v["vrr"] = json!(c.vrr);
    }
    v
}

/// A preview sets every field, so going back undoes each of them.
fn expression(c: &Monitor, global_vrr: i64) -> String {
    let mut value = stored_value(c);
    if !c.disabled {
        value["mirror"] = json!(c.mirror);
        value["bitdepth"] = json!(if c.ten_bit || c.hdr { 10 } else { 8 });
        value["cm"] = json!(if c.hdr { "hdr" } else { "auto" });
        value["vrr"] = json!(if c.vrr >= 0 { c.vrr } else { global_vrr });
    }
    let lua = store::monitor_lua(&c.output, &value);
    // monitor_lua drops a zero transform; a preview has to reset it.
    if !c.disabled && c.transform == 0 {
        lua.replacen(" })", ", transform = 0 })", 1)
    } else {
        lua
    }
}

fn eval_all(configs: &[Monitor]) -> Result<(), String> {
    let global_vrr = serde_json::from_str::<Value>(&proc::run("hyprctl", &["getoption", "misc:vrr", "-j"]).out)
        .ok()
        .and_then(|v| v.get("int").and_then(Value::as_i64))
        .unwrap_or(0);
    // Enabled displays first, so turning one off never leaves no display on.
    let mut ordered: Vec<&Monitor> = configs.iter().filter(|c| !c.disabled).collect();
    ordered.extend(configs.iter().filter(|c| c.disabled));
    for c in ordered {
        let r = proc::run_timeout("hyprctl", &["eval", &expression(c, global_vrr)], 5000);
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
        if j == i || !o.shown() {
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

/// Built-in panels: a profile may turn them off, and they come back when
/// its displays are unplugged.
pub fn is_internal(port: &str) -> bool {
    ["eDP", "LVDS", "DSI"].iter().any(|p| port.starts_with(p))
}

/// A saved layout and the external displays it is for.
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    pub name: String,
    /// Descriptions of the external displays that have to be plugged in.
    pub displays: Vec<String>,
    /// External displays the profile turns off; they may be there or not.
    pub optional: Vec<String>,
}

pub fn parse_profiles(v: &Value) -> Vec<Profile> {
    let strings = |p: &Value, k: &str| -> Vec<String> {
        p.get(k).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
    };
    v.as_array()
        .into_iter()
        .flatten()
        .map(|p| Profile {
            name: p.get("name").and_then(Value::as_str).unwrap_or("").to_owned(),
            displays: strings(p, "displays"),
            optional: strings(p, "optional"),
        })
        .collect()
}

/// The profile for the external displays plugged in now, the way the
/// generated Lua picks it.
pub fn matching_profile(profiles: &[Profile], monitors: &[Monitor]) -> Option<usize> {
    let present: Vec<&str> = monitors.iter().filter(|m| !is_internal(&m.name)).map(|m| m.description.as_str()).collect();
    profiles.iter().position(|p| {
        p.displays.iter().all(|d| present.contains(&d.as_str()))
            && present.iter().all(|d| p.displays.iter().chain(&p.optional).any(|x| x == d))
    })
}

/// Lua that applies the matching profile while the config loads and
/// whenever a display comes or goes; with none matching, built-in panels a
/// profile turned off come back.
pub fn profiles_lua(profiles: &Value, stored: &serde_json::Map<String, Value>) -> Vec<String> {
    let Some(list) = profiles.as_array().filter(|l| !l.is_empty()) else { return Vec::new() };
    let mut lines = vec!["local kerma_profiles = {".to_owned()];
    let mut restore: Vec<String> = Vec::new();
    for p in list {
        let quoted = |k: &str| -> String {
            p.get(k).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(store::lua_string).collect::<Vec<_>>().join(", ")
        };
        let mut rules = Vec::new();
        for (output, rule) in p.get("rules").and_then(Value::as_object).into_iter().flatten() {
            let lua = store::monitor_lua(output, rule);
            rules.push(lua.trim_start_matches("hl.monitor(").trim_end_matches(')').to_owned());
        }
        lines.push(format!("  {{ displays = {{ {} }}, optional = {{ {} }}, rules = {{ {} }} }},", quoted("displays"), quoted("optional"), rules.join(", ")));
        for port in p.get("internal").and_then(Value::as_object).into_iter().flatten() {
            let (port, output) = (port.0, port.1.as_str().unwrap_or(""));
            let rule = match stored.get(output) {
                Some(v) if !v.get("disabled").and_then(Value::as_bool).unwrap_or(false) => store::monitor_lua(port, v),
                _ => format!("hl.monitor({{ output = {}, disabled = false }})", store::lua_string(port)),
            };
            let rule = rule.trim_start_matches("hl.monitor(").trim_end_matches(')').to_owned();
            if !restore.contains(&rule) {
                restore.push(rule);
            }
        }
    }
    lines.push("}".into());
    lines.push(format!("local kerma_restore = {{ {} }}", restore.join(", ")));
    lines.push(
        r#"local function kerma_profile()
  local present = {}
  for _, m in ipairs(hl.get_monitors()) do
    local name = m.name or ""
    if not (name:match("^eDP") or name:match("^LVDS") or name:match("^DSI")) then
      present[m.description or ""] = true
    end
  end
  for _, p in ipairs(kerma_profiles) do
    local known, ok = {}, true
    for _, d in ipairs(p.displays) do
      known[d] = true
      ok = ok and present[d] == true
    end
    for _, d in ipairs(p.optional) do known[d] = true end
    for d in pairs(present) do ok = ok and known[d] == true end
    if ok then
      for _, r in ipairs(p.rules) do hl.monitor(r) end
      return
    end
  end
  for _, r in ipairs(kerma_restore) do hl.monitor(r) end
end
kerma_profile()
hl.on("monitor.added", function() kerma_profile() end)
hl.on("monitor.removed", function() kerma_profile() end)"#
            .into(),
    );
    lines
}

impl Backend {
    pub fn monitor_profiles(&self) -> Vec<Profile> {
        parse_profiles(self.store.data.get("monitor_profiles").unwrap_or(&Value::Null))
    }

    /// Keeps the layout as it is now for the external displays plugged in;
    /// one with the same displays is replaced.
    pub fn save_monitor_profile(&mut self, name: &str, configs: &[Monitor]) -> Res {
        let name = name.trim();
        if name.is_empty() {
            return Err(t("Give the profile a name."));
        }
        if configs.iter().all(|c| c.disabled) {
            return Err(t("At least one display has to stay on."));
        }
        let mut displays = Vec::new();
        let mut optional = Vec::new();
        let mut rules = serde_json::Map::new();
        let mut internal = serde_json::Map::new();
        for c in configs {
            if is_internal(&c.name) {
                internal.insert(c.name.clone(), json!(c.output));
            } else if c.disabled {
                optional.push(c.description.clone());
            } else {
                displays.push(c.description.clone());
            }
            rules.insert(c.output.clone(), stored_value(c));
        }
        if displays.is_empty() && optional.is_empty() {
            return Err(t("Plug in another display first: a profile is for a set of displays."));
        }
        let previous = self.store.data.clone();
        let mut list: Vec<Value> = self.store.data.get("monitor_profiles").and_then(Value::as_array).cloned().unwrap_or_default();
        let mut sorted = displays.clone();
        sorted.sort();
        list.retain(|p| {
            let mut d: Vec<String> = parse_profiles(&json!([p]))[0].displays.clone();
            d.sort();
            d != sorted
        });
        list.push(json!({"name": name, "displays": displays, "optional": optional, "rules": rules, "internal": internal}));
        self.store.data.insert("monitor_profiles".into(), Value::Array(list));
        self.apply(previous, Some(tf("Profile “%1” saved", &[name])))
    }

    pub fn remove_monitor_profile(&mut self, index: usize) -> Res {
        let previous = self.store.data.clone();
        if let Some(Value::Array(list)) = self.store.data.get_mut("monitor_profiles") {
            if index < list.len() {
                list.remove(index);
            }
        }
        self.apply(previous, None)
    }

    /// What Hyprland runs now, with the choices it can't report (variable
    /// refresh "as for all displays") taken from what Kerma keeps.
    pub fn monitors(&self) -> Vec<Monitor> {
        let stored = self.store.monitors();
        let mut all = parse_monitors(&self.hyprctl(&["-j", "monitors", "all"]));
        for m in &mut all {
            if let Some(v) = stored.get(&m.output).and_then(|v| v.get("vrr")).and_then(Value::as_i64) {
                m.vrr = v;
            }
        }
        all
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
            stored.insert(c.output.clone(), stored_value(c));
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
        assert!(expression(&m[0], 0).contains("transform = 0"));
        assert!(expression(&m[1], 0).contains("transform = 1"));
        assert!(expression(&m[0], 0).contains(r#"cm = "auto""#));
        m[0].hdr = true;
        let v = stored_value(&m[0]);
        assert_eq!((v["bitdepth"].as_i64(), v["cm"].as_str()), (Some(10), Some("hdr")));
        assert!(stored_value(&m[1]).get("vrr").is_none());
        // A profile for the HDMI display that turns the laptop panel off.
        let profiles = json!([{"name": "Desk", "displays": ["X"], "optional": [], "internal": {"eDP-1": "desc:BOE 0x0A1C"},
            "rules": {"desc:BOE 0x0A1C": {"disabled": true}}}]);
        let lua = profiles_lua(&profiles, &Default::default()).join("\n");
        assert!(lua.contains(r#"rules = { { output = "desc:BOE 0x0A1C", disabled = true } }"#));
        assert!(lua.contains(r#"local kerma_restore = { { output = "eDP-1", disabled = false } }"#));
        let parsed = parse_profiles(&profiles);
        m[1].description = "X".into();
        assert_eq!(matching_profile(&parsed, &m), Some(0));
        m[1].description = "Y".into();
        assert_eq!(matching_profile(&parsed, &m), None);
    }
}
