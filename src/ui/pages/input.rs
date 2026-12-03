//! Keyboard and mouse: layouts and how to switch them, key repeat, mouse
//! and touchpad, touchpad gestures, and settings for single devices.

use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;
use serde_json::json;

use crate::devices;

use crate::i18n::t;
use crate::system::{self, Layout, KNOWN_LAYOUTS};
use crate::ui::widgets::{self as w, Slider};
use crate::ui::Ctx;

fn save(ctx: &Rc<Ctx>, list: Vec<Layout>) {
    let r = system::set_layouts(&ctx.backend.borrow(), &list);
    ctx.notify(&r);
    ctx.reload();
}

pub fn build(ctx: &Rc<Ctx>) -> gtk::Widget {
    let p = w::page("", "");
    let layouts = system::layouts();

    let g = w::group(&p, &t("Layouts"));
    for (i, l) in layouts.iter().enumerate() {
        let mut hint = l.code.clone();
        if !l.variant.is_empty() {
            hint.push_str(&format!(" · {}", l.variant));
        }
        if i == 0 {
            hint.push_str(&format!(" · {}", t("main")));
        }
        let r = w::row(&format!("{}. {}", i + 1, system::layout_name(&l.code)), &hint);
        let (c, list) = (ctx.clone(), layouts.clone());
        let up = w::icon_button("go-up-symbolic", &t("Move up"), move || {
            let mut l = list.clone();
            l.swap(i, i - 1);
            save(&c, l);
        });
        up.set_sensitive(i > 0);
        r.add_suffix(&up);
        let (c, list) = (ctx.clone(), layouts.clone());
        let rm = w::icon_button("list-remove-symbolic", &t("Remove"), move || {
            let mut l = list.clone();
            l.remove(i);
            save(&c, l);
        });
        rm.set_sensitive(layouts.len() > 1);
        r.add_suffix(&rm);
        g.add(&r);
    }
    let names: Vec<String> = KNOWN_LAYOUTS.iter().map(|(c, n)| format!("{n} ({c})")).collect();
    let (c, list) = (ctx.clone(), layouts.clone());
    g.add(&w::combo_row(&t("Add a layout"), "", &names, None, move |i| {
        let code = KNOWN_LAYOUTS[i].0.to_owned();
        if list.iter().any(|l| l.code == code) {
            return;
        }
        let mut l = list.clone();
        l.push(Layout { code, variant: String::new() });
        save(&c, l);
    }));
    let values = ["grp:alts_toggle", "grp:alt_shift_toggle", "grp:ctrl_shift_toggle", "grp:win_space_toggle", "grp:caps_toggle", "grp:rctrl_toggle", ""];
    let labels = vec![
        t("Left Alt + Right Alt"),
        "Alt + Shift".to_owned(),
        "Ctrl + Shift".to_owned(),
        t("Super + Space"),
        "Caps Lock".to_owned(),
        t("Right Ctrl"),
        t("None"),
    ];
    let current = system::layout_switch(&ctx.backend.borrow());
    let c = ctx.clone();
    g.add(&w::combo_row(&t("Switch layouts with"), "", &labels, values.iter().position(|v| *v == current), move |i| {
        let r = system::set_layout_switch(&mut c.backend.borrow_mut(), values[i]);
        c.notify(&r);
    }));

    let g = w::group(&p, &t("Keyboard"));
    w::option_slider(ctx, &g, &t("Delay before repeat"), "input:repeat_delay", "", Slider { min: 150.0, max: 1000.0, step: 10.0, digits: 0, suffix: " ms" });
    w::option_slider(ctx, &g, &t("Repeat rate"), "input:repeat_rate", "", Slider { min: 10.0, max: 100.0, step: 1.0, digits: 0, suffix: " /s" });
    w::option_switch(ctx, &g, &t("Num Lock on at startup"), "input:numlock_by_default", "", None);
    w::option_choice(ctx, &g, &t("Caps Lock key"), "input:kb_options", &t("What the Caps Lock key does. Replaces other keyboard options except the layout switch."), &caps_choices(ctx));

    let g = w::group(&p, &t("Mouse"));
    w::option_slider(ctx, &g, &t("Sensitivity"), "input:sensitivity", "", Slider::range(-1.0, 1.0, 0.05, 2));
    w::option_choice(ctx, &g, &t("Acceleration"), "input:accel_profile", "", &[(json!("adaptive"), t("Adaptive")), (json!("flat"), t("None (flat)"))]);
    w::option_switch(ctx, &g, &t("Natural scrolling"), "input:natural_scroll", &t("Content follows your fingers, like on a phone."), None);
    w::option_switch(ctx, &g, &t("Left-handed mouse"), "input:left_handed", "", None);

    let g = w::group(&p, &t("Touchpad"));
    w::option_switch(ctx, &g, &t("Natural scrolling"), "input:touchpad:natural_scroll", "", None);
    w::option_switch(ctx, &g, &t("Tap to click"), "input:touchpad:tap_to_click", "", None);
    w::option_switch(ctx, &g, &t("Two-finger right click"), "input:touchpad:clickfinger_behavior", "", None);
    w::option_switch(ctx, &g, &t("Disable while typing"), "input:touchpad:disable_while_typing", "", None);
    w::option_slider(ctx, &g, &t("Scroll speed"), "input:touchpad:scroll_factor", "", Slider::range(0.1, 2.0, 0.05, 2));
    let c = ctx.clone();
    g.add(&w::button_row(&t("Touchpad"), "", &t("Turn on / off"), move || c.run_then(|| system::omarchy_toggle("touchpad"), |_| {})));

    let pointers = ctx.backend.borrow().pointers();
    if pointers.iter().any(|p| p.touchpad) {
        gestures(ctx, &w::group(&p, &t("Gestures")));
    }
    if !pointers.is_empty() {
        devices(ctx, &w::group(&p, &t("Devices")), &pointers);
    }
    p.upcast()
}

