//! Network: Wi-Fi on or off, networks in range, saved networks, and wired
//! and VPN connections where NetworkManager runs.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use gtk::glib;

use crate::i18n::{t, tf};
use crate::network::{self, Direct, Manager, Peer, State, WifiNetwork};
use crate::ui::widgets as w;
use crate::ui::Ctx;

pub fn build(ctx: &Rc<Ctx>) -> gtk::Widget {
    w::async_page(ctx, || (network::state(false), network::direct_state()), |c, (st, direct)| page(c, st, direct))
}

fn signal_icon(percent: u8) -> &'static str {
    match percent {
        0..=24 => "network-wireless-signal-weak-symbolic",
        25..=49 => "network-wireless-signal-ok-symbolic",
        50..=74 => "network-wireless-signal-good-symbolic",
        _ => "network-wireless-signal-excellent-symbolic",
    }
}

fn page(ctx: &Rc<Ctx>, st: State, direct: Option<Direct>) -> gtk::Widget {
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

    direct_group(ctx, &p, st.manager, direct);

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

fn category_name(c: &str) -> String {
    match c {
        "telephone" => t("Phone"),
        "computer" => t("Computer"),
        "display" => t("Display or TV"),
        "printer-scanner" => t("Printer or scanner"),
        "camera" => t("Camera"),
        "audio-device" => t("Audio device"),
        "multimedia-device" => t("Media player"),
        "gaming-device" => t("Game console"),
        "input-device" => t("Input device"),
        "storage" => t("Storage"),
        _ => t("Device"),
    }
}

/// Wi-Fi Direct: a connection straight to a phone, TV or another computer,
/// without a router. With iwd or NetworkManager.
fn direct_group(ctx: &Rc<Ctx>, p: &adw::PreferencesPage, manager: Manager, direct: Option<Direct>) {
    let g = w::group(p, "Wi-Fi Direct");
    g.set_description(Some(&t("Connect straight to a phone, TV or another computer, without a router.")));
    let Some(d) = direct else {
        g.add(&w::row(
            &if manager == Manager::None {
                t("Wi-Fi Direct works with iwd, Omarchy's Wi-Fi service.")
            } else {
                t("This Wi-Fi adapter doesn't support Wi-Fi Direct.")
            },
            "",
        ));
        return;
    };
    let (c, dev) = (ctx.clone(), d.path.clone());
    let switch = w::switch_row("Wi-Fi Direct", "", d.enabled, move |on| {
        let dev = dev.clone();
        c.run(move || network::set_direct_enabled(&dev, on));
    });
    // NetworkManager keeps Wi-Fi Direct on whenever Wi-Fi is on.
    switch.set_sensitive(!d.nm);
    g.add(&switch);
    if !d.enabled {
        return;
    }
    if d.nm {
        g.add(&w::row(&t("Name other devices see"), &d.name));
    } else {
        let name = adw::EntryRow::builder().title(t("Name other devices see")).text(&d.name).show_apply_button(true).build();
        let (c, dev) = (ctx.clone(), d.path.clone());
        name.connect_apply(move |e| {
            let (dev, n) = (dev.clone(), e.text().to_string());
            c.run_then(move || network::set_direct_name(&dev, &n), |_| {});
        });
        g.add(&name);
    }

    let peers = gtk::ListBox::new();
    peers.add_css_class("boxed-list");
    peers.set_selection_mode(gtk::SelectionMode::None);
    peers.set_margin_top(12);
    g.add(&peers);
    fill_peers(ctx, &peers, &d.peers, false);

    // Searching runs until it is stopped, the page is left, or a minute passes;
    // the list refreshes every two seconds meanwhile.
    let stop = Arc::new(AtomicBool::new(true));
    let search = gtk::Button::with_label(&t("Search"));
    search.add_css_class("flat");
    g.set_header_suffix(Some(&search));
    let timer: Rc<Cell<Option<glib::SourceId>>> = Rc::new(Cell::new(None));
    let (c, dev, st, tm, pl) = (ctx.clone(), d.path.clone(), stop.clone(), timer.clone(), peers.clone());
    search.connect_clicked(move |b| {
        if !st.load(Ordering::Relaxed) {
            st.store(true, Ordering::Relaxed);
            return;
        }
        st.store(false, Ordering::Relaxed);
        b.set_label(&t("Stop"));
        let (dev2, st2, b2, tm2) = (dev.clone(), st.clone(), b.clone(), tm.clone());
        c.bg(
            move || network::direct_discover(&dev2, 60, st2),
            {
                let c = c.clone();
                let st3 = st.clone();
                move |r: crate::backend::Res| {
                    st3.store(true, Ordering::Relaxed);
                    b2.set_label(&t("Search"));
                    if let Some(id) = tm2.take() {
                        id.remove();
                    }
                    if r.is_err() {
                        c.notify(&r);
                    }
                }
            },
        );
        let (c2, pl2) = (c.clone(), pl.clone());
        tm.set(Some(glib::timeout_add_local(Duration::from_secs(2), move || {
            let (c3, pl3) = (c2.clone(), pl2.clone());
            c2.bg(network::direct_state, move |d| {
                if let Some(d) = d {
                    fill_peers(&c3, &pl3, &d.peers, true);
                }
            });
            glib::ControlFlow::Continue
        })));
    });
    ctx.on_leave(move || {
        stop.store(true, Ordering::Relaxed);
        if let Some(id) = timer.take() {
            id.remove();
        }
    });
}

fn fill_peers(ctx: &Rc<Ctx>, list: &gtk::ListBox, peers: &[Peer], searching: bool) {
    list.remove_all();
    if peers.is_empty() {
        list.append(&w::row(
            &if searching { t("Looking for devices…") } else { t("No devices found") },
            &t("On the phone, open Wi-Fi Direct in the Wi-Fi settings."),
        ));
        return;
    }
    for peer in peers {
        let mut sub = category_name(&peer.category);
        if peer.connected {
            sub = if peer.address.is_empty() { format!("{sub} · {}", t("Connected")) } else { format!("{sub} · {}", tf("Connected · %1", &[&peer.address])) };
        }
        let r = w::row(if peer.name.is_empty() { &peer.path } else { &peer.name }, &sub);
        r.add_prefix(&gtk::Image::from_icon_name(if peer.category == "telephone" { "phone-symbolic" } else { "network-wireless-symbolic" }));
        if peer.connected {
            let (c, pr) = (ctx.clone(), peer.clone());
            r.add_suffix(&w::button(&t("Disconnect"), move || {
                let pr = pr.clone();
                c.run(move || network::direct_disconnect(&pr));
            }));
        } else {
            // NetworkManager connects with the push button only.
            if !network::is_nm(&peer.path) {
                let (c, pr) = (ctx.clone(), peer.clone());
                r.add_suffix(&w::icon_button("input-dialpad-symbolic", &t("Connect with a PIN"), move || pin_dialog(&c, pr.clone())));
            }
            let (c, pr) = (ctx.clone(), peer.clone());
            let b = w::button(&t("Connect"), move || {
                let pr = pr.clone();
                c.toast(&t("Accept the connection on the other device"), false);
                c.run(move || network::direct_connect(&pr, None));
            });
            b.add_css_class("suggested-action");
            r.add_suffix(&b);
        }
        list.append(&r);
    }
}

fn pin_dialog(ctx: &Rc<Ctx>, peer: Peer) {
    let d = adw::AlertDialog::new(Some(&peer.name), Some(&t("Enter the PIN the other device shows.")));
    let entry = adw::EntryRow::builder().title("PIN").input_purpose(gtk::InputPurpose::Digits).activates_default(true).build();
    let list = gtk::ListBox::new();
    list.add_css_class("boxed-list");
    list.set_selection_mode(gtk::SelectionMode::None);
    list.append(&entry);
    d.set_extra_child(Some(&list));
    d.add_response("cancel", &t("Cancel"));
    d.add_response("connect", &t("Connect"));
    d.set_response_appearance("connect", adw::ResponseAppearance::Suggested);
    d.set_default_response(Some("connect"));
    let c = ctx.clone();
    d.connect_response(None, move |_, r| {
        if r == "connect" {
            let (pin, pr) = (entry.text().to_string(), peer.clone());
            c.run(move || network::direct_connect(&pr, Some(&pin)));
        }
    });
    d.present(Some(&ctx.window));
}
