//! System: screen, languages, updates. Power and idle live on the Power page.

use std::rc::Rc;

use adw::prelude::*;

use crate::i18n::{self, t};
use crate::system;
use crate::ui::widgets as w;
use crate::ui::Ctx;

struct Data {
    info: String,
    nightlight: bool,
    languages: Vec<system::Language>,
    language: String,
}

pub fn build(ctx: &Rc<Ctx>) -> gtk::Widget {
    w::async_page(
        ctx,
        || Data {
            info: system::system_info(),
            nightlight: system::nightlight(),
            languages: system::languages(),
            language: system::current_language(),
        },
        page,
    )
}

fn page(ctx: &Rc<Ctx>, d: Data) -> gtk::Widget {
    let p = w::page("", &d.info);

    let g = w::group(&p, &t("Screen"));
    let c = ctx.clone();
    g.add(&w::switch_row(&t("Night light"), &t("Warmer colors, less blue."), d.nightlight, move |on| {
        c.run_then(move || system::set_nightlight(on), |_| {})
    }));
    let c = ctx.clone();
    g.add(&w::button_row(&t("Do not disturb"), &t("Hide notifications."), &t("Toggle"), move || {
        c.run_then(|| system::omarchy_toggle("dnd"), |_| {})
    }));
    let c = ctx.clone();
    g.add(&w::button_row(&t("Bar"), "", &t("Show / hide"), move || c.run_then(|| system::omarchy_toggle("bar"), |_| {})));

    let g = w::group(&p, &t("Language"));
    // The app's own language: Omarchy's, or one of the catalogs.
    let mut app_names = vec![t("Same as Omarchy")];
    let mut app_codes: Vec<Option<String>> = vec![None];
    for l in &d.languages {
        app_names.push(l.name.clone());
        app_codes.push(Some(l.code.clone()));
    }
    if d.languages.is_empty() {
        for code in i18n::available() {
            app_names.push(code.to_owned());
            app_codes.push(Some(code.to_owned()));
        }
    }
    let ov = i18n::override_code();
    let sel = app_codes.iter().position(|c| *c == ov).unwrap_or(0);
    g.add(&w::combo_row(
        &t("Language of this app"),
        &t("Follows the Omarchy language unless you pick another one here."),
        &app_names,
        Some(sel),
        move |i| {
            // The language watcher rebuilds the window in the new language.
            i18n::set_override(app_codes[i].as_deref());
        },
    ));
    let names: Vec<String> = d.languages.iter().map(|l| l.name.clone()).collect();
    let codes: Vec<String> = d.languages.iter().map(|l| l.code.clone()).collect();
    let c = ctx.clone();
    g.add(&w::combo_row(
        &t("Omarchy language"),
        &t("The language of menus, the bar and notifications."),
        &names,
        codes.iter().position(|x| *x == d.language),
        move |i| {
            let code = codes[i].clone();
            c.run_then(move || system::set_language(&code), |_| {});
        },
    ));

    let g = w::group(&p, &t("Updates and files"));
    let c = ctx.clone();
    g.add(&w::button_row(&t("Update Omarchy"), &t("Opens a terminal that updates the system."), &t("Update"), move || {
        let r = crate::security::run_in_terminal("update");
        c.notify(&r);
    }));
    let lua = ctx.backend.borrow().store.lua_path.clone();
    let shown = crate::paths::tilde(&lua);
    g.add(&w::button_row(&t("Kerma's settings file"), &shown, &t("Open"), move || system::open_path(&lua)));
    p.upcast()
}
