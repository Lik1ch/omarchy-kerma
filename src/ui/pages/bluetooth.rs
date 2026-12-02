//! Bluetooth: the adapter, paired devices and finding new ones.

use std::rc::Rc;

use adw::prelude::*;

use crate::bluetooth::{self, Device, State};
use crate::i18n::{t, tf};
use crate::ui::widgets as w;
use crate::ui::Ctx;

pub fn build(ctx: &Rc<Ctx>) -> gtk::Widget {
    w::async_page(ctx, bluetooth::state, page)
}

fn page(ctx: &Rc<Ctx>, st: State) -> gtk::Widget {
    let p = w::page("", "");
    let g = w::group(&p, "Bluetooth");
    if !st.adapter {
        g.add(&w::row(&t("No Bluetooth adapter found"), &t("Check that the bluetooth service is running.")));
        return p.upcast();
    }
    let c = ctx.clone();
    g.add(&w::switch_row("Bluetooth", "", st.powered, move |on| c.run(move || bluetooth::set_powered(on))));
    if !st.powered {
        return p.upcast();
    }

    let paired: Vec<&Device> = st.devices.iter().filter(|d| d.paired).collect();
    let others: Vec<&Device> = st.devices.iter().filter(|d| !d.paired).collect();

    let g = w::group(&p, &t("My devices"));
    if paired.is_empty() {
        g.add(&w::row(&t("No paired devices yet"), ""));
    }
    for d in paired {
        let mut hint = if d.connected { t("Connected") } else { t("Not connected") };
        if let Some(b) = d.battery {
            hint.push_str(&format!(" · {}", tf("battery %1%", &[&b.to_string()])));
        }
        let r = adw::ExpanderRow::builder().title(gtk::glib::markup_escape_text(&d.name)).subtitle(gtk::glib::markup_escape_text(&hint)).build();
        r.add_prefix(&gtk::Image::from_icon_name(bluetooth::icon_name(&d.icon)));
        let (c, dev) = (ctx.clone(), d.clone());
        let main = w::button(&if d.connected { t("Disconnect") } else { t("Connect") }, move || {
            let d2 = dev.clone();
            if d2.connected {
                c.run(move || bluetooth::disconnect(&d2));
            } else {
                c.run(move || bluetooth::connect(&d2));
            }
        });
        r.add_suffix(&main);
        let (c, dev) = (ctx.clone(), d.clone());
        r.add_row(&w::switch_row(&t("Connect automatically"), &t("Trust the device so it reconnects by itself."), d.trusted, move |on| {
            let d2 = dev.clone();
            c.run_then(move || bluetooth::set_trusted(&d2, on), |_| {});
        }));
        let (c, dev) = (ctx.clone(), d.clone());
        r.add_row(&w::button_row(&t("Forget this device"), &d.address, &t("Remove"), move || {
            let (c2, d2) = (c.clone(), dev.clone());
            w::confirm(&c, &tf("Forget “%1”?", &[&dev.name]), &t("To use it again, it has to be paired again."), &t("Remove"), true, move || {
                let d3 = d2.clone();
                c2.run(move || bluetooth::remove(&d3));
            });
        }));
        g.add(&r);
    }

    let g = w::group(&p, &t("Other devices"));
    let c = ctx.clone();
    let scan = w::button(&t("Search"), move || {
        let c2 = c.clone();
        c.toast(&t("Looking for devices for 8 seconds…"), false);
        c.bg(|| bluetooth::scan(8), move |_| c2.reload());
    });
    scan.add_css_class("flat");
    g.set_header_suffix(Some(&scan));
    g.set_description(Some(&t("Put the device in pairing mode, then search.")));
    for d in others {
        // Unnamed devices nearby (shown by address) are mostly noise.
        if d.name == d.address {
            continue;
        }
        let r = w::row(&d.name, &d.address);
        r.add_prefix(&gtk::Image::from_icon_name(bluetooth::icon_name(&d.icon)));
        let (c, dev) = (ctx.clone(), d.clone());
        let b = w::button(&t("Pair"), move || {
            let d2 = dev.clone();
            c.run(move || bluetooth::pair(&d2));
        });
        r.add_suffix(&b);
        g.add(&r);
    }
    p.upcast()
}
