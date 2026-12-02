//! Apps, like the Apps section of a phone's settings: a searchable list of
//! everything in the launcher, and a page per app with what can be managed:
//! force stop, uninstall, permissions, start at login, show in the menu,
//! default for its file types, storage, and what it is.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, glib};

use crate::apps::{self, App, DirKind, Kind};
use crate::i18n::{t, tf};
use crate::ui::widgets as w;
use crate::ui::Ctx;

pub fn build(ctx: &Rc<Ctx>) -> gtk::Widget {
    w::async_page(ctx, apps::scan, |c, list| {
        let open = c.page_state.borrow().clone();
        match open.and_then(|id| list.iter().find(|a| a.id == id).cloned()) {
            Some(app) => detail(c, app),
            None => list_page(c, list),
        }
    })
}

fn icon_for(app: &App, size: i32) -> gtk::Image {
    let image = if app.icon.starts_with('/') {
        gtk::Image::from_file(&app.icon)
    } else {
        let theme = gtk::IconTheme::for_display(&gdk::Display::default().expect("a display"));
        let name = if !app.icon.is_empty() && theme.has_icon(&app.icon) { app.icon.as_str() } else { "application-x-executable" };
        gtk::Image::from_icon_name(name)
    };
    image.set_pixel_size(size);
    image
}

fn group_of(kind: &Kind) -> usize {
    match kind {
        Kind::Package(_) | Kind::Unknown => 0,
        Kind::Flatpak(_) => 1,
        Kind::WebApp => 2,
        Kind::Terminal => 3,
        Kind::Launcher => 4,
    }
}

fn open(ctx: &Rc<Ctx>, id: &str) {
    *ctx.page_state.borrow_mut() = Some(id.to_owned());
    ctx.reload();
}

fn list_page(ctx: &Rc<Ctx>, list: Vec<App>) -> gtk::Widget {
    let outer = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let head = gtk::Box::new(gtk::Orientation::Vertical, 4);
    head.set_margin_top(12);
    head.set_margin_start(12);
    head.set_margin_end(12);
    let search = gtk::SearchEntry::new();
    search.set_placeholder_text(Some(&t("Search by name or package")));
    head.append(&search);
    let count = w::dim(&tf("%1 apps", &[&list.len().to_string()]));
    count.add_css_class("caption");
    count.set_margin_start(2);
    head.append(&count);
    outer.append(&adw::Clamp::builder().maximum_size(600).child(&head).build());

    let p = adw::PreferencesPage::new();
    p.set_vexpand(true);
    outer.append(&p);
    let titles = [t("Apps"), "Flatpak".to_owned(), t("Web apps"), t("Terminal apps"), t("Own launchers")];
    let groups: Vec<adw::PreferencesGroup> = titles.iter().map(|title| w::group(&p, title)).collect();
    let mut rows: Vec<(usize, adw::ActionRow, String)> = Vec::new();

    for app in list {
        let mut detail = app.kind_label();
        if !app.size.is_empty() {
            detail.push_str(&format!(" · {}", app.size));
        }
        if app.hidden {
            detail.push_str(&format!(" · {}", t("hidden from the menu")));
        }
        let r = w::row(&app.name, &detail);
        r.add_prefix(&icon_for(&app, 36));
        r.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        r.set_activatable(true);
        if app.hidden {
            r.set_opacity(0.6);
        }
        let (c, id) = (ctx.clone(), app.id.clone());
        r.connect_activated(move |_| open(&c, &id));
        let g = group_of(&app.kind);
        groups[g].add(&r);
        let hay = format!("{} {} {} {detail}", app.name, app.id, app.comment).to_lowercase();
        rows.push((g, r, hay));
    }

    let refilter = {
        let (groups, rows, count) = (groups.clone(), Rc::new(rows), count.clone());
        move |q: &str| {
            let q = q.trim().to_lowercase();
            let mut any = [false; 5];
            let mut shown = 0;
            for (g, r, hay) in rows.iter() {
                let v = q.is_empty() || q.split_whitespace().all(|w| hay.contains(w));
                r.set_visible(v);
                any[*g] |= v;
                shown += v as usize;
            }
            for (i, g) in groups.iter().enumerate() {
                g.set_visible(any[i]);
            }
            count.set_text(&tf("%1 apps", &[&shown.to_string()]));
        }
    };
    refilter("");
    search.connect_search_changed(move |s| refilter(&s.text()));
    let s = search.clone();
    ctx.add_page_action("find", move || {
        s.grab_focus();
    });

    // The list follows installs and removals while the page is open,
    // including those finished in a terminal.
    let monitors = Rc::new(RefCell::new(Vec::new()));
    for dir in apps::application_dirs() {
        if dir.is_dir() {
            let c = ctx.clone();
            crate::ui::watch_dir(&dir, &monitors, move || c.reload());
        }
    }
    ctx.on_leave(move || monitors.borrow_mut().clear());
    outer.upcast()
}

