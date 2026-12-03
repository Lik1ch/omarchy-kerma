//! Window rules: how and where single programs open — floating with a size,
//! on a workspace or display, opacity, maximized or fullscreen, pinned,
//! keeping the screen awake.

use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, glib};

use crate::apps::{self, App};
use crate::i18n::{t, tf};
use crate::rules::{self, Rule};
use crate::ui::widgets as w;
use crate::ui::Ctx;

pub fn build(ctx: &Rc<Ctx>) -> gtk::Widget {
    let list = ctx.backend.borrow().window_rules();
    let p = w::page("", &t("Rules for single programs: how and where their windows open. They apply to windows opened after saving."));
    let g = w::group(&p, &t("Rules"));
    let c = ctx.clone();
    let add = w::button(&t("Add rule…"), move || pick_app(&c));
    add.add_css_class("suggested-action");
    g.set_header_suffix(Some(&add));
    if list.is_empty() {
        g.add(&w::row(&t("No rules yet"), &t("For example: always open the calculator floating, or the music player on workspace 9.")));
    }
    for r in list {
        let row = w::row(if r.name.is_empty() { &r.class } else { &r.name }, &rules::summary(&r));
        row.add_prefix(&icon(&r.icon, 32));
        row.set_activatable(true);
        let (c, rr) = (ctx.clone(), r.clone());
        row.connect_activated(move |_| editor(&c, rr.clone(), false));
        let (c, class, name) = (ctx.clone(), r.class.clone(), r.name.clone());
        row.add_suffix(&w::icon_button("user-trash-symbolic", &t("Remove"), move || {
            let (c2, class) = (c.clone(), class.clone());
            w::confirm(&c, &tf("Remove the rule for %1?", &[&name]), "", &t("Remove"), true, move || {
                let r = c2.backend.borrow_mut().remove_window_rule(&class);
                c2.notify(&r);
                c2.reload();
            });
        }));
        row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        g.add(&row);
    }
    // `kerma rules <class>` opens that program's rule.
    if let Some(class) = ctx.page_state.borrow_mut().take() {
        let c = ctx.clone();
        glib::idle_add_local_once(move || {
            let existing = c.backend.borrow().window_rules().into_iter().find(|r| r.class == class);
            let is_new = existing.is_none();
            editor(&c, existing.unwrap_or(Rule { name: class.clone(), class, center: true, ..Default::default() }), is_new);
        });
    }
    p.upcast()
}

fn icon(name: &str, size: i32) -> gtk::Image {
    let image = if name.starts_with('/') {
        gtk::Image::from_file(name)
    } else {
        let theme = gtk::IconTheme::for_display(&gdk::Display::default().expect("a display"));
        gtk::Image::from_icon_name(if !name.is_empty() && theme.has_icon(name) { name } else { "application-x-executable" })
    };
    image.set_pixel_size(size);
    image
}

/// The class a program's windows carry: StartupWMClass, else the desktop
/// file's name, which is what most programs use as their app id.
fn class_of(app: &App) -> String {
    if app.wm_class.is_empty() {
        app.id.trim_end_matches(".desktop").to_owned()
    } else {
        app.wm_class.clone()
    }
}

fn dialog(title: &str) -> (adw::Dialog, adw::ToolbarView, adw::HeaderBar) {
    let d = adw::Dialog::builder().title(title).content_width(600).content_height(640).build();
    let view = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    view.add_top_bar(&header);
    d.set_child(Some(&view));
    (d, view, header)
}

