//! The bar and plugins: what sits where on the bar, adding and removing
//! widgets, and installed plugins (switch on/off, update, remove, add).

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;

use crate::i18n::{t, tf};
use crate::plugins::{self, Plugin, Snapshot, PUT_SECTIONS, SECTIONS};
use crate::ui::widgets as w;
use crate::ui::Ctx;

pub fn build(ctx: &Rc<Ctx>) -> gtk::Widget {
    w::async_page(ctx, plugins::snapshot, page)
}

fn page(ctx: &Rc<Ctx>, snap: Snapshot) -> gtk::Widget {
    let p = w::page("", &t("The Omarchy bar and the plugins that add to it. Changes go through Omarchy's own commands."));
    if !snap.shell {
        let g = w::group(&p, "");
        g.add(&w::row(&t("The Omarchy shell is not answering"), &t("Bar changes need the shell running (omarchy-shell).")));
    }

    // ---- The bar, area by area ----
    let snap = Rc::new(snap);
    // Nothing to show without a layout (the shell isn't running and there
    // is no shell.json yet).
    let has_bar = snap.bar.iter().any(|(_, e)| !e.is_empty());
    for (si, (section, entries)) in snap.bar.iter().enumerate().filter(|_| has_bar) {
        let g = w::group(&p, &tf("Bar: %1", &[&plugins::section_name(section)]));
        if entries.is_empty() {
            g.add(&w::row(&t("Empty"), ""));
        }
        for (pos, e) in entries.iter().enumerate() {
            let r = w::row(&snap.name_of(&e.id), &e.id);
            let mv = |target_section: usize, target_index: usize, icon: &str, tip: String, enabled: bool| {
                let (c, id, from, fi) = (ctx.clone(), e.id.clone(), section.clone(), e.index);
                let to = SECTIONS[target_section].to_owned();
                let b = w::icon_button(icon, &tip, move || {
                    let (id, from, to) = (id.clone(), from.clone(), to.clone());
                    c.run(move || plugins::move_widget(&id, &from, fi, &to, target_index));
                });
                b.set_sensitive(enabled && snap.shell);
                b
            };
            let prev = (0..si).rev().find(|i| SECTIONS[*i] != "center");
            let next = (si + 1..SECTIONS.len()).find(|i| SECTIONS[*i] != "center");
            let n_prev = prev.map(|i| snap.bar[i].1.len()).unwrap_or(0);
            r.add_suffix(&mv(prev.unwrap_or(si), n_prev, "go-previous-symbolic", t("Move to the area on the left"), prev.is_some() && section != "center"));
            r.add_suffix(&mv(si, pos.saturating_sub(1), "go-up-symbolic", t("Move earlier"), pos > 0));
            r.add_suffix(&mv(si, pos + 1, "go-down-symbolic", t("Move later"), pos + 1 < entries.len()));
            r.add_suffix(&mv(next.unwrap_or(si), 0, "go-next-symbolic", t("Move to the area on the right"), next.is_some() && section != "center"));
            if let Some(pl) = snap.plugins.iter().find(|x| x.id == e.id) {
                if pl.can_disable {
                    let (c, pl) = (ctx.clone(), pl.clone());
                    r.add_suffix(&w::icon_button("list-remove-symbolic", &t("Remove from the bar"), move || {
                        let p2 = pl.clone();
                        c.run(move || plugins::disable(&p2));
                    }));
                }
            }
            g.add(&r);
        }
    }

    // ---- Adding a widget ----
    let addable: Vec<Plugin> = snap.plugins.iter().filter(|x| x.is_widget() && !x.in_bar).cloned().collect();
    if !addable.is_empty() {
        let g = w::group(&p, &t("Add to the bar"));
        let names: Vec<String> = addable.iter().map(|x| x.name.clone()).collect();
        let pick = Rc::new(Cell::new(0usize));
        let p2 = pick.clone();
        g.add(&w::combo_row(&t("Widget"), "", &names, Some(0), move |i| p2.set(i)));
        let sections: Vec<String> = PUT_SECTIONS.iter().map(|s| plugins::section_name(s)).collect();
        let where_ = Rc::new(Cell::new(PUT_SECTIONS.len() - 1));
        let w2 = where_.clone();
        let combo = w::combo_row(&t("Area"), "", &sections, Some(PUT_SECTIONS.len() - 1), move |i| w2.set(i));
        let c = ctx.clone();
        let b = w::button(&t("Add"), move || {
            let pl = addable[pick.get()].clone();
            let s = PUT_SECTIONS[where_.get()];
            c.run(move || plugins::enable(&pl, Some(s)));
        });
        b.add_css_class("suggested-action");
        combo.add_suffix(&b);
        g.add(&combo);
    }

    // ---- Installed plugins ----
    let g = w::group(&p, &t("Plugins"));
    let installed: Vec<&Plugin> = snap.plugins.iter().filter(|x| !x.first_party).collect();
    if installed.is_empty() {
        g.add(&w::row(&t("No plugins installed"), &crate::paths::tilde(&plugins::plugins_dir())));
    }
    for pl in installed {
        let mut sub = vec![];
        if !pl.version.is_empty() {
            sub.push(pl.version.clone());
        }
        if !pl.author.is_empty() {
            sub.push(pl.author.clone());
        }
        sub.push(pl.kinds.join(", "));
        let r = adw::ExpanderRow::builder()
            .title(gtk::glib::markup_escape_text(&pl.name))
            .subtitle(gtk::glib::markup_escape_text(&sub.join(" · ")))
            .build();
        let on = pl.enabled || pl.in_bar;
        let sw = gtk::Switch::builder().active(on).valign(gtk::Align::Center).sensitive(pl.can_disable || !on).build();
        let (c, plc) = (ctx.clone(), pl.clone());
        sw.connect_state_set(move |_, want| {
            let p2 = plc.clone();
            if want {
                let section = (!p2.default_section.is_empty()).then(|| p2.default_section.clone());
                c.run(move || plugins::enable(&p2, section.as_deref()));
            } else {
                c.run(move || plugins::disable(&p2));
            }
            gtk::glib::Propagation::Proceed
        });
        r.add_suffix(&sw);
        if !pl.description.is_empty() {
            let d = w::dim(&pl.description);
            d.set_margin_top(10);
            d.set_margin_bottom(10);
            d.set_margin_start(12);
            d.set_margin_end(12);
            r.add_row(&d);
        }
        let (c, plc) = (ctx.clone(), pl.clone());
        let actions = w::row(&pl.id, &pl.folder.as_deref().map(crate::paths::tilde).unwrap_or_default());
        actions.add_suffix(&w::button(&t("Update"), move || {
            let p2 = plc.clone();
            c.run(move || plugins::update(&p2));
        }));
        let (c, plc) = (ctx.clone(), pl.clone());
        let rm = w::button(&t("Remove"), move || {
            let (c2, p2) = (c.clone(), plc.clone());
            w::confirm(&c, &tf("Remove “%1”?", &[&plc.name]), &t("The plugin's folder is deleted."), &t("Remove"), true, move || {
                let p3 = p2.clone();
                c2.run(move || plugins::remove(&p3));
            });
        });
        rm.add_css_class("destructive-action");
        actions.add_suffix(&rm);
        r.add_row(&actions);
        g.add(&r);
    }
    let url = adw::EntryRow::builder().title(t("Add a plugin from a git address (https://…)")).show_apply_button(true).build();
    let c = ctx.clone();
    url.connect_apply(move |e| {
        let r = plugins::add_from_url(&e.text());
        c.notify(&r);
        if r.is_ok() {
            e.set_text("");
        }
    });
    g.add(&url);
    p.upcast()
}
