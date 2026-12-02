//! Rows the pages are made of. A Hyprland option row reads the value
//! Hyprland uses, saves through the Backend, and shows ↺ when Kerma has
//! changed it, to hand it back to the user's own files.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::glib;
use serde_json::Value;

use super::Ctx;
use crate::i18n::t;

pub fn page(title: &str, description: &str) -> adw::PreferencesPage {
    let p = adw::PreferencesPage::new();
    if !title.is_empty() || !description.is_empty() {
        let g = adw::PreferencesGroup::new();
        if !description.is_empty() {
            g.set_description(Some(description));
        }
        p.add(&g);
    }
    p
}

pub fn group(page: &adw::PreferencesPage, title: &str) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::builder().title(glib::markup_escape_text(title)).build();
    page.add(&g);
    g
}

pub fn label(text: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.set_wrap(true);
    l.set_xalign(0.0);
    l
}

pub fn dim(text: &str) -> gtk::Label {
    let l = label(text);
    l.add_css_class("dim-label");
    l
}

pub fn button(text: &str, f: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::with_label(text);
    b.set_valign(gtk::Align::Center);
    b.connect_clicked(move |_| f());
    b
}

pub fn icon_button(icon: &str, tooltip: &str, f: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::from_icon_name(icon);
    b.set_valign(gtk::Align::Center);
    b.add_css_class("flat");
    b.set_tooltip_text(Some(tooltip));
    b.connect_clicked(move |_| f());
    b
}

pub fn row(title: &str, subtitle: &str) -> adw::ActionRow {
    let r = adw::ActionRow::builder().title(glib::markup_escape_text(title)).build();
    if !subtitle.is_empty() {
        r.set_subtitle(&glib::markup_escape_text(subtitle));
    }
    r
}

pub fn button_row(title: &str, subtitle: &str, text: &str, f: impl Fn() + 'static) -> adw::ActionRow {
    let r = row(title, subtitle);
    r.add_suffix(&button(text, f));
    r
}

/// "On" in the accent color, or a dim "Off".
pub fn status(on: bool, on_text: &str, off_text: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(if on { on_text } else { off_text }));
    l.add_css_class(if on { "status-on" } else { "status-off" });
    l.set_valign(gtk::Align::Center);
    l
}

pub fn switch_row(title: &str, subtitle: &str, active: bool, f: impl Fn(bool) + 'static) -> adw::SwitchRow {
    let r = adw::SwitchRow::builder().title(glib::markup_escape_text(title)).active(active).build();
    if !subtitle.is_empty() {
        r.set_subtitle(&glib::markup_escape_text(subtitle));
    }
    r.connect_active_notify(move |r| f(r.is_active()));
    r
}

/// A drop-down; `f` gets the index picked.
pub fn combo_row(title: &str, subtitle: &str, items: &[String], selected: Option<usize>, f: impl Fn(usize) + 'static) -> adw::ComboRow {
    let model = gtk::StringList::new(&items.iter().map(String::as_str).collect::<Vec<_>>());
    let r = adw::ComboRow::builder().title(glib::markup_escape_text(title)).model(&model).build();
    if !subtitle.is_empty() {
        r.set_subtitle(&glib::markup_escape_text(subtitle));
    }
    if items.len() > 12 {
        r.set_enable_search(true);
    }
    r.set_selected(selected.map(|s| s as u32).unwrap_or(gtk::INVALID_LIST_POSITION));
    r.connect_selected_notify(move |r| {
        let s = r.selected();
        if s != gtk::INVALID_LIST_POSITION {
            f(s as usize);
        }
    });
    r
}

fn reset_button(ctx: &Rc<Ctx>, option: &str, after: impl Fn() + 'static) -> gtk::Button {
    let c = ctx.clone();
    let name = option.to_owned();
    let b = icon_button("edit-undo-symbolic", &t("Restore the default"), move || {
        let r = c.backend.borrow_mut().reset_option(&name);
        c.notify(&r);
        after();
    });
    b.set_visible(ctx.backend.borrow().is_overridden(option));
    b
}

/// A Hyprland option as a switch. `values` are what on and off are saved as
/// (true/false unless the option takes numbers).
pub fn option_switch(ctx: &Rc<Ctx>, g: &adw::PreferencesGroup, title: &str, option: &str, hint: &str, values: Option<(i64, i64)>) {
    let current = ctx.backend.borrow().option_bool(option);
    let r = adw::SwitchRow::builder().title(glib::markup_escape_text(title)).active(current).build();
    if !hint.is_empty() {
        r.set_subtitle(&glib::markup_escape_text(hint));
    }
    let quiet = Rc::new(Cell::new(false));
    let reset = {
        let (c, r2, q, name) = (ctx.clone(), r.clone(), quiet.clone(), option.to_owned());
        reset_button(ctx, option, move || {
            q.set(true);
            r2.set_active(c.backend.borrow().option_bool(&name));
            q.set(false);
            c.reload();
        })
    };
    r.add_suffix(&reset);
    r.add_suffix(&gtk::Separator::new(gtk::Orientation::Vertical));
    let (c, name, rb) = (ctx.clone(), option.to_owned(), reset.clone());
    r.connect_active_notify(move |r| {
        if quiet.get() {
            return;
        }
        let v = match values {
            Some((on, off)) => Value::from(if r.is_active() { on } else { off }),
            None => Value::Bool(r.is_active()),
        };
        let res = c.backend.borrow_mut().set_option(&name, v);
        c.notify(&res);
        rb.set_visible(c.backend.borrow().is_overridden(&name));
        if res.is_err() {
            quiet.set(true);
            r.set_active(c.backend.borrow().option_bool(&name));
            quiet.set(false);
        }
    });
    g.add(&r);
}

