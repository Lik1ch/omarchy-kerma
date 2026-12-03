//! Power and battery: power profile and idle, the battery and its charge
//! limit, what closing the lid does, and hibernation.

use std::rc::Rc;

use adw::prelude::*;

use crate::i18n::{t, tf};
use crate::power::{self, Battery, Hibernation, Lid, LID_ACTIONS};
use crate::system;
use crate::ui::widgets as w;
use crate::ui::Ctx;

struct Data {
    profiles: Vec<system::PowerProfile>,
    screensaver: Option<i64>,
    lock: Option<i64>,
    battery: Battery,
    laptop: bool,
    lid: Lid,
    hibernation: Hibernation,
}

pub fn build(ctx: &Rc<Ctx>) -> gtk::Widget {
    w::async_page(
        ctx,
        || Data {
            profiles: system::power_profiles(),
            screensaver: system::idle_setting("screensaver"),
            lock: system::idle_setting("lock"),
            battery: power::battery(),
            laptop: crate::proc::run("omarchy-hw-laptop", &[]).ok || std::path::Path::new("/proc/acpi/button/lid").exists(),
            lid: power::lid(),
            hibernation: power::hibernation(),
        },
        page,
    )
}

fn idle_choices() -> Vec<(i64, String)> {
    vec![
        (60, t("1 min")),
        (120, t("2 min")),
        (300, t("5 min")),
        (600, t("10 min")),
        (900, t("15 min")),
        (1800, t("30 min")),
        (3600, t("1 hour")),
        (0, t("Never")),
    ]
}

fn state_text(state: &str) -> String {
    match state {
        "charging" => t("Charging"),
        "discharging" => t("On battery"),
        "fully-charged" => t("Fully charged"),
        "pending-charge" => t("Plugged in, not charging"),
        "empty" => t("Empty"),
        other => other.to_owned(),
    }
}

fn lid_text(action: &str) -> String {
    match action {
        "suspend" => t("Sleep"),
        "hibernate" => t("Hibernate"),
        "ignore" => t("Only lock the screen"),
        "poweroff" => t("Shut down"),
        other => other.to_owned(),
    }
}

fn page(ctx: &Rc<Ctx>, d: Data) -> gtk::Widget {
    let p = w::page("", "");

    if d.battery.present {
        battery(ctx, &w::group(&p, &t("Battery")), &d.battery);
    }

    let g = w::group(&p, &t("Power"));
    let titles: Vec<String> = d.profiles.iter().map(|p| p.title.clone()).collect();
    let names: Vec<String> = d.profiles.iter().map(|p| p.name.clone()).collect();
    let c = ctx.clone();
    g.add(&w::combo_row(&t("Power profile"), "", &titles, d.profiles.iter().position(|p| p.active), move |i| {
        let n = names[i].clone();
        c.run_then(move || system::set_power_profile(&n), |_| {});
    }));
    for (key, title, current) in [("screensaver", t("Screensaver after"), d.screensaver), ("lock", t("Lock after"), d.lock)] {
        let choices = idle_choices();
        let labels: Vec<String> = choices.iter().map(|c| c.1.clone()).collect();
        let c = ctx.clone();
        g.add(&w::combo_row(&title, "", &labels, choices.iter().position(|x| Some(x.0) == current), move |i| {
            let r = system::set_idle_setting(key, choices[i].0);
            c.notify(&r);
        }));
    }
    let c = ctx.clone();
    g.add(&w::button_row(&t("Stay awake"), &t("Keep the screen on for now."), &t("Toggle"), move || {
        c.run_then(|| system::omarchy_toggle("idle"), |_| {})
    }));

    if d.laptop {
        lid(ctx, &w::group(&p, &t("Closing the lid")), &d.lid, d.hibernation == Hibernation::Ready);
    }
    hibernation(ctx, &w::group(&p, &t("Hibernation")), &d.hibernation);
    p.upcast()
}

