//! Drives and printers: mount, unmount and safely remove drives; the
//! printers CUPS knows about.

use std::rc::Rc;

use adw::prelude::*;

use crate::i18n::{t, tf};
use crate::storage::{self, Printer, Volume};
use crate::ui::widgets as w;
use crate::ui::Ctx;

struct Data {
    volumes: Vec<Volume>,
    cups: bool,
    printers: Vec<Printer>,
    default: String,
}

pub fn build(ctx: &Rc<Ctx>) -> gtk::Widget {
    w::async_page(
        ctx,
        || {
            let cups = storage::cups_running();
            let (printers, default) = if cups { storage::printers() } else { (Vec::new(), String::new()) };
            Data { volumes: storage::volumes(), cups, printers, default }
        },
        page,
    )
}

fn page(ctx: &Rc<Ctx>, d: Data) -> gtk::Widget {
    let p = w::page("", "");
    drives(ctx, &p, &d.volumes);
    printers(ctx, &p, &d);
    p.upcast()
}

fn drives(ctx: &Rc<Ctx>, p: &adw::PreferencesPage, volumes: &[Volume]) {
    let g = w::group(p, &t("Drives"));
    g.set_description(Some(&t("Flash drives and other disks. Removable drives are mounted by themselves when plugged in; remove them safely here before unplugging.")));
    if volumes.is_empty() {
        g.add(&w::row(&t("No other drives"), &t("Plug in a flash drive or disk and refresh the page.")));
        return;
    }
    let mut ejected: Vec<String> = Vec::new();
    for v in volumes {
        let name = if !v.label.is_empty() { v.label.clone() } else if !v.disk.is_empty() { v.disk.clone() } else { v.path.clone() };
        let mut details = vec![storage::human_size(v.size), v.fstype.clone()];
        if !v.disk.is_empty() && v.disk != name {
            details.push(v.disk.clone());
        }
        details.push(if v.mountpoint.is_empty() { t("not mounted") } else { v.mountpoint.clone() });
        let r = w::row(&name, &details.join(" · "));
        r.add_prefix(&gtk::Image::from_icon_name(if v.removable { "drive-removable-media-symbolic" } else { "drive-harddisk-symbolic" }));
        let path = v.path.clone();
        if v.locked() {
            let c = ctx.clone();
            r.add_suffix(&w::button(&t("Unlock…"), move || {
                let r = storage::unlock(&path);
                c.notify(&r);
            }));
        } else if v.mountpoint.is_empty() {
            let c = ctx.clone();
            r.add_suffix(&w::button(&t("Mount"), move || {
                let p2 = path.clone();
                c.run_then(move || storage::mount(&p2), |_| {});
            }));
        } else {
            let mp = std::path::PathBuf::from(&v.mountpoint);
            r.add_suffix(&w::icon_button("folder-open-symbolic", &t("Open"), move || crate::system::open_path(&mp)));
            if !v.removable {
                let c = ctx.clone();
                r.add_suffix(&w::button(&t("Unmount"), move || {
                    let p2 = path.clone();
                    c.run_then(move || storage::unmount(&p2), |_| {});
                }));
            }
        }
        // One "remove safely" per removable disk, on its first volume.
        if v.removable && !ejected.contains(&v.disk_path) {
            ejected.push(v.disk_path.clone());
            let (c, all, disk) = (ctx.clone(), volumes.to_vec(), v.disk_path.clone());
            let b = w::icon_button("media-eject-symbolic", &t("Remove safely"), move || {
                let (all, disk) = (all.clone(), disk.clone());
                c.run_then(move || storage::eject(&all, &disk), |_| {});
            });
            r.add_suffix(&b);
        }
        g.add(&r);
    }
}

fn printers(ctx: &Rc<Ctx>, p: &adw::PreferencesPage, d: &Data) {
    let g = w::group(p, &t("Printers"));
    if !d.cups {
        g.add(&w::row(&t("The printing service is off"), &t("Install and start CUPS to use printers.")));
        return;
    }
    let c = ctx.clone();
    g.set_header_suffix(Some(&w::button(&t("Add a printer…"), move || {
        let r = storage::add_printer();
        c.notify(&r);
    })));
    if d.printers.is_empty() {
        g.add(&w::row(&t("No printers yet"), &t("Network printers usually show up by themselves; others can be added here.")));
        return;
    }
    for pr in &d.printers {
        let state = if !pr.enabled { t("Paused") } else if pr.idle { t("Ready") } else { t("Printing") };
        let e = adw::ExpanderRow::builder().title(&pr.name).subtitle(&state).build();
        if pr.name == d.default {
            e.add_suffix(&w::status(true, &t("Default"), ""));
        } else {
            let (c, n) = (ctx.clone(), pr.name.clone());
            e.add_row(&w::button_row(&t("Use by default"), "", &t("Make default"), move || {
                let n = n.clone();
                c.run_then(move || storage::set_default_printer(&n), |_| {});
            }));
        }
        let (c, n) = (ctx.clone(), pr.name.clone());
        e.add_row(&w::button_row(&t("Test page"), "", &t("Print"), move || {
            let n = n.clone();
            c.run_then(move || storage::test_page(&n), |_| {});
        }));
        let (c, n) = (ctx.clone(), pr.name.clone());
        e.add_row(&w::button_row(&t("Print jobs"), "", &t("Cancel all"), move || {
            let n = n.clone();
            c.run_then(move || storage::cancel_jobs(&n), |_| {});
        }));
        let (c, n) = (ctx.clone(), pr.name.clone());
        let rm = w::button(&t("Remove"), move || {
            let (c2, n2) = (c.clone(), n.clone());
            w::confirm(&c, &tf("Remove %1?", &[&n]), &t("It can be added again later."), &t("Remove"), true, move || {
                let n3 = n2.clone();
                c2.run_then(move || storage::remove_printer(&n3), |_| {});
            });
        });
        rm.add_css_class("destructive-action");
        let r = w::row(&t("Remove the printer"), "");
        r.add_suffix(&rm);
        e.add_row(&r);
        g.add(&e);
    }
}