fn gesture_title(fingers: u8, direction: &str) -> String {
    match (fingers, direction) {
        (3, "left") => t("Three fingers left"),
        (3, "right") => t("Three fingers right"),
        (3, "up") => t("Three fingers up"),
        (3, "down") => t("Three fingers down"),
        (4, "left") => t("Four fingers left"),
        (4, "right") => t("Four fingers right"),
        (4, "down") => t("Four fingers down"),
        _ => format!("{fingers} {direction}"),
    }
}

fn gestures(ctx: &Rc<Ctx>, g: &adw::PreferencesGroup) {
    g.set_description(Some(&t("What swiping on the touchpad does. Omarchy's own gestures are the default.")));
    let overrides = ctx.backend.borrow().gesture_overrides();
    let labels: Vec<String> = devices::ACTIONS.iter().map(|a| devices::action_title(a)).collect();
    for (fingers, direction, default) in devices::GESTURES {
        let current = overrides.get(&devices::gesture_key(*fingers, direction)).and_then(|v| v.as_str()).unwrap_or(default);
        let subtitle = if current == *default { String::new() } else { crate::i18n::tf("By default: %1", &[&devices::action_title(default)]) };
        let (c, f, d) = (ctx.clone(), *fingers, *direction);
        g.add(&w::combo_row(&gesture_title(*fingers, direction), &subtitle, &labels, devices::ACTIONS.iter().position(|a| *a == current), move |i| {
            let r = c.backend.borrow_mut().set_gesture(f, d, devices::ACTIONS[i]);
            c.notify(&r);
            let c2 = c.clone();
            glib::idle_add_local_once(move || c2.reload());
        }));
    }
}

/// A choice that can follow the general setting: index 0 is "as for all".
fn device_choice(ctx: &Rc<Ctx>, name: &str, key: &'static str, title: &str, current: Option<&serde_json::Value>, values: Vec<(serde_json::Value, String)>) -> adw::ComboRow {
    let mut labels = vec![t("As for all devices")];
    labels.extend(values.iter().map(|v| v.1.clone()));
    let sel = current.and_then(|c| values.iter().position(|v| v.0 == *c)).map(|i| i + 1).unwrap_or(0);
    let (c, n) = (ctx.clone(), name.to_owned());
    w::combo_row(title, "", &labels, Some(sel), move |i| {
        let v = if i == 0 { None } else { values.get(i - 1).map(|v| v.0.clone()) };
        let r = c.backend.borrow_mut().set_device(&n, key, v);
        c.notify(&r);
    })
}

fn devices(ctx: &Rc<Ctx>, g: &adw::PreferencesGroup, pointers: &[devices::Pointer]) {
    g.set_description(Some(&t("Settings for one mouse or touchpad. Anything left as for all devices follows the settings above.")));
    let settings = ctx.backend.borrow().device_settings();
    for p in pointers {
        let own = settings.get(&p.name);
        let e = adw::ExpanderRow::builder().title(glib::markup_escape_text(&p.name)).subtitle(if p.touchpad { t("Touchpad") } else { t("Mouse") }).build();
        if own.is_some() {
            e.add_suffix(&w::status(true, &t("Own settings"), ""));
        }
        let get = |k: &str| own.and_then(|o| o.get(k));
        let sens: Vec<(serde_json::Value, String)> = [-1.0, -0.75, -0.5, -0.25, 0.0, 0.25, 0.5, 0.75, 1.0]
            .iter()
            .map(|v: &f64| (json!(v), if *v > 0.0 { format!("+{v:.2}") } else { format!("{v:.2}") }))
            .collect();
        e.add_row(&device_choice(ctx, &p.name, "sensitivity", &t("Sensitivity"), get("sensitivity"), sens));
        e.add_row(&device_choice(
            ctx,
            &p.name,
            "accel_profile",
            &t("Acceleration"),
            get("accel_profile"),
            vec![(json!("adaptive"), t("Adaptive")), (json!("flat"), t("None (flat)"))],
        ));
        let on_off = || vec![(json!(true), t("On")), (json!(false), t("Off"))];
        e.add_row(&device_choice(ctx, &p.name, "natural_scroll", &t("Natural scrolling"), get("natural_scroll"), on_off()));
        if !p.touchpad {
            e.add_row(&device_choice(ctx, &p.name, "left_handed", &t("Left-handed mouse"), get("left_handed"), on_off()));
        }
        g.add(&e);
    }
}

/// Caps Lock choices keep whatever layout-switch option is set.
fn caps_choices(ctx: &Rc<Ctx>) -> Vec<(serde_json::Value, String)> {
    let grp = system::layout_switch(&ctx.backend.borrow());
    let with = |opt: &str| {
        let parts: Vec<&str> = [opt, grp.as_str()].into_iter().filter(|s| !s.is_empty()).collect();
        json!(parts.join(","))
    };
    vec![
        (with(""), t("Caps Lock")),
        (with("caps:escape"), t("Escape")),
        (with("caps:ctrl_modifier"), "Ctrl".to_owned()),
        (with("caps:backspace"), "Backspace".to_owned()),
        (with("caps:none"), t("Nothing")),
    ]
}