// ---- One app -------------------------------------------------------------------

fn detail(ctx: &Rc<Ctx>, app: App) -> gtk::Widget {
    let c = ctx.clone();
    ctx.add_page_action("back", move || {
        c.page_state.borrow_mut().take();
        c.reload();
    });
    let a = app.clone();
    w::async_page(ctx, move || apps::details(&a), move |c, d| detail_page(c, app, d))
}

fn detail_page(ctx: &Rc<Ctx>, app: App, d: apps::Details) -> gtk::Widget {
    let p = adw::PreferencesPage::new();

    // Back, then the app itself: icon, name, what it is, and the two big buttons.
    let top = adw::PreferencesGroup::new();
    let back = gtk::Button::new();
    let back_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    back_box.append(&gtk::Image::from_icon_name("go-previous-symbolic"));
    back_box.append(&gtk::Label::new(Some(&t("Apps"))));
    back.set_child(Some(&back_box));
    back.add_css_class("flat");
    back.set_halign(gtk::Align::Start);
    back.set_tooltip_text(Some("Alt+←"));
    let c = ctx.clone();
    back.connect_clicked(move |_| {
        c.page_state.borrow_mut().take();
        c.reload();
    });
    top.add(&back);

    let head = gtk::Box::new(gtk::Orientation::Vertical, 6);
    head.set_margin_top(6);
    head.set_margin_bottom(6);
    head.append(&icon_for(&app, 96));
    let name = gtk::Label::new(Some(&app.name));
    name.add_css_class("title-1");
    name.set_wrap(true);
    name.set_justify(gtk::Justification::Center);
    head.append(&name);
    let mut what = app.kind_label();
    if !d.version.is_empty() {
        what.push_str(&format!(" · {}", d.version));
    }
    let sub = w::dim(&what);
    sub.set_halign(gtk::Align::Center);
    sub.set_xalign(0.5);
    head.append(&sub);
    if !d.pids.is_empty() {
        let running = gtk::Label::new(Some(&t("Running")));
        running.add_css_class("status-on");
        head.append(&running);
    }
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    buttons.set_halign(gtk::Align::Center);
    buttons.set_margin_top(10);
    buttons.set_homogeneous(true);
    let (c, a, pids) = (ctx.clone(), app.clone(), d.pids.clone());
    let stop = gtk::Button::with_label(&t("Force stop"));
    stop.add_css_class("pill");
    stop.set_sensitive(!d.pids.is_empty());
    stop.set_tooltip_text(Some(&t("Closes the app right away; unsaved work is lost.")));
    stop.connect_clicked(move |_| {
        let (a2, p2, c2) = (a.clone(), pids.clone(), c.clone());
        w::confirm(&c, &tf("Force stop %1?", &[&a.name]), &t("Closes the app right away; unsaved work is lost."), &t("Force stop"), true, move || {
            let (a3, p3) = (a2.clone(), p2.clone());
            c2.run(move || apps::force_stop(&a3, &p3));
        });
    });
    buttons.append(&stop);
    let removable = !matches!(app.kind, Kind::Unknown);
    let uninstall = gtk::Button::with_label(&if matches!(app.kind, Kind::Package(_) | Kind::Flatpak(_)) { t("Uninstall") } else { t("Remove") });
    uninstall.add_css_class("pill");
    uninstall.add_css_class("destructive-action");
    uninstall.set_sensitive(removable);
    let (c, a) = (ctx.clone(), app.clone());
    uninstall.connect_clicked(move |_| ask_remove(&c, a.clone()));
    buttons.append(&uninstall);
    head.append(&buttons);
    top.add(&head);
    p.add(&top);

    permissions_group(ctx, &p, &app, &d);

    // Start at login, show in the menu.
    let g = w::group(&p, &t("Startup and menu"));
    let on = ctx.backend.borrow().autostart().contains(&app.id);
    let (c, a) = (ctx.clone(), app.clone());
    g.add(&w::switch_row(&t("Start when you log in"), &t("Opens with the desktop, like Omarchy's own autostart."), on, move |on| {
        let r = c.backend.borrow_mut().set_autostart(&a, on);
        c.notify(&r);
    }));
    let (c, a) = (ctx.clone(), app.clone());
    g.add(&w::switch_row(&t("Show in the app menu"), &t("Hidden apps stay installed and stay listed here."), !app.hidden, move |show| {
        let r = apps::set_hidden(&a, !show);
        c.notify(&r);
    }));

    // Open by default.
    if !app.mime_types.is_empty() {
        let g = w::group(&p, &t("Open by default"));
        let all = d.default_for.len() >= app.mime_types.len();
        let r = w::row(
            &tf("Can open %1 file types", &[&app.mime_types.len().to_string()]),
            &if d.default_for.is_empty() { t("Not the default app for any of them") } else { tf("Default for %1 of them", &[&d.default_for.len().to_string()]) },
        );
        let (c, a) = (ctx.clone(), app.clone());
        let b = w::button(&t("Make default"), move || {
            let a2 = a.clone();
            c.run(move || apps::make_default(&a2));
        });
        b.set_sensitive(!all);
        r.add_suffix(&b);
        g.add(&r);
        let types = adw::ExpanderRow::builder().title(t("File types")).build();
        for m in &app.mime_types {
            let tr = w::row(m, if d.default_for.contains(m) { "✓" } else { "" });
            types.add_row(&tr);
        }
        g.add(&types);
    }

    storage_group(ctx, &p, &app, &d);

    // What it is.
    let g = w::group(&p, &t("About this app"));
    if !d.description.is_empty() || !app.comment.is_empty() {
        let desc = if d.description.is_empty() { app.comment.clone() } else { d.description.clone() };
        let r = w::row(&desc, "");
        r.set_title_lines(0);
        g.add(&r);
    }
    if !d.version.is_empty() {
        g.add(&info_row(&t("Version"), &d.version));
    }
    if let Kind::Package(pk) = &app.kind {
        g.add(&info_row(&t("Package"), pk));
    }
    if !d.installed.is_empty() {
        g.add(&info_row(&t("Installed"), &d.installed));
    }
    if !d.url.is_empty() {
        let r = info_row(&t("Website"), &d.url);
        let url = d.url.clone();
        r.add_suffix(&w::icon_button("adw-external-link-symbolic", &t("Open"), move || crate::system::open_path(std::path::Path::new(&url))));
        g.add(&r);
    }
    g.add(&info_row(&t("Launcher file"), &crate::paths::tilde(&app.path)));
    p.upcast()
}

