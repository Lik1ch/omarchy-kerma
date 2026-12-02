//! Window layout: one style for every workspace, workspaces that have their
//! own, which layouts Super + L switches between, and each layout's options.

use std::rc::Rc;

use adw::prelude::*;
use serde_json::json;

use crate::bindings::ALL_LAYOUTS;
use crate::i18n::{t, tf};
use crate::system;
use crate::ui::widgets::{self as w, Slider};
use crate::ui::Ctx;

fn title_of(id: &str) -> String {
    match id {
        "dwindle" => t("Tiling"),
        "scrolling" => t("Scrolling"),
        _ => t("Free windows, like Windows"),
    }
}

fn text_of(id: &str) -> String {
    match id {
        "dwindle" => t("Classic tiling: each new window splits the space of the active one in half. Windows never overlap."),
        "scrolling" => t("Each new window opens as a new column on the right, and the strip of windows scrolls, like in niri. Windows never shrink."),
        _ => t("Windows with title bars open in the middle of the screen and can be dragged and resized freely."),
    }
}

fn icon_of(id: &str) -> &'static str {
    match id {
        "dwindle" => "view-grid-symbolic",
        "scrolling" => "view-continuous-symbolic",
        _ => "window-restore-symbolic",
    }
}

pub fn build(ctx: &Rc<Ctx>) -> gtk::Widget {
    let cycle = ctx.backend.borrow_mut().layout_cycle_modes();
    w::async_page(ctx, || (system::workspace_layout(), system::workspace_overrides()), move |c, (current, overrides)| {
        page(c, current, overrides, cycle)
    })
}

fn page(ctx: &Rc<Ctx>, current: String, overrides: Vec<system::WorkspaceOverride>, cycle: Vec<String>) -> gtk::Widget {
    let p = w::page("", &t("How Hyprland arranges windows. Pick one style for every workspace."));

    let g = w::group(&p, "");
    let mut first: Option<gtk::CheckButton> = None;
    for id in ALL_LAYOUTS {
        let r = adw::ActionRow::builder().title(title_of(id)).subtitle(text_of(id)).build();
        r.set_subtitle_lines(3);
        let icon = gtk::Image::from_icon_name(icon_of(id));
        icon.set_pixel_size(32);
        r.add_prefix(&icon);
        let radio = gtk::CheckButton::new();
        radio.set_active(current == id);
        radio.set_valign(gtk::Align::Center);
        match &first {
            Some(f) => radio.set_group(Some(f)),
            None => first = Some(radio.clone()),
        }
        let c = ctx.clone();
        radio.connect_toggled(move |b| {
            if b.is_active() {
                c.run(move || system::set_window_layout(id, true));
            }
        });
        r.add_suffix(&radio);
        r.set_activatable_widget(Some(&radio));
        if current == id {
            r.add_css_class("layout-card");
            r.add_css_class("selected");
        }
        g.add(&r);
    }

    if !overrides.is_empty() {
        let g = w::group(&p, &t("Workspaces with their own layout"));
        g.set_description(Some(&t("These workspaces don't follow the common choice (their layout was changed with Super + L).")));
        for o in &overrides {
            let ws = o.workspace;
            let c = ctx.clone();
            g.add(&w::button_row(&tf("Workspace %1", &[&ws.to_string()]), &title_of(&o.mode), &t("Like the rest"), move || {
                c.run(move || system::clear_workspace_override(ws));
            }));
        }
        let (c, cur) = (ctx.clone(), current.clone());
        let r = w::row(&t("Common layout for all"), "");
        let b = w::button(&t("Apply"), move || {
            let l = cur.clone();
            c.run(move || system::set_window_layout(&l, true));
        });
        b.add_css_class("suggested-action");
        r.add_suffix(&b);
        g.add(&r);
    }

    let g = w::group(&p, &t("Switching"));
    g.set_description(Some(&format!(
        "{}\n{}",
        t("Super + L switches the current workspace between the checked layouts (Super + Alt + L goes the other way)."),
        if cycle.len() < 2 {
            t("Fewer than two checked — switching is off.")
        } else {
            tf("Now: %1", &[&cycle.iter().map(|m| title_of(m)).collect::<Vec<_>>().join(" ↔ ")])
        }
    )));
    for id in ALL_LAYOUTS {
        let check = gtk::CheckButton::new();
        check.set_active(cycle.iter().any(|m| m == id));
        check.set_valign(gtk::Align::Center);
        let r = w::row(&title_of(id), "");
        r.add_prefix(&check);
        r.set_activatable_widget(Some(&check));
        let (c, cy) = (ctx.clone(), cycle.clone());
        check.connect_toggled(move |b| {
            let mut set: Vec<String> = cy.iter().filter(|m| *m != id).cloned().collect();
            if b.is_active() {
                set.push(id.to_owned());
            }
            let r = c.backend.borrow_mut().set_layout_cycle_modes(&set);
            c.notify(&r);
            c.reload();
        });
        g.add(&r);
    }

    if current == "dwindle" {
        let g = w::group(&p, &t("Tiling"));
        w::option_switch(ctx, &g, &t("Keep the split direction"), "dwindle:preserve_split", &t("The split stays the same when a window is resized."), None);
        w::option_choice(ctx, &g, &t("Where new windows go"), "dwindle:force_split", "", &[
            (json!(0), t("Follow the mouse")),
            (json!(1), t("Left / top")),
            (json!(2), t("Right / bottom")),
        ]);
        w::option_switch(ctx, &g, &t("Smart split"), "dwindle:smart_split", &t("The split direction depends on which part of the window the pointer is over."), None);
        w::option_slider(ctx, &g, &t("Split ratio"), "dwindle:default_split_ratio", &t("1 is half and half."), Slider::range(0.3, 1.7, 0.05, 2));
    }
    if current == "scrolling" {
        let g = w::group(&p, &t("Scrolling"));
        w::option_slider(ctx, &g, &t("Column width"), "scrolling:column_width", &t("Share of the screen width for a new window."), Slider::range(0.2, 1.0, 0.01, 2));
        w::option_switch(ctx, &g, &t("A single window fills the screen"), "scrolling:fullscreen_on_one_column", "", None);
        w::option_switch(ctx, &g, &t("Scroll to the focused window"), "scrolling:follow_focus", "", None);
    }
    p.upcast()
}