/// Choose the program: one with a window open now, an installed one, or a
/// window class typed by hand.
fn pick_app(ctx: &Rc<Ctx>) {
    let (d, view, _) = dialog(&t("Which program?"));
    let page = adw::PreferencesPage::new();
    view.set_content(Some(&page));
    let open = ctx.backend.borrow().open_windows();
    let known: Vec<String> = ctx.backend.borrow().window_rules().into_iter().map(|r| r.class).collect();

    let choose = {
        let (c, d) = (ctx.clone(), d.clone());
        Rc::new(move |class: String, name: String, icon_name: String, app_id: String| {
            d.close();
            let existing = c.backend.borrow().window_rules().into_iter().find(|r| r.class == class);
            let is_new = existing.is_none();
            let mut rule = existing.unwrap_or(Rule { class, name, icon: icon_name, center: true, ..Default::default() });
            if rule.app.is_empty() {
                rule.app = app_id;
            }
            editor(&c, rule, is_new);
        })
    };

    let manual = w::group(&page, &t("Other program"));
    let entry = adw::EntryRow::builder().title(t("Window class (app id)")).show_apply_button(true).build();
    let ch = choose.clone();
    entry.connect_apply(move |e| {
        let class = e.text().trim().to_owned();
        if !class.is_empty() {
            ch(class.clone(), class, String::new(), String::new());
        }
    });
    manual.add(&entry);

    let g_open = w::group(&page, &t("Open now"));
    let g_apps = w::group(&page, &t("Installed"));
    let loading = w::row(&t("Loading…"), "");
    g_apps.add(&loading);
    let open_classes: Vec<String> = open.iter().map(|o| o.class.clone()).collect();
    let (gc, ch2, known2) = (g_apps.clone(), choose.clone(), known.clone());
    let g_open2 = g_open.clone();
    let ch3 = choose.clone();
    ctx.bg(apps::scan, move |list| {
        gc.remove(&loading);
        // Open windows first, named after their program when it is known.
        for o in &open {
            let app = list.iter().find(|a| class_of(a).eq_ignore_ascii_case(&o.class));
            let name = app.map(|a| a.name.clone()).unwrap_or_else(|| o.class.clone());
            let icon_name = app.map(|a| a.icon.clone()).unwrap_or_default();
            let app_id = app.map(|a| a.id.clone()).unwrap_or_default();
            let mut sub = o.class.clone();
            if known2.contains(&o.class) {
                sub = tf("%1 · has a rule", &[&sub]);
            }
            let r = w::row(&name, &sub);
            r.add_prefix(&icon(&icon_name, 32));
            r.set_activatable(true);
            let (ch, class) = (ch3.clone(), o.class.clone());
            r.connect_activated(move |_| ch(class.clone(), name.clone(), icon_name.clone(), app_id.clone()));
            g_open2.add(&r);
        }
        if open.is_empty() {
            g_open2.set_visible(false);
        }
        for a in list.iter().filter(|a| !a.hidden && !open_classes.iter().any(|c| c.eq_ignore_ascii_case(&class_of(a)))) {
            let class = class_of(a);
            let r = w::row(&a.name, &class);
            r.add_prefix(&icon(&a.icon, 32));
            r.set_activatable(true);
            let (ch, name, icon_name, app_id) = (ch2.clone(), a.name.clone(), a.icon.clone(), a.id.clone());
            r.connect_activated(move |_| ch(class.clone(), name.clone(), icon_name.clone(), app_id.clone()));
            gc.add(&r);
        }
    });
    d.present(Some(&ctx.window));
}

const SIZES: &[(i64, i64)] = &[(640, 480), (800, 600), (1000, 700), (1200, 800), (1400, 900), (1600, 1000)];
const OPACITIES: &[f64] = &[1.0, 0.95, 0.9, 0.85, 0.8, 0.7];

