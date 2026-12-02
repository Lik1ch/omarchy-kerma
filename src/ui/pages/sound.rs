//! Sound: outputs and microphones, which one is used, volume and mute.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::glib;

use crate::i18n::t;
use crate::system::{self, AudioDevice};
use crate::ui::widgets as w;
use crate::ui::Ctx;

pub fn build(ctx: &Rc<Ctx>) -> gtk::Widget {
    w::async_page(ctx, || (system::audio_devices(true), system::audio_devices(false)), page)
}

fn page(ctx: &Rc<Ctx>, (sinks, sources): (Vec<AudioDevice>, Vec<AudioDevice>)) -> gtk::Widget {
    let p = w::page("", "");
    devices(ctx, &w::group(&p, &t("Output")), true, sinks);
    devices(ctx, &w::group(&p, &t("Input (microphones)")), false, sources);
    p.upcast()
}

fn devices(ctx: &Rc<Ctx>, g: &adw::PreferencesGroup, sink: bool, list: Vec<AudioDevice>) {
    if list.is_empty() {
        g.add(&w::row(&t("No devices found"), ""));
        return;
    }
    let mut first: Option<gtk::CheckButton> = None;
    for d in list {
        let in_use = if d.default { t("In use now") } else { String::new() };
        let r = w::row(&d.title, &in_use);
        let radio = gtk::CheckButton::new();
        radio.set_active(d.default);
        radio.set_tooltip_text(Some(&t("Use")));
        if let Some(f) = &first {
            radio.set_group(Some(f));
        } else {
            first = Some(radio.clone());
        }
        let (c, name) = (ctx.clone(), d.name.clone());
        radio.connect_toggled(move |b| {
            if b.is_active() {
                let n = name.clone();
                let c2 = c.clone();
                c.bg(move || system::set_default_audio(sink, &n), move |_| c2.reload());
            }
        });
        r.add_prefix(&radio);
        r.set_activatable_widget(Some(&radio));

        let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 1.0);
        scale.set_value(d.volume as f64);
        scale.set_width_request(200);
        scale.set_valign(gtk::Align::Center);
        scale.set_sensitive(!d.mute);
        let value = gtk::Label::new(Some(&format!("{}%", d.volume)));
        value.set_width_chars(5);
        value.add_css_class("numeric");
        let pending: Rc<Cell<Option<glib::SourceId>>> = Rc::new(Cell::new(None));
        let (c, name, vl) = (ctx.clone(), d.name.clone(), value.clone());
        scale.connect_value_changed(move |s| {
            let v = s.value().round() as i64;
            vl.set_text(&format!("{v}%"));
            if let Some(id) = pending.take() {
                id.remove();
            }
            let (c2, n, p2) = (c.clone(), name.clone(), pending.clone());
            pending.set(Some(glib::timeout_add_local_once(Duration::from_millis(80), move || {
                p2.set(None);
                c2.bg(move || system::set_audio_volume(sink, &n, v), |_| {});
            })));
        });
        let (c, name, mute) = (ctx.clone(), d.name.clone(), d.mute);
        let mute_button = w::icon_button(
            if d.mute { "audio-volume-muted-symbolic" } else { "audio-volume-high-symbolic" },
            &if d.mute { t("Unmute") } else { t("Mute") },
            move || {
                let n = name.clone();
                let c2 = c.clone();
                c.bg(move || system::set_audio_mute(sink, &n, !mute), move |_| c2.reload());
            },
        );
        r.add_suffix(&mute_button);
        r.add_suffix(&scale);
        r.add_suffix(&value);
        g.add(&r);
    }
}