fn battery(ctx: &Rc<Ctx>, g: &adw::PreferencesGroup, b: &Battery) {
    let mut now = vec![b.percentage.clone(), state_text(&b.state)];
    if !b.time.is_empty() {
        now.push(b.time.clone());
    }
    let r = w::row(&t("Charge"), &now.join(" · "));
    if !b.rate.is_empty() && b.rate != "0W" {
        r.add_suffix(&w::dim(&b.rate));
    }
    g.add(&r);
    if !b.health.is_empty() {
        let detail = if b.size.is_empty() { String::new() } else { tf("Holds %1 now", &[&b.size]) };
        let r = w::row(&t("Health"), &detail);
        r.add_suffix(&w::dim(&b.health));
        g.add(&r);
    }
    if !b.cycles.is_empty() && b.cycles != "0" {
        let r = w::row(&t("Charge cycles"), "");
        r.add_suffix(&w::dim(&b.cycles));
        g.add(&r);
    }
    if !b.limit_supported {
        return;
    }
    let limited = match b.limit_end {
        Some(end) => tf("Stop at %1%", &[&end.to_string()]),
        None => t("Limited"),
    };
    let choices = [("on", limited), ("once", t("Full once, then limited")), ("off", t("Always full"))];
    let labels: Vec<String> = choices.iter().map(|c| c.1.clone()).collect();
    let current = choices.iter().position(|c| c.0 == b.limit_state);
    let hint = if b.limit_mode == "firmware" {
        t("The laptop keeps the battery partly charged (its own limit, often 60–80%). A battery that is not kept full lasts longer.")
    } else {
        t("A battery that is not kept full lasts longer.")
    };
    let c = ctx.clone();
    let modes: Vec<&'static str> = choices.iter().map(|c| c.0).collect();
    g.add(&w::combo_row(&t("Charge limit"), &hint, &labels, current, move |i| {
        let m = modes[i];
        c.run(move || power::set_charge_limit(m));
    }));
}

fn lid(ctx: &Rc<Ctx>, g: &adw::PreferencesGroup, l: &Lid, can_hibernate: bool) {
    g.set_description(Some(&t("With an external display connected, closing the lid keeps working on that display.")));
    let actions: Vec<&str> = LID_ACTIONS.iter().copied().filter(|a| *a != "hibernate" || can_hibernate).collect();
    let current = l.clone();
    for battery_side in [true, false] {
        let mut list = actions.clone();
        let value = if battery_side { &l.on_battery } else { &l.on_power };
        // Something set by hand that is not on the list still shows.
        if !list.contains(&value.as_str()) {
            list.push(value.as_str());
        }
        let labels: Vec<String> = list.iter().map(|a| lid_text(a)).collect();
        let names: Vec<String> = list.iter().map(|a| a.to_string()).collect();
        let title = if battery_side { t("On battery") } else { t("Plugged in") };
        let (c, cur) = (ctx.clone(), current.clone());
        g.add(&w::combo_row(&title, "", &labels, names.iter().position(|a| a == value), move |i| {
            let mut next = cur.clone();
            if battery_side {
                next.on_battery = names[i].clone();
            } else {
                next.on_power = names[i].clone();
            }
            if next == cur {
                return;
            }
            c.run(move || power::set_lid(&next));
        }));
    }
}

fn hibernation(ctx: &Rc<Ctx>, g: &adw::PreferencesGroup, h: &Hibernation) {
    g.set_description(Some(&t("Hibernation saves everything to the disk and turns the computer off; it starts again where you left off.")));
    match h {
        Hibernation::Ready => {
            let c = ctx.clone();
            let r = w::button_row(&t("Hibernation is set up"), "", &t("Remove"), move || {
                let r = crate::security::run_in_terminal("hibernation-remove");
                c.notify(&r);
            });
            r.add_prefix(&w::status(true, &t("On"), &t("Off")));
            g.add(&r);
        }
        Hibernation::NotSetUp => {
            let c = ctx.clone();
            g.add(&w::button_row(&t("Hibernation is not set up"), &t("Opens a terminal that sets up a swap file and the boot settings."), &t("Set up"), move || {
                let r = crate::security::run_in_terminal("hibernation-setup");
                c.notify(&r);
            }));
        }
        Hibernation::Blocked => g.add(&w::row(
            &t("Not available"),
            &t("The kernel does not allow hibernation here, usually because of Secure Boot lockdown."),
        )),
        Hibernation::Disabled => g.add(&w::row(&t("Not available"), &t("Omarchy has turned off sleep on this machine."))),
    }
}
