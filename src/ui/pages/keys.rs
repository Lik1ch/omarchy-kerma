//! Key bindings: every shortcut, searchable, with changing keys, switching
//! off, restoring, and adding new ones.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, glib};

use crate::bindings::Binding;
use crate::i18n::{t, tf};
use crate::keys::{self, Mods};
use crate::ui::widgets as w;
use crate::ui::Ctx;

fn rank(group_id: &str) -> i32 {
    match group_id {
        "ours" => 0,
        "user" => 1,
        "omarchy" => 10,
        "disabled" => 1000,
        _ => 900,
    }
}

fn keycaps(pretty: &str) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    b.set_valign(gtk::Align::Center);
    b.set_width_request(230);
    for part in pretty.split(" + ") {
        let l = gtk::Label::new(Some(part));
        l.add_css_class("keycap");
        b.append(&l);
    }
    b
}

pub fn build(ctx: &Rc<Ctx>) -> gtk::Widget {
    let (list, warning) = ctx.backend.borrow_mut().bindings();
    if let Some(wn) = &warning {
        ctx.toast(wn, true);
    }
    // Config order within a group; groups by kind (Kerma's, yours,
    // Omarchy's by name, the rest, switched off).
    let order: Vec<usize> = {
        let mut idx: Vec<usize> = (0..list.len()).collect();
        idx.sort_by(|&a, &b| {
            let (x, y) = (&list[a], &list[b]);
            rank(&x.group_id)
                .cmp(&rank(&y.group_id))
                .then_with(|| if rank(&x.group_id) == 10 { x.group.cmp(&y.group) } else { std::cmp::Ordering::Equal })
                .then(a.cmp(&b))
        });
        idx
    };
    let list: Vec<Binding> = order.into_iter().map(|i| list[i].clone()).collect();
    let total = list.len();

    let outer = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let head = gtk::Box::new(gtk::Orientation::Vertical, 0);
    // Lined up with the list below, which libadwaita keeps to this width.
    let clamp = adw::Clamp::builder().maximum_size(600).child(&head).build();
    outer.append(&clamp);
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    top.set_margin_top(12);
    top.set_margin_bottom(6);
    top.set_margin_start(12);
    top.set_margin_end(12);
    let search = gtk::SearchEntry::new();
    search.set_placeholder_text(Some(&t("Search by name, keys or command")));
    search.set_hexpand(true);
    top.append(&search);
    let c = ctx.clone();
    let add = w::button(&t("Add"), move || capture_dialog(&c, None));
    add.add_css_class("suggested-action");
    add.set_tooltip_text(Some("Ctrl+N"));
    top.append(&add);
    if ctx.backend.borrow().override_count() > 0 {
        let c = ctx.clone();
        let reset = w::button(&t("Reset all"), move || {
            let c2 = c.clone();
            w::confirm(&c, &t("Reset every change?"), &t("Every binding changed here goes back to your files and Omarchy's defaults."), &t("Reset all"), true, move || {
                let r = c2.backend.borrow_mut().reset_all_bindings();
                c2.notify(&r);
                c2.reload();
            });
        });
        reset.add_css_class("destructive-action");
        top.append(&reset);
    }
    head.append(&top);
    let count = w::dim(&tf("%1 of %2", &[&total.to_string(), &total.to_string()]));
    count.set_margin_start(14);
    count.add_css_class("caption");
    head.append(&count);
    let subtitle = w::dim(&t("Every Hyprland and Omarchy shortcut. Changes are written to ~/.config/hypr/kerma.lua and apply at once; your own files are not touched."));
    subtitle.set_margin_start(14);
    subtitle.set_margin_end(14);
    subtitle.set_margin_bottom(6);
    subtitle.add_css_class("caption");
    head.append(&subtitle);

    let page = adw::PreferencesPage::new();
    page.set_vexpand(true);
    outer.append(&page);

    // Groups in order, each with its rows and the text a search looks at.
    let mut groups: Vec<(adw::PreferencesGroup, Vec<(adw::ActionRow, String)>)> = Vec::new();
    let mut last_group = String::new();
    for b in list {
        if b.group != last_group || groups.is_empty() {
            last_group = b.group.clone();
            groups.push((w::group(&page, &b.group), Vec::new()));
        }
        let title = if !b.title.is_empty() { b.title.clone() } else if !b.arg.is_empty() { b.arg.clone() } else { t("(untitled)") };
        let detail = match b.kind.as_str() {
            "exec" => b.arg.clone(),
            "func" => t("Lua function"),
            _ => String::new(),
        };
        let r = w::row(&title, &detail);
        r.set_subtitle_lines(1);
        r.add_prefix(&keycaps(&b.pretty));
        if b.disabled {
            r.set_opacity(0.55);
        }
        let rc = Rc::new(b.clone());
        if !b.disabled {
            let (c, bb) = (ctx.clone(), rc.clone());
            let edit = w::icon_button(
                "document-edit-symbolic",
                &if b.editable { t("Change keys") } else { t("This action is a Lua function — it can only be switched off") },
                move || capture_dialog(&c, Some((*bb).clone())),
            );
            edit.set_sensitive(b.editable);
            r.add_suffix(&edit);
        }
        let (c, bb) = (ctx.clone(), rc.clone());
        r.add_suffix(&w::icon_button(
            if b.disabled { "object-select-symbolic" } else { "action-unavailable-symbolic" },
            &if b.disabled { t("Switch back on") } else { t("Switch off") },
            move || {
                let r = if bb.disabled { c.backend.borrow_mut().reset_binding(&bb) } else { c.backend.borrow_mut().disable_binding(&bb) };
                c.notify(&r);
                c.reload();
            },
        ));
        if b.ours && !b.disabled {
            let (c, bb) = (ctx.clone(), rc.clone());
            r.add_suffix(&w::icon_button("edit-undo-symbolic", &t("Restore"), move || {
                let r = c.backend.borrow_mut().reset_binding(&bb);
                c.notify(&r);
                c.reload();
            }));
        }
        let hay = format!("{} {} {} {} {}", b.title, b.english, b.pretty, b.keys, b.arg).to_lowercase();
        groups.last().unwrap().0.add(&r);
        groups.last_mut().unwrap().1.push((r, hay));
    }

    let groups = Rc::new(groups);
    let (g2, cnt) = (groups.clone(), count.clone());
    search.connect_search_changed(move |s| {
        let q = s.text().trim().to_lowercase();
        let mut shown = 0;
        for (g, rows) in g2.iter() {
            let mut any = false;
            for (r, hay) in rows {
                let v = q.is_empty() || q.split_whitespace().all(|w| hay.contains(w));
                r.set_visible(v);
                any |= v;
                shown += v as usize;
            }
            g.set_visible(any);
        }
        cnt.set_text(&tf("%1 of %2", &[&shown.to_string(), &total.to_string()]));
    });
    let s = search.clone();
    ctx.add_page_action("find", move || {
        s.grab_focus();
    });
    let c = ctx.clone();
    ctx.add_page_action("new", move || capture_dialog(&c, None));
    outer.upcast()
}

