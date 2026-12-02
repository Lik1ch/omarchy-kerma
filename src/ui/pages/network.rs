//! Network: Wi-Fi on or off, networks in range, saved networks, and wired
//! and VPN connections where NetworkManager runs.

use std::rc::Rc;

use adw::prelude::*;

use crate::i18n::{t, tf};
use crate::network::{self, Manager, State, WifiNetwork};
use crate::ui::widgets as w;
use crate::ui::Ctx;

pub fn build(ctx: &Rc<Ctx>) -> gtk::Widget {
    w::async_page(ctx, || network::state(false), page)
}

fn signal_icon(percent: u8) -> &'static str {
    match percent {
        0..=24 => "network-wireless-signal-weak-symbolic",
        25..=49 => "network-wireless-signal-ok-symbolic",
        50..=74 => "network-wireless-signal-good-symbolic",
        _ => "network-wireless-signal-excellent-symbolic",
    }
}

fn page(ctx: &Rc<Ctx>, st: State) -> gtk::Widget {
    let manager_name = match st.manager {
        Manager::Iwd => "iwd",
        Manager::NetworkManager => "NetworkManager",
        Manager::None => "",
    };
    let p = w::page("", &if manager_name.is_empty() { String::new() } else { tf("Managed by %1.", &[manager_name]) });
    if let Some(e) = &st.error {
        let g = w::group(&p, "");
        g.add(&w::row(e, ""));
        if st.manager == Manager::None {
            return p.upcast();
        }
    }

    let g = w::group(&p, "Wi-Fi");
    let (c, m) = (ctx.clone(), st.manager);
    g.add(&w::switch_row("Wi-Fi", &st.device, st.wifi_enabled, move |on| c.run(move || network::set_wifi(m, on))));
    if !st.connected_ssid.is_empty() {
        let r = w::row(&st.connected_ssid, &if st.address.is_empty() { t("Connected") } else { tf("Connected · %1", &[&st.address]) });
        r.add_prefix(&gtk::Image::from_icon_name("network-wireless-connected-symbolic"));
        let (c, dev) = (ctx.clone(), st.device.clone());
        r.add_suffix(&w::button(&t("Disconnect"), move || {
            let d = dev.clone();
            c.run(move || network::disconnect(m, &d));
        }));
        g.add(&r);
    }

    if st.wifi_enabled {
        let g = w::group(&p, &t("Networks in range"));
        let c = ctx.clone();
        let scan = w::button(&t("Search again"), move || {
            let c2 = c.clone();
            c.bg(|| network::state(true), move |_| c2.reload());
        });
        scan.add_css_class("flat");
        g.set_header_suffix(Some(&scan));
        let visible: Vec<&WifiNetwork> = st.networks.iter().filter(|n| !n.connected && !n.ssid.is_empty()).collect();
        if visible.is_empty() {
            g.add(&w::row(&t("No other networks found"), ""));
        }
        for n in visible {
            let mut hint = format!("{}%", n.signal);
            if n.known {
                hint.push_str(&format!(" · {}", t("Saved")));
            }
            if n.security != "open" {
                hint.push_str(" · 🔒");
            }
            let r = w::row(&n.ssid, &hint);
            r.add_prefix(&gtk::Image::from_icon_name(signal_icon(n.signal)));
            let (c, net) = (ctx.clone(), n.clone());
            r.add_suffix(&w::button(&t("Connect"), move || {
                if net.security == "8021x" {
                    c.toast(&t("Enterprise networks (802.1X) need a config file; set them up in a terminal."), true);
                } else if net.needs_password() {
                    password_dialog(&c, m, net.clone());
                } else {
                    let n2 = net.clone();
                    c.run(move || network::connect(m, &n2, None));
                }
            }));
            g.add(&r);
        }
    }

    if !st.known.is_empty() {
        let g = w::group(&p, &t("Saved networks"));
        for k in &st.known {
            let r = adw::ExpanderRow::builder().title(glib_escape(&k.name)).build();
            let (c, kk) = (ctx.clone(), k.clone());
            r.add_row(&w::switch_row(&t("Connect automatically"), "", k.auto_connect, move |on| {
                let k2 = kk.clone();
                c.run_then(move || network::set_auto_connect(m, &k2, on), |_| {});
            }));
            let (c, kk) = (ctx.clone(), k.clone());
            r.add_row(&w::button_row(&t("Forget"), &t("The password is deleted too."), &t("Forget"), move || {
                let (c2, k2) = (c.clone(), kk.clone());
                w::confirm(&c, &tf("Forget “%1”?", &[&kk.name]), "", &t("Forget"), true, move || {
                    let k3 = k2.clone();
                    c2.run(move || network::forget(m, &k3));
                });
            }));
            g.add(&r);
        }
    }

    if !st.others.is_empty() {
        let g = w::group(&p, &t("Wired and VPN"));
        for o in &st.others {
            let kind = match o.kind.as_str() {
                "ethernet" => t("Wired"),
                "wireguard" => "WireGuard".into(),
                _ => "VPN".into(),
            };
            let oc = o.clone();
            let c = ctx.clone();
            g.add(&w::switch_row(&o.name, &kind, o.active, move |on| {
                let o2 = oc.clone();
                c.run(move || network::set_other_active(&o2, on));
            }));
        }
    }
    p.upcast()
}

fn glib_escape(s: &str) -> String {
    gtk::glib::markup_escape_text(s).to_string()
}

fn password_dialog(ctx: &Rc<Ctx>, m: Manager, net: WifiNetwork) {
    let d = adw::AlertDialog::new(Some(&net.ssid), Some(&t("Enter the network password.")));
    let entry = adw::PasswordEntryRow::builder().title(t("Password")).build();
    let list = gtk::ListBox::new();
    list.add_css_class("boxed-list");
    list.set_selection_mode(gtk::SelectionMode::None);
    list.append(&entry);
    d.set_extra_child(Some(&list));
    d.add_response("cancel", &t("Cancel"));
    d.add_response("connect", &t("Connect"));
    d.set_response_appearance("connect", adw::ResponseAppearance::Suggested);
    d.set_response_enabled("connect", false);
    d.set_default_response(Some("connect"));
    let dd = d.clone();
    // WPA passphrases are 8 to 63 characters.
    entry.connect_changed(move |e| dd.set_response_enabled("connect", (8..=63).contains(&e.text().chars().count())));
    // Enter connects once the password is long enough.
    entry.set_activates_default(true);
    let c = ctx.clone();
    d.connect_response(None, move |_, r| {
        if r == "connect" {
            let pass = entry.text().to_string();
            let n = net.clone();
            c.run(move || network::connect(m, &n, Some(pass)));
        }
    });
    d.present(Some(&ctx.window));
}
