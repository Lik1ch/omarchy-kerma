//! Appearance: theme, font, wallpaper, and how windows look and behave.

use std::rc::Rc;

use adw::prelude::*;

use crate::i18n::t;
use crate::system;
use crate::ui::widgets::{self as w, Slider};
use crate::ui::Ctx;

struct Data {
    themes: Vec<String>,
    theme: String,
    fonts: Vec<String>,
    font: String,
}

pub fn build(ctx: &Rc<Ctx>) -> gtk::Widget {
    w::async_page(
        ctx,
        || Data { themes: system::themes(), theme: system::current_theme(), fonts: system::fonts(), font: system::current_font() },
        page,
    )
}

fn page(ctx: &Rc<Ctx>, d: Data) -> gtk::Widget {
    let p = w::page(
        "",
        &t("Theme, font, wallpaper and window behavior. Sliders show the change at once and save it when you let go."),
    );

    let g = w::group(&p, &t("Theme"));
    let c = ctx.clone();
    let themes = d.themes.clone();
    g.add(&w::combo_row(
        &t("Omarchy theme"),
        &t("Colors of the whole desktop, terminals and apps."),
        &d.themes,
        d.themes.iter().position(|x| *x == d.theme),
        move |i| {
            let name = themes[i].clone();
            let c2 = c.clone();
            c.run_then(move || system::set_theme(&name), move |_| c2.apply_theme());
        },
    ));
    let c = ctx.clone();
    let fonts = d.fonts.clone();
    g.add(&w::combo_row(&t("Font"), &t("The system monospace font."), &d.fonts, d.fonts.iter().position(|x| *x == d.font), move |i| {
        let name = fonts[i].clone();
        let c2 = c.clone();
        c.run_then(move || system::set_font(&name), move |_| c2.apply_theme());
    }));
    let r = w::row(&t("Wallpaper"), "");
    let c = ctx.clone();
    r.add_suffix(&w::button(&t("Next"), move || c.run_then(system::next_background, |_| {})));
    r.add_suffix(&w::button(&t("Choose…"), system::open_background_switcher));
    g.add(&r);

    let g = w::group(&p, &t("Windows"));
    w::option_slider(ctx, &g, &t("Gap between windows"), "general:gaps_in", "", Slider::px(30.0));
    w::option_slider(ctx, &g, &t("Gap at the screen edges"), "general:gaps_out", "", Slider::px(60.0));
    w::option_slider(ctx, &g, &t("Border width"), "general:border_size", "", Slider::px(10.0));
    w::option_slider(ctx, &g, &t("Corner rounding"), "decoration:rounding", "", Slider::px(30.0));

    let g = w::group(&p, &t("Transparency and effects"));
    w::option_slider(ctx, &g, &t("Opacity of the focused window"), "decoration:active_opacity", "", Slider::range(0.5, 1.0, 0.01, 2));
    w::option_slider(ctx, &g, &t("Opacity of other windows"), "decoration:inactive_opacity", "", Slider::range(0.5, 1.0, 0.01, 2));
    w::option_switch(ctx, &g, &t("Dim unfocused windows"), "decoration:dim_inactive", "", None);
    w::option_slider(ctx, &g, &t("Dimming strength"), "decoration:dim_strength", "", Slider::range(0.0, 0.6, 0.01, 2));
    w::option_switch(ctx, &g, &t("Blur behind transparent windows"), "decoration:blur:enabled", "", None);
    w::option_slider(ctx, &g, &t("Blur strength"), "decoration:blur:size", "", Slider::range(1.0, 20.0, 1.0, 0));
    w::option_switch(ctx, &g, &t("Shadows"), "decoration:shadow:enabled", "", None);
    w::option_switch(ctx, &g, &t("Animations"), "animations:enabled", &t("Turn off on a slow graphics card."), None);

    let g = w::group(&p, &t("Behavior"));
    w::option_switch(ctx, &g, &t("Focus follows the mouse"), "input:follow_mouse", &t("The window under the pointer becomes focused."), Some((1, 0)));
    w::option_switch(ctx, &g, &t("Hide the pointer while typing"), "cursor:hide_on_key_press", "", None);
    w::option_switch(ctx, &g, &t("Pressing a workspace key again goes back to the previous workspace"), "binds:workspace_back_and_forth", "", None);
    w::option_switch(ctx, &g, &t("Variable refresh rate (VRR)"), "misc:vrr", &t("Smoother games on displays that support FreeSync or G-Sync."), Some((1, 0)));
    p.upcast()
}