pub struct Slider {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub digits: u32,
    pub suffix: &'static str,
}

impl Slider {
    pub fn px(max: f64) -> Self {
        Slider { min: 0.0, max, step: 1.0, digits: 0, suffix: " px" }
    }
    pub fn range(min: f64, max: f64, step: f64, digits: u32) -> Self {
        Slider { min, max, step, digits, suffix: "" }
    }
}

fn suffix_text(s: &Slider) -> String {
    if s.suffix.trim().is_empty() {
        String::new()
    } else {
        format!(" {}", t(s.suffix.trim()))
    }
}

/// A Hyprland option as a slider: the change shows at once and is saved
/// when the slider rests.
pub fn option_slider(ctx: &Rc<Ctx>, g: &adw::PreferencesGroup, title: &str, option: &str, hint: &str, s: Slider) {
    let current = ctx.backend.borrow().option_f64(option, s.min);
    let r = row(title, hint);
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, s.min, s.max, s.step);
    scale.set_value(current);
    scale.set_digits(s.digits as i32);
    scale.set_draw_value(false);
    // A fixed width keeps every slider on a page lined up.
    scale.set_width_request(260);
    scale.set_valign(gtk::Align::Center);
    let value = gtk::Label::new(Some(&format!("{:.*}{}", s.digits as usize, current, suffix_text(&s))));
    value.set_width_chars(8);
    value.set_xalign(1.0);
    value.add_css_class("numeric");
    let reset = {
        let (c, sc, name, min) = (ctx.clone(), scale.clone(), option.to_owned(), s.min);
        reset_button(ctx, option, move || {
            sc.set_value(c.backend.borrow().option_f64(&name, min));
            c.reload();
        })
    };
    r.add_suffix(&scale);
    r.add_suffix(&value);
    r.add_suffix(&reset);
    let pending: Rc<Cell<Option<glib::SourceId>>> = Rc::new(Cell::new(None));
    let digits = s.digits;
    let suffix = suffix_text(&s);
    let (c, name) = (ctx.clone(), option.to_owned());
    scale.connect_value_changed(move |sc| {
        let v = sc.value();
        let json = if digits == 0 { Value::from(v.round() as i64) } else { Value::from((v * 1000.0).round() / 1000.0) };
        value.set_text(&format!("{:.*}{}", digits as usize, v, suffix));
        c.backend.borrow().preview_option(&name, &json);
        if let Some(id) = pending.take() {
            id.remove();
        }
        let (c2, name2, rb, p2) = (c.clone(), name.clone(), reset.clone(), pending.clone());
        pending.set(Some(glib::timeout_add_local_once(Duration::from_millis(500), move || {
            p2.set(None);
            let res = c2.backend.borrow_mut().set_option(&name2, json);
            c2.notify(&res);
            rb.set_visible(c2.backend.borrow().is_overridden(&name2));
        })));
    });
    g.add(&r);
}

/// A Hyprland option with a few named choices.
pub fn option_choice(ctx: &Rc<Ctx>, g: &adw::PreferencesGroup, title: &str, option: &str, hint: &str, choices: &[(Value, String)]) {
    let current = ctx.backend.borrow().option(option);
    let selected = choices.iter().position(|(v, _)| values_equal(v, &current));
    let names: Vec<String> = choices.iter().map(|(_, n)| n.clone()).collect();
    let values: Vec<Value> = choices.iter().map(|(v, _)| v.clone()).collect();
    let (c, name) = (ctx.clone(), option.to_owned());
    let r = combo_row(title, hint, &names, selected, move |i| {
        let res = c.backend.borrow_mut().set_option(&name, values[i].clone());
        c.notify(&res);
    });
    let c = ctx.clone();
    let reset = reset_button(ctx, option, move || c.reload());
    r.add_suffix(&reset);
    g.add(&r);
}

fn values_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Number(x), Value::Bool(y)) | (Value::Bool(y), Value::Number(x)) => (x.as_f64() != Some(0.0)) == *y,
        _ => a == b,
    }
}

/// Placeholder shown while a page loads its data in the background.
pub fn loading() -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 12);
    b.set_valign(gtk::Align::Center);
    b.set_halign(gtk::Align::Center);
    let s = gtk::Spinner::new();
    s.set_spinning(true);
    s.set_size_request(32, 32);
    b.append(&s);
    b.upcast()
}

/// Builds a page from data loaded off the main thread.
pub fn async_page<T: Send + 'static>(
    ctx: &Rc<Ctx>,
    load: impl FnOnce() -> T + Send + 'static,
    build: impl FnOnce(&Rc<Ctx>, T) -> gtk::Widget + 'static,
) -> gtk::Widget {
    let holder = adw::Bin::new();
    holder.set_child(Some(&loading()));
    let (c, h) = (ctx.clone(), holder.clone());
    ctx.bg(load, move |data| {
        // The page may have been left meanwhile.
        if h.root().is_some() {
            h.set_child(Some(&build(&c, data)));
        }
    });
    holder.upcast()
}

/// Asks before something that can't be undone; `f` runs on yes.
pub fn confirm(ctx: &Rc<Ctx>, heading: &str, body: &str, yes: &str, destructive: bool, f: impl Fn() + 'static) {
    let d = adw::AlertDialog::new(Some(heading), Some(body));
    d.add_response("cancel", &t("Cancel"));
    d.add_response("yes", yes);
    d.set_response_appearance("yes", if destructive { adw::ResponseAppearance::Destructive } else { adw::ResponseAppearance::Suggested });
    d.set_default_response(Some("cancel"));
    d.connect_response(None, move |_, r| {
        if r == "yes" {
            f();
        }
    });
    d.present(Some(&ctx.window));
}
