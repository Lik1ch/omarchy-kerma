//! Accessibility: a bigger pointer, the screen magnifier, text size and
//! high contrast.

use std::rc::Rc;

use adw::prelude::*;
use serde_json::json;

use crate::access::{self, CURSOR_SIZES, TEXT_SCALES};
use crate::i18n::{t, tf};
use crate::ui::widgets as w;
use crate::ui::Ctx;

struct Data {
    themes: Vec<String>,
    text: f64,
    contrast: bool,
}

pub fn build(ctx: &Rc<Ctx>) -> gtk::Widget {
    w::async_page(ctx, || Data { themes: access::cursor_themes(), text: access::text_scale(), contrast: access::high_contrast() }, page)
}

fn page(ctx: &Rc<Ctx>, d: Data) -> gtk::Widget {
    let p = w::page("", "");
    let (theme, size) = ctx.backend.borrow().cursor();

    let g = w::group(&p, &t("Pointer"));
    let mut sizes: Vec<i64> = CURSOR_SIZES.to_vec();
    if !sizes.contains(&size) {
        sizes.push(size);
        sizes.sort();
    }
    let labels: Vec<String> = sizes.iter().map(|s| if *s == 24 { tf("%1 (usual)", &[&s.to_string()]) } else { s.to_string() }).collect();
    let (c, th, sz) = (ctx.clone(), theme.clone(), sizes.clone());
    g.add(&w::combo_row(&t("Pointer size"), "", &labels, sizes.iter().position(|s| *s == size), move |i| {
        let r = c.backend.borrow_mut().set_cursor(&th, sz[i]);
        c.notify(&r);
    }));
    if d.themes.len() > 1 {
        let (c, themes) = (ctx.clone(), d.themes.clone());
        g.add(&w::combo_row(&t("Pointer style"), "", &d.themes, d.themes.iter().position(|x| *x == theme), move |i| {
            let r = c.backend.borrow_mut().set_cursor(&themes[i], size);
            c.notify(&r);
        }));
    }

    // The magnifier is for now, not for every login: the slider only
    // previews, like Super + Ctrl + Z does.
    let g = w::group(&p, &t("Screen magnifier"));
    g.set_description(Some(&t("Enlarges the screen around the pointer. Super + Ctrl + Z zooms in, Super + Ctrl + Alt + Z goes back.")));
    let zoom_now = ctx.backend.borrow().option_f64("cursor:zoom_factor", 1.0);
    let row = w::row(&t("Zoom"), "");
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 1.0, 5.0, 0.25);
    scale.set_value(zoom_now);
    scale.set_width_request(220);
    scale.set_valign(gtk::Align::Center);
    let value = gtk::Label::new(Some(&format!("{zoom_now:.2}×")));
    value.set_width_chars(6);
    value.add_css_class("numeric");
    let (c, vl) = (ctx.clone(), value.clone());
    scale.connect_value_changed(move |s| {
        let v = (s.value() * 4.0).round() / 4.0;
        vl.set_text(&format!("{v:.2}×"));
        c.backend.borrow().preview_option("cursor:zoom_factor", &json!(v));
    });
    let s2 = scale.clone();
    row.add_suffix(&scale);
    row.add_suffix(&value);
    row.add_suffix(&w::icon_button("zoom-original-symbolic", &t("Back to normal"), move || s2.set_value(1.0)));
    g.add(&row);

    let g = w::group(&p, &t("Text and contrast"));
    g.set_description(Some(&t("For GTK apps, Kerma included; other apps follow their own settings.")));
    let mut scales: Vec<f64> = TEXT_SCALES.to_vec();
    let known = scales.iter().any(|s| (s - d.text).abs() < 0.005);
    if !known {
        scales.push(d.text);
        scales.sort_by(|a, b| a.partial_cmp(b).unwrap());
    }
    let labels: Vec<String> = scales.iter().map(|s| format!("{}%", (s * 100.0).round())).collect();
    let c = ctx.clone();
    let sc = scales.clone();
    g.add(&w::combo_row(&t("Text size"), "", &labels, scales.iter().position(|s| (s - d.text).abs() < 0.005), move |i| {
        let v = sc[i];
        let c2 = c.clone();
        c.bg(move || access::set_text_scale(v), move |r| c2.notify(&r));
    }));
    let c = ctx.clone();
    g.add(&w::switch_row(&t("High contrast"), &t("Stronger borders and colors in GTK apps."), d.contrast, move |on| {
        let c2 = c.clone();
        c.bg(move || access::set_high_contrast(on), move |r| c2.notify(&r));
    }));
    p.upcast()
}