fn info_row(title: &str, value: &str) -> adw::ActionRow {
    let r = w::row(title, "");
    let l = gtk::Label::new(Some(value));
    l.add_css_class("dim-label");
    l.set_selectable(true);
    // Short values stay on one line; long ones (paths) wrap.
    if value.chars().count() > 24 {
        l.set_wrap(true);
        l.set_max_width_chars(40);
    }
    l.set_xalign(1.0);
    r.add_suffix(&l);
    r
}

fn permissions_group(ctx: &Rc<Ctx>, p: &adw::PreferencesPage, app: &App, d: &apps::Details) {
    let g = w::group(p, &t("Permissions"));
    if matches!(app.kind, Kind::Flatpak(_)) {
        g.set_description(Some(&t("Flatpak apps run in a sandbox; these switches decide what they can reach.")));
        for perm in &d.permissions {
            let (c, a, pr) = (ctx.clone(), app.clone(), perm.clone());
            let sub = if perm.changed { format!("{} · {}", perm.subtitle, t("changed by you")) } else { perm.subtitle.clone() };
            g.add(&w::switch_row(&perm.title, &sub, perm.on, move |on| {
                let (a2, p2) = (a.clone(), pr.clone());
                c.run_then(move || apps::set_permission(&a2, &p2, on), |_| {});
            }));
        }
        for portal in &d.portals {
            let (c, a, po) = (ctx.clone(), app.clone(), portal.clone());
            let hint = match portal.allowed {
                None => t("The app hasn't asked yet"),
                Some(true) => t("Allowed"),
                Some(false) => t("Denied"),
            };
            g.add(&w::switch_row(&portal.title, &hint, portal.allowed == Some(true), move |on| {
                let (a2, p2) = (a.clone(), po.clone());
                c.run_then(move || apps::set_portal(&a2, &p2, on), |_| {});
            }));
        }
        if d.has_overrides {
            let (c, a) = (ctx.clone(), app.clone());
            g.add(&w::button_row(&t("Reset permissions"), &t("Back to what the app was built with."), &t("Reset"), move || {
                let a2 = a.clone();
                c.run(move || apps::reset_permissions(&a2));
            }));
        }
    } else {
        g.set_description(Some(&t("Apps installed as packages aren't sandboxed: they can reach everything your account can. Only Flatpak apps have permission switches.")));
    }
    let r = w::row(&t("Microphone"), "");
    r.add_suffix(&w::status(d.mic, &t("Recording"), &t("Not in use")));
    g.add(&r);
    let r = w::row(&t("Camera"), "");
    r.add_suffix(&w::status(d.camera, &t("On"), &t("Not in use")));
    g.add(&r);
}

