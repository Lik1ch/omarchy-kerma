//! Sound: outputs and microphones, which one is used, volume and mute; the
//! programs playing sound, each with its own volume and output; and how
//! each sound card works (a Bluetooth headset: good sound or a microphone).

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gio, glib};

use crate::i18n::t;
use crate::system::{self, AudioCard, AudioDevice, AudioStream};
use crate::ui::widgets as w;
use crate::ui::Ctx;

type Data = (Vec<AudioDevice>, Vec<AudioDevice>, Vec<AudioStream>, Vec<AudioCard>);

pub fn build(ctx: &Rc<Ctx>) -> gtk::Widget {
    w::async_page(
        ctx,
        || (system::audio_devices(true), system::audio_devices(false), system::audio_streams(), system::audio_cards()),
        page,
    )
}

fn page(ctx: &Rc<Ctx>, (sinks, sources, streams, cards): Data) -> gtk::Widget {
    let p = w::page("", "");
    devices(ctx, &w::group(&p, &t("Output")), true, &sinks);
    apps(ctx, &w::group(&p, &t("Apps")), &streams, &sinks);
    devices(ctx, &w::group(&p, &t("Input (microphones)")), false, &sources);
    if !cards.is_empty() {
        profiles(ctx, &w::group(&p, &t("Sound cards and headsets")), &cards);
    }
    watch_streams(ctx, &p, signature(&streams));
    p.upcast()
}

/// Programs start and stop playing while the page is open: look again every
/// two seconds and rebuild when the set of programs changes.
fn signature(streams: &[AudioStream]) -> Vec<(u64, u64)> {
    streams.iter().map(|s| (s.index, s.sink)).collect()
}

fn watch_streams(ctx: &Rc<Ctx>, page: &adw::PreferencesPage, known: Vec<(u64, u64)>) {
    let (c, p) = (ctx.clone(), page.downgrade());
    let busy = Rc::new(Cell::new(false));
    glib::timeout_add_local(Duration::from_secs(2), move || {
        let Some(p) = p.upgrade() else { return glib::ControlFlow::Break };
        if p.root().is_none() {
            return glib::ControlFlow::Break;
        }
        if busy.replace(true) {
            return glib::ControlFlow::Continue;
        }
        let (c, known, busy, p) = (c.clone(), known.clone(), busy.clone(), p.downgrade());
        glib::spawn_future_local(async move {
            let now = gio::spawn_blocking(|| signature(&system::audio_streams())).await;
            busy.set(false);
            if let (Ok(now), Some(p)) = (now, p.upgrade()) {
                if now != known && p.root().is_some() {
                    c.reload();
                }
            }
        });
        glib::ControlFlow::Continue
    });
}

/// A volume slider with its value and a mute button, added to the row.
fn volume(r: &adw::ActionRow, level: i64, mute: bool, set: impl Fn(i64) + 'static, toggle_mute: impl Fn() + 'static) {
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 1.0);
    scale.set_value(level as f64);
    scale.set_width_request(200);
    scale.set_valign(gtk::Align::Center);
    scale.set_sensitive(!mute);
    let value = gtk::Label::new(Some(&format!("{level}%")));
    value.set_width_chars(5);
    value.add_css_class("numeric");
    let pending: Rc<Cell<Option<glib::SourceId>>> = Rc::new(Cell::new(None));
    let set = Rc::new(set);
    let vl = value.clone();
    scale.connect_value_changed(move |s| {
        let v = s.value().round() as i64;
        vl.set_text(&format!("{v}%"));
        if let Some(id) = pending.take() {
            id.remove();
        }
        let (set, p2) = (set.clone(), pending.clone());
        pending.set(Some(glib::timeout_add_local_once(Duration::from_millis(80), move || {
            p2.set(None);
            set(v);
        })));
    });
    let mute_button = w::icon_button(
        if mute { "audio-volume-muted-symbolic" } else { "audio-volume-high-symbolic" },
        &if mute { t("Unmute") } else { t("Mute") },
        toggle_mute,
    );
    r.add_suffix(&mute_button);
    r.add_suffix(&scale);
    r.add_suffix(&value);
}