fn editor(ctx: &Rc<Ctx>, rule: Rule, is_new: bool) {
    let title = if rule.name.is_empty() { rule.class.clone() } else { rule.name.clone() };
    let (d, view, header) = dialog(&title);
    header.set_show_end_title_buttons(false);
    header.set_show_start_title_buttons(false);
    let cancel = gtk::Button::with_label(&t("Cancel"));
    let save = gtk::Button::with_label(&t("Save"));
    save.add_css_class("suggested-action");
    header.pack_start(&cancel);
    header.pack_end(&save);
    let page = adw::PreferencesPage::new();
    view.set_content(Some(&page));

    let g = w::group(&page, &t("How it opens"));
    g.set_description(Some(&tf("Window class: %1", &[&rule.class])));
    let float = adw::SwitchRow::builder().title(t("Floating")).subtitle(t("Opens above the other windows instead of taking a tile.")).active(rule.float).build();
    let center = adw::SwitchRow::builder().title(t("In the middle of the screen")).active(rule.center).build();
    let mut size_labels = vec![t("Its own size")];
    size_labels.extend(SIZES.iter().map(|(w, h)| format!("{w} × {h}")));
    if let Some(s) = rule.size {
        if !SIZES.contains(&s) {
            size_labels.push(format!("{} × {}", s.0, s.1));
        }
    }
    let size_sel = match rule.size {
        None => 0,
        Some(s) => SIZES.iter().position(|x| *x == s).map(|i| i + 1).unwrap_or(size_labels.len() - 1),
    };
    let size = w::combo_row(&t("Size"), "", &size_labels, Some(size_sel), |_| {});
    let pin = adw::SwitchRow::builder().title(t("On every workspace")).subtitle(t("Stays in view when you switch workspaces.")).active(rule.pin).build();
    for r in [center.upcast_ref::<gtk::Widget>(), size.upcast_ref(), pin.upcast_ref()] {
        float.bind_property("active", r, "sensitive").sync_create().build();
    }
    let states = [("", t("Normal")), ("maximize", t("Maximized")), ("fullscreen", t("Fullscreen"))];
    let state_labels: Vec<String> = states.iter().map(|s| s.1.clone()).collect();
    let state = w::combo_row(&t("Window"), "", &state_labels, states.iter().position(|s| s.0 == rule.state), |_| {});
    g.add(&float);
    g.add(&center);
    g.add(&size);
    g.add(&pin);
    g.add(&state);

    let g = w::group(&page, &t("Where it opens"));
    let mut ws_labels = vec![t("Where you are")];
    ws_labels.extend((1..=10).map(|n| tf("Workspace %1", &[&n.to_string()])));
    let ws_sel = rule.workspace.parse::<usize>().ok().filter(|n| (1..=10).contains(n)).unwrap_or(0);
    let workspace = w::combo_row(&t("Workspace"), "", &ws_labels, Some(ws_sel), |_| {});
    let silent = adw::SwitchRow::builder().title(t("Open in the background")).subtitle(t("Do not switch to that workspace.")).active(rule.silent).build();
    workspace.bind_property("selected", &silent, "sensitive").transform_to(|_, v: u32| Some(v != 0)).sync_create().build();
    let monitors = ctx.backend.borrow().monitor_names();
    let mut mon_labels = vec![t("Any display")];
    mon_labels.extend(monitors.iter().cloned());
    if !rule.monitor.is_empty() && !monitors.contains(&rule.monitor) {
        mon_labels.push(rule.monitor.clone());
    }
    let mon_sel = mon_labels.iter().position(|m| *m == rule.monitor).unwrap_or(0);
    let monitor = w::combo_row(&t("Display"), "", &mon_labels, Some(mon_sel), |_| {});
    g.add(&workspace);
    g.add(&silent);
    g.add(&monitor);
    // With a workspace picked, this opens the program there at every login.
    let started = !rule.app.is_empty() && ctx.backend.borrow().autostart().contains(&rule.app);
    let login = adw::SwitchRow::builder()
        .title(t("Start when you log in"))
        .subtitle(t("Together with a workspace, the program is waiting there after every login."))
        .active(started)
        .visible(!rule.app.is_empty())
        .build();
    g.add(&login);

    let g = w::group(&page, &t("More"));
    let mut op_labels = vec![t("As in the theme")];
    op_labels.extend(OPACITIES.iter().map(|o| format!("{}%", (o * 100.0).round())));
    let op_sel = rule.opacity.and_then(|o| OPACITIES.iter().position(|x| (x - o).abs() < 0.001)).map(|i| i + 1).unwrap_or(0);
    let opacity = w::combo_row(&t("Opacity"), "", &op_labels, Some(op_sel), |_| {});
    let awake = adw::SwitchRow::builder().title(t("Keep the screen awake")).subtitle(t("No screensaver or lock while it is open.")).active(rule.awake).build();
    g.add(&opacity);
    g.add(&awake);

    if !is_new {
        let g = w::group(&page, "");
        let (c, d2, class, name) = (ctx.clone(), d.clone(), rule.class.clone(), title.clone());
        let remove = w::button(&t("Remove rule"), move || {
            let (c2, d3, class) = (c.clone(), d2.clone(), class.clone());
            w::confirm(&c, &tf("Remove the rule for %1?", &[&name]), "", &t("Remove"), true, move || {
                d3.close();
                let r = c2.backend.borrow_mut().remove_window_rule(&class);
                c2.notify(&r);
                c2.reload();
            });
        });
        remove.add_css_class("destructive-action");
        remove.set_halign(gtk::Align::Center);
        g.add(&remove);
    }

    let d2 = d.clone();
    cancel.connect_clicked(move |_| {
        d2.close();
    });
    let (c, d2) = (ctx.clone(), d.clone());
    save.connect_clicked(move |_| {
        let mut r = rule.clone();
        r.float = float.is_active();
        r.center = center.is_active();
        let s = size.selected() as usize;
        r.size = if s == 0 { None } else { SIZES.get(s - 1).copied().or(rule.size) };
        r.pin = pin.is_active();
        r.state = states.get(state.selected() as usize).map(|s| s.0.to_owned()).unwrap_or_default();
        let ws = workspace.selected();
        r.workspace = if ws == 0 { String::new() } else { ws.to_string() };
        r.silent = silent.is_active();
        let m = monitor.selected() as usize;
        r.monitor = if m == 0 { String::new() } else { mon_labels.get(m).cloned().unwrap_or_default() };
        let o = opacity.selected() as usize;
        r.opacity = if o == 0 { None } else { OPACITIES.get(o - 1).copied() };
        r.awake = awake.is_active();
        let autostart = (login.is_visible() && login.is_active() != started).then(|| login.is_active());
        d2.close();
        let res = c.backend.borrow_mut().save_window_rule(r, autostart);
        c.notify(&res);
        let c2 = c.clone();
        glib::idle_add_local_once(move || c2.reload());
    });
    d.present(Some(&ctx.window));
}