fn storage_group(ctx: &Rc<Ctx>, p: &adw::PreferencesPage, app: &App, d: &apps::Details) {
    let g = w::group(p, &t("Storage"));
    if !app.size.is_empty() {
        g.add(&info_row(&t("App"), &app.size));
    }
    let data = d.bytes(DirKind::Data);
    let cache = d.bytes(DirKind::Cache);
    if d.dirs.is_empty() {
        g.add(&w::row(&t("No settings or cache folders found"), ""));
        return;
    }
    let list = |kind: DirKind| d.dirs.iter().filter(|x| x.kind == kind).map(|x| crate::paths::tilde(&x.path)).collect::<Vec<_>>().join("\n");
    let data_paths = list(DirKind::Data);
    let cache_paths = list(DirKind::Cache);

    let r = info_row(&t("Settings and data"), &apps::human_bytes(data));
    r.set_subtitle(&glib::markup_escape_text(&data_paths));
    g.add(&r);
    let r = info_row(&t("Cache"), &apps::human_bytes(cache));
    r.set_subtitle(&glib::markup_escape_text(&cache_paths));
    g.add(&r);

    let row = w::row("", "");
    let box_ = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    box_.set_halign(gtk::Align::End);
    box_.set_hexpand(true);
    let (c, a, paths) = (ctx.clone(), app.clone(), cache_paths.clone());
    let clear_cache = w::button(&t("Clear cache"), move || {
        let (c2, a2) = (c.clone(), a.clone());
        w::confirm(&c, &t("Clear cache?"), &tf("These folders are deleted; the app rebuilds them as needed:\n%1", &[&paths]), &t("Clear cache"), false, move || {
            let a3 = a2.clone();
            c2.run(move || apps::clear(&a3, DirKind::Cache));
        });
    });
    clear_cache.set_sensitive(cache > 0);
    box_.append(&clear_cache);
    let all_paths = d.dirs.iter().map(|x| crate::paths::tilde(&x.path)).collect::<Vec<_>>().join("\n");
    let (c, a) = (ctx.clone(), app.clone());
    let clear_data = w::button(&t("Clear data"), move || {
        let (c2, a2) = (c.clone(), a.clone());
        w::confirm(
            &c,
            &tf("Clear all data of %1?", &[&a.name]),
            &tf("Its settings, accounts and saved files in these folders are deleted for good, as if the app was just installed:\n%1", &[&all_paths]),
            &t("Clear data"),
            true,
            move || {
                let a3 = a2.clone();
                c2.run(move || apps::clear(&a3, DirKind::Data));
            },
        );
    });
    clear_data.add_css_class("destructive-action");
    clear_data.set_sensitive(data + cache > 0 && d.pids.is_empty());
    if !d.pids.is_empty() {
        clear_data.set_tooltip_text(Some(&t("Stop the app first")));
    }
    box_.append(&clear_data);
    row.set_child(Some(&box_));
    row.set_activatable(false);
    g.add(&row);
}

fn ask_remove(ctx: &Rc<Ctx>, app: App) {
    let (heading, body, yes) = match &app.kind {
        Kind::Package(p) => (
            tf("Uninstall %1?", &[&app.name]),
            tf("The package %1 and the dependencies nothing else needs are removed. A terminal opens for your password.", &[p]),
            t("Uninstall"),
        ),
        Kind::Flatpak(id) => (tf("Uninstall %1?", &[&app.name]), tf("The Flatpak %1 is removed. A terminal opens to finish.", &[id]), t("Uninstall")),
        _ => (tf("Remove %1?", &[&app.name]), t("The launcher and its icon are removed from the app menu."), t("Remove")),
    };
    let c = ctx.clone();
    w::confirm(ctx, &heading, &body, &yes, true, move || {
        let (a, c2) = (app.clone(), c.clone());
        let n = app.name.clone();
        c.bg(
            move || apps::remove(&a),
            move |r| match r {
                Ok(true) => c2.toast(&t("Finish in the terminal that opened"), false),
                Ok(false) => {
                    c2.toast(&tf("%1 removed", &[&n]), false);
                    c2.page_state.borrow_mut().take();
                    c2.reload();
                }
                Err(e) => c2.toast(&e, true),
            },
        );
    });
}