/// Picks a key combination. Hyprland takes Super combinations that are
/// already bound before any window sees them, so the modifiers are toggles
/// and only the key itself is captured from the keyboard (held modifiers
/// count too). `None` adds a new binding.
fn capture_dialog(ctx: &Rc<Ctx>, binding: Option<Binding>) {
    let add_mode = binding.is_none();
    let d = adw::Dialog::builder()
        .title(match &binding {
            None => t("New binding"),
            Some(b) if !b.title.is_empty() => b.title.clone(),
            _ => t("Binding"),
        })
        .content_width(560)
        .build();
    let view = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    header.set_show_end_title_buttons(false);
    header.set_show_start_title_buttons(false);
    let cancel = gtk::Button::with_label(&t("Cancel"));
    let save = gtk::Button::with_label(&t("Save"));
    save.add_css_class("suggested-action");
    header.pack_start(&cancel);
    header.pack_end(&save);
    view.add_top_bar(&header);

    let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
    body.set_margin_top(12);
    body.set_margin_bottom(18);
    body.set_margin_start(18);
    body.set_margin_end(18);
    let (mods0, key0) = match &binding {
        Some(b) => keys::split(&b.keys),
        None => (Mods { sup: true, ..Default::default() }, String::new()),
    };
    if let Some(b) = &binding {
        body.append(&w::dim(&tf("Now: %1", &[&b.pretty])));
    }
    let fields = gtk::ListBox::new();
    fields.add_css_class("boxed-list");
    fields.set_selection_mode(gtk::SelectionMode::None);
    let name = adw::EntryRow::builder().title(t("Name (for example, “Telegram”)")).build();
    let command = adw::EntryRow::builder().title(t("Command (for example, uwsm-app -- telegram-desktop)")).build();
    if add_mode {
        fields.append(&name);
        fields.append(&command);
        body.append(&fields);
    }

    body.append(&w::dim(&t("Modifiers")));
    let mods = Rc::new(Cell::new(mods0));
    let key = Rc::new(RefCell::new(key0));
    let mod_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let toggles: Vec<gtk::ToggleButton> = ["Super", "Ctrl", "Alt", "Shift"].iter().map(|n| gtk::ToggleButton::with_label(n)).collect();
    for tb in &toggles {
        tb.set_focus_on_click(false);
        mod_box.append(tb);
    }
    toggles[0].set_active(mods0.sup);
    toggles[1].set_active(mods0.ctrl);
    toggles[2].set_active(mods0.alt);
    toggles[3].set_active(mods0.shift);
    body.append(&mod_box);

    body.append(&w::dim(&t("Key")));
    let capture = gtk::Button::new();
    capture.set_height_request(64);
    let capture_label = gtk::Label::new(None);
    capture_label.add_css_class("title-3");
    capture.set_child(Some(&capture_label));
    body.append(&capture);
    let conflict = w::label("");
    conflict.add_css_class("warning");
    conflict.set_visible(false);
    body.append(&conflict);
    let bare = w::label(&t("Without a modifier, this key will stop typing in every app."));
    bare.add_css_class("warning");
    bare.set_visible(false);
    body.append(&bare);
    view.set_content(Some(&body));
    d.set_child(Some(&view));

    let all = Rc::new(ctx.backend.borrow_mut().bindings().0);
    let own_keys = binding.as_ref().map(|b| b.keys.clone()).unwrap_or_default();
    let refresh = {
        let (mods, key, label, conflict, bare, save, all, cap) =
            (mods.clone(), key.clone(), capture_label.clone(), conflict.clone(), bare.clone(), save.clone(), all.clone(), capture.clone());
        let (name, command) = (name.clone(), command.clone());
        Rc::new(move || {
            let combo = keys::combo(mods.get(), &key.borrow());
            label.set_text(&if combo.is_empty() {
                if cap.has_focus() { t("Press a key…") } else { t("Click, then press a key") }
            } else {
                keys::pretty(&combo)
            });
            let found = (!combo.is_empty())
                .then(|| all.iter().find(|b| !b.disabled && b.keys.eq_ignore_ascii_case(&keys::normalize(&combo))))
                .flatten()
                .filter(|b| add_mode || b.keys != own_keys);
            conflict.set_visible(found.is_some());
            if let Some(f) = found {
                conflict.set_text(&tf("This combination is already taken by “%1”. It will be replaced.", &[if f.title.is_empty() { &f.arg } else { &f.title }]));
            }
            let m = mods.get();
            bare.set_visible(!combo.is_empty() && !(m.sup || m.ctrl || m.alt));
            save.set_sensitive(!combo.is_empty() && (!add_mode || !command.text().trim().is_empty()));
            let _ = &name;
        })
    };
    for (i, tb) in toggles.iter().enumerate() {
        let (mods, r, cap) = (mods.clone(), refresh.clone(), capture.clone());
        tb.connect_toggled(move |b| {
            let mut m = mods.get();
            match i {
                0 => m.sup = b.is_active(),
                1 => m.ctrl = b.is_active(),
                2 => m.alt = b.is_active(),
                _ => m.shift = b.is_active(),
            }
            mods.set(m);
            cap.grab_focus();
            r();
        });
    }
    let r = refresh.clone();
    command.connect_changed(move |_| r());
    let focus = gtk::EventControllerFocus::new();
    let r = refresh.clone();
    focus.connect_enter(move |_| r());
    let r = refresh.clone();
    focus.connect_leave(move |_| r());
    capture.add_controller(focus);

    let keyc = gtk::EventControllerKey::new();
    keyc.set_propagation_phase(gtk::PropagationPhase::Capture);
    let (k, mods2, toggles2, r) = (key.clone(), mods.clone(), toggles.clone(), refresh.clone());
    keyc.connect_key_pressed(move |_, keyval, keycode, state| {
        let name = keyval.name().map(|n| n.to_string()).unwrap_or_default();
        let pressed = keys::key_from_event(&name, keycode);
        if pressed.is_empty() {
            return glib::Propagation::Stop;
        }
        // Modifiers held while pressing count as well as the toggles.
        let mut m = mods2.get();
        m.sup |= state.contains(gdk::ModifierType::SUPER_MASK) || state.contains(gdk::ModifierType::META_MASK);
        m.ctrl |= state.contains(gdk::ModifierType::CONTROL_MASK);
        m.alt |= state.contains(gdk::ModifierType::ALT_MASK);
        m.shift |= state.contains(gdk::ModifierType::SHIFT_MASK);
        mods2.set(m);
        for (i, on) in [m.sup, m.ctrl, m.alt, m.shift].into_iter().enumerate() {
            toggles2[i].set_active(on);
        }
        *k.borrow_mut() = pressed;
        r();
        glib::Propagation::Stop
    });
    capture.add_controller(keyc);
    refresh();

    let dd = d.clone();
    cancel.connect_clicked(move |_| {
        dd.close();
    });
    let (c, dd, name2) = (ctx.clone(), d.clone(), name.clone());
    save.connect_clicked(move |_| {
        let combo = keys::combo(mods.get(), &key.borrow());
        let r = match &binding {
            None => c.backend.borrow_mut().add_binding(&combo, &name2.text(), &command.text()),
            Some(b) => c.backend.borrow_mut().move_binding(b, &combo),
        };
        c.notify(&r);
        if r.is_ok() {
            dd.close();
            c.reload();
        }
    });
    d.present(Some(&ctx.window));
    if add_mode {
        name.grab_focus();
    } else {
        capture.grab_focus();
    }
}
