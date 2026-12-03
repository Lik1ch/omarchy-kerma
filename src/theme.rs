//! The window takes the colors and font of the current Omarchy theme, and
//! follows it when the theme changes. Theme watching follows Omacut (MIT,
//! David Heinemeier Hansson).

use std::collections::HashMap;
use std::path::PathBuf;

use crate::paths;

pub fn theme_dir() -> PathBuf {
    paths::state_home().join("omarchy/current/theme")
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Colors {
    pub map: HashMap<String, String>,
    pub light: bool,
}

pub fn parse_colors(text: &str) -> HashMap<String, String> {
    let re = regex::Regex::new(r#"(?m)^\s*([a-z_0-9]+)\s*=\s*["'](#[0-9a-fA-F]{6})["']"#).unwrap();
    re.captures_iter(text).map(|c| (c[1].to_owned(), c[2].to_owned())).collect()
}

pub fn load() -> Colors {
    let dir = theme_dir();
    Colors {
        map: std::fs::read_to_string(dir.join("colors.toml")).map(|t| parse_colors(&t)).unwrap_or_default(),
        light: dir.join("light.mode").exists(),
    }
}

fn rgb(hex: &str) -> Option<(f64, f64, f64)> {
    let h = hex.strip_prefix('#')?;
    let v = u32::from_str_radix(h, 16).ok()?;
    Some((((v >> 16) & 255) as f64 / 255.0, ((v >> 8) & 255) as f64 / 255.0, (v & 255) as f64 / 255.0))
}

/// Black or white, whichever reads on the color (WCAG relative luminance).
pub fn foreground_on(hex: &str) -> &'static str {
    let Some((r, g, b)) = rgb(hex) else { return "white" };
    let lin = |v: f64| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    if 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b) > 0.179 {
        "black"
    } else {
        "white"
    }
}

/// A color mixed toward white (or black) by `amount`.
fn shade(hex: &str, amount: f64) -> String {
    let Some((r, g, b)) = rgb(hex) else { return hex.to_owned() };
    let mix = |c: f64| {
        let target = if amount >= 0.0 { 1.0 } else { 0.0 };
        ((c + (target - c) * amount.abs()) * 255.0).round() as u8
    };
    format!("#{:02x}{:02x}{:02x}", mix(r), mix(g), mix(b))
}

/// The style sheet: libadwaita 1.6 and later read CSS variables, older
/// versions named colors.
pub fn css(colors: &Colors, font: &str, adw_minor: u32) -> String {
    let get = |k: &str| colors.map.get(k).cloned();
    let mut out = String::new();
    if let (Some(bg), Some(fg)) = (get("background"), get("foreground")) {
        let accent = get("accent").or_else(|| get("color4")).unwrap_or_else(|| fg.clone());
        let lift = if colors.light { -0.04 } else { 0.05 };
        let sidebar = shade(&bg, if colors.light { -0.03 } else { -0.15 });
        let card = shade(&bg, lift);
        let pairs = [
            ("accent-color", accent.clone()),
            ("accent-bg-color", accent.clone()),
            ("accent-fg-color", foreground_on(&accent).to_owned()),
            ("window-bg-color", bg.clone()),
            ("window-fg-color", fg.clone()),
            ("view-bg-color", bg.clone()),
            ("view-fg-color", fg.clone()),
            ("headerbar-bg-color", bg.clone()),
            ("headerbar-fg-color", fg.clone()),
            ("sidebar-bg-color", sidebar.clone()),
            ("sidebar-fg-color", fg.clone()),
            ("card-bg-color", card.clone()),
            ("card-fg-color", fg.clone()),
            ("dialog-bg-color", card.clone()),
            ("dialog-fg-color", fg.clone()),
            ("popover-bg-color", card.clone()),
            ("popover-fg-color", fg.clone()),
            ("destructive-bg-color", get("color1").unwrap_or_else(|| "#e01b24".into())),
        ];
        if adw_minor >= 6 {
            out.push_str(":root {\n");
            for (k, v) in &pairs {
                out.push_str(&format!("  --{k}: {v};\n"));
            }
            out.push_str("}\n");
        } else {
            for (k, v) in &pairs {
                out.push_str(&format!("@define-color {} {v};\n", k.replace('-', "_")));
            }
        }
    }
    if !font.is_empty() && !font.contains(['"', '\\', ';', '}', '{']) {
        out.push_str(&format!("window {{ font-family: \"{font}\"; }}\n"));
    }
    out.push_str(
        r#".keycap { padding: 2px 8px; border-radius: 5px; border: 1px solid alpha(currentColor, 0.18); background: alpha(currentColor, 0.06); font-size: 0.9em; }
.monitor-canvas { border-radius: 10px; background: alpha(currentColor, 0.04); }
.layout-card { padding: 14px; }
.layout-card.selected { box-shadow: inset 0 0 0 2px @accent_bg_color; }
.status-on { color: @accent_color; font-weight: bold; }
.sidebar-heading { font-size: 0.8em; font-weight: bold; opacity: 0.55; margin: 4px 12px 2px 12px; }
.sidebar-heading.not-first { margin-top: 14px; }
.status-off { opacity: 0.6; }
.search-hit { background-color: alpha(@accent_bg_color, 0.28); }
row { transition: background-color 400ms ease-out; }
"#,
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_to_css() {
        let map = parse_colors("accent = \"#7aa2f7\"\nbackground = '#1a1b26'\nforeground = \"#c0caf5\"\nbad = \"red\"\n");
        assert_eq!(map.len(), 3);
        let c = Colors { map, light: false };
        let new = css(&c, "JetBrainsMono Nerd Font", 8);
        assert!(new.contains("--accent-bg-color: #7aa2f7;"));
        assert!(new.contains("font-family: \"JetBrainsMono Nerd Font\""));
        let old = css(&c, "", 5);
        assert!(old.contains("@define-color accent_bg_color #7aa2f7;"));
        assert_eq!(foreground_on("#ffffff"), "black");
        assert_eq!(foreground_on("#000000"), "white");
        assert!(!css(&c, "x\"; } * { color: red", 8).contains("color: red"));
    }
}
