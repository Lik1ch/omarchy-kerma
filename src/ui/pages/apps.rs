//! Apps: everything in the app launcher, with its icon, what it is (a
//! package, a Flatpak, a web app…) and how big, removable in one click.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gdk;

use crate::apps::{self, App, Kind};
use crate::i18n::{t, tf};
use crate::ui::widgets as w;
use crate::ui::Ctx;

pub fn build(ctx: &Rc<Ctx>) -> gtk::Widget {
    w::async_page(ctx, apps::scan, page)
}

fn icon_for(app: &App) -> gtk::Image {
    let image = if app.icon.starts_with('/') {
        gtk::Image::from_file(&app.icon)
    } else {
        let theme = gtk::IconTheme::for_display(&gdk::Display::default().expect("a display"));
        let name = if !app.icon.is_empty() && theme.has_icon(&app.icon) { app.icon.as_str() } else { "application-x-executable" };
        gtk::Image::from_icon_name(name)
    };
    image.set_pixel_size(36);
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

fn page(ctx: &Rc<Ctx>, list: Vec<App>) -> gtk::Widget {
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
        let (name, comment) = (app.name.clone(), app.comment.clone());
        let mut detail = app.kind_label();
        if !app.size.is_empty() {
            detail.push_str(&format!(" · {}", app.size));
        }
        let subtitle = if comment.is_empty() { detail.clone() } else { format!("{comment}\n{detail}") };
        let r = w::row(&name, &subtitle);
        r.set_subtitle_lines(2);
        r.add_prefix(&icon_for(&app));
        let (c, a) = (ctx.clone(), app.clone());
        r.add_suffix(&w::icon_button("media-playback-start-symbolic", &t("Open"), move || {
            let r = apps::launch(&a);
            c.notify(&r);
        }));
        let removable = !matches!(app.kind, Kind::Unknown);
        let (c, a, shown) = (ctx.clone(), app.clone(), name.clone());
        let rm = w::icon_button("user-trash-symbolic", &t("Remove"), move || ask_remove(&c, a.clone(), shown.clone()));
        rm.add_css_class("error");
        rm.set_sensitive(removable);
        r.add_suffix(&rm);
        let g = group_of(&app.kind);
        groups[g].add(&r);
        let hay = format!("{name} {} {comment} {detail}", app.id).to_lowercase();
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

fn ask_remove(ctx: &Rc<Ctx>, app: App, name: String) {
    let (heading, body, yes) = match &app.kind {
        Kind::Package(p) => (
            tf("Uninstall %1?", &[&name]),
            tf("The package %1 and the dependencies nothing else needs are removed. A terminal opens for your password.", &[p]),
            t("Uninstall"),
        ),
        Kind::Flatpak(id) => (tf("Uninstall %1?", &[&name]), tf("The Flatpak %1 is removed. A terminal opens to finish.", &[id]), t("Uninstall")),
        _ => (tf("Remove %1?", &[&name]), t("The launcher and its icon are removed from the app menu."), t("Remove")),
    };
    let c = ctx.clone();
    w::confirm(ctx, &heading, &body, &yes, true, move || {
        let (a, c2, n) = (app.clone(), c.clone(), name.clone());
        c.bg(
            move || apps::remove(&a),
            move |r| match r {
                Ok(true) => c2.toast(&t("Finish in the terminal that opened"), false),
                Ok(false) => {
                    c2.toast(&tf("%1 removed", &[&n]), false);
                    c2.reload();
                }
                Err(e) => c2.toast(&e, true),
            },
        );
    });
}