fn devices(ctx: &Rc<Ctx>, g: &adw::PreferencesGroup, sink: bool, list: &[AudioDevice]) {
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

        let (c, n1, n2, mute) = (ctx.clone(), d.name.clone(), d.name.clone(), d.mute);
        let c1 = ctx.clone();
        volume(
            &r,
            d.volume,
            d.mute,
            move |v| {
                let n = n1.clone();
                c1.bg(move || system::set_audio_volume(sink, &n, v), |_| {});
            },
            move || {
                let n = n2.clone();
                let c2 = c.clone();
                c.bg(move || system::set_audio_mute(sink, &n, !mute), move |_| c2.reload());
            },
        );
        g.add(&r);
    }
}

fn apps(ctx: &Rc<Ctx>, g: &adw::PreferencesGroup, streams: &[AudioStream], sinks: &[AudioDevice]) {
    g.set_description(Some(&t("Programs playing sound now. Each one has its own volume and can play through its own output.")));
    if streams.is_empty() {
        g.add(&w::row(&t("No program is playing sound now"), ""));
        return;
    }
    for s in streams {
        let output = sinks.iter().find(|d| d.index == s.sink).map(|d| d.title.clone()).unwrap_or_default();
        let subtitle = [s.detail.clone(), output].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");
        let r = w::row(&s.title, &subtitle);
        let icon = gtk::Image::from_icon_name(if s.icon.is_empty() { "audio-x-generic-symbolic" } else { &s.icon });
        icon.set_pixel_size(32);
        r.add_prefix(&icon);

        if sinks.len() > 1 {
            // A small menu of outputs: a drop-down with long device names
            // would squeeze the program's name.
            let list = gtk::Box::new(gtk::Orientation::Vertical, 2);
            let popover = gtk::Popover::new();
            let mut first: Option<gtk::CheckButton> = None;
            for d in sinks {
                let b = gtk::CheckButton::with_label(&d.title);
                b.set_active(d.index == s.sink);
                if let Some(f) = &first {
                    b.set_group(Some(f));
                } else {
                    first = Some(b.clone());
                }
                let (c, index, target, pop) = (ctx.clone(), s.index, d.name.clone(), popover.downgrade());
                b.connect_toggled(move |b| {
                    if b.is_active() {
                        if let Some(p) = pop.upgrade() {
                            p.popdown();
                        }
                        let (c2, target) = (c.clone(), target.clone());
                        c.bg(move || system::move_stream(index, &target), move |_| c2.reload());
                    }
                });
                list.append(&b);
            }
            popover.set_child(Some(&list));
            let mb = gtk::MenuButton::builder().icon_name("audio-speakers-symbolic").popover(&popover).valign(gtk::Align::Center).build();
            mb.add_css_class("flat");
            mb.set_tooltip_text(Some(&t("Play through")));
            r.add_suffix(&mb);
        }

        let (c, c1, index, mute) = (ctx.clone(), ctx.clone(), s.index, s.mute);
        volume(
            &r,
            s.volume,
            s.mute,
            move |v| c1.bg(move || system::set_stream_volume(index, v), |_| {}),
            move || {
                let c2 = c.clone();
                c.bg(move || system::set_stream_mute(index, !mute), move |_| c2.reload());
            },
        );
        g.add(&r);
    }
}

fn profiles(ctx: &Rc<Ctx>, g: &adw::PreferencesGroup, cards: &[AudioCard]) {
    let about = t("How each device works. A Bluetooth headset either plays high-quality sound or works as a headset with a microphone, not both at once.");
    g.set_description(Some(&about));
    for card in cards {
        let names: Vec<String> = card.profiles.iter().map(|p| if p.0 == "off" { t("Off") } else { p.1.clone() }).collect();
        let current = card.profiles.iter().position(|p| p.0 == card.active);
        let subtitle = if card.bluetooth { t("Bluetooth") } else { String::new() };
        let (c, name, list) = (ctx.clone(), card.name.clone(), card.profiles.clone());
        let r = w::combo_row(&card.title, &subtitle, &names, current, move |i| {
            let Some((profile, _)) = list.get(i).cloned() else { return };
            let n = name.clone();
            c.run(move || system::set_card_profile(&n, &profile));
        });
        g.add(&r);
    }
}
