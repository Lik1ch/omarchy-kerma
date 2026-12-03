//! System: screen, date and time, languages, updates. Power and idle live on the Power page.

use std::rc::Rc;

use adw::prelude::*;

use crate::i18n::{self, t, tf};
use crate::clock;
use crate::system;
use crate::ui::widgets as w;
use crate::ui::Ctx;

struct Data {
    info: String,
    nightlight: bool,
    languages: Vec<system::Language>,
    language: String,
    time: clock::TimeState,
    zones: Vec<String>,
    clock: Option<String>,
    examples: Vec<String>,
    snapshots: bool,
    systemd_boot: bool,
    hardware: crate::about::Hardware,
    updates: Vec<crate::about::Update>,
}

pub fn build(ctx: &Rc<Ctx>) -> gtk::Widget {
    w::async_page(
        ctx,
        || Data {
            info: system::system_info(),
            nightlight: system::nightlight(),
            languages: system::languages(),
            language: system::current_language(),
            time: clock::state(),
            zones: clock::zones(),
            clock: clock::clock_format(),
            examples: clock::FORMATS.iter().map(|(_, f)| clock::example(f)).collect(),
            snapshots: crate::snapshots::available(),
            systemd_boot: crate::snapshots::systemd_boot(),
            hardware: crate::about::hardware(),
            updates: crate::about::updates(10),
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

    let g = w::group(&p, &t("Date and time"));
    if !d.zones.is_empty() {
        let (c, zones) = (ctx.clone(), d.zones.clone());
        let labels: Vec<String> = d.zones.iter().map(|z| z.replace('_', " ")).collect();
        g.add(&w::combo_row(&t("Time zone"), "", &labels, d.zones.iter().position(|z| *z == d.time.zone), move |i| {
            let z = zones[i].clone();
            c.run_then(move || clock::set_zone(&z), |_| {});
        }));
    }
    let c = ctx.clone();
    let hint = if !d.time.ntp { String::new() } else if d.time.synced { t("Synchronized.") } else { t("Not synchronized yet.") };
    g.add(&w::switch_row(&t("Set the time automatically"), &hint, d.time.ntp, move |on| {
        c.run_then(move || clock::set_ntp(on), |_| {})
    }));
    if let Some(current) = &d.clock {
        let mut formats: Vec<String> = clock::FORMATS.iter().map(|(q, _)| q.to_string()).collect();
        let mut labels = d.examples.clone();
        if !formats.contains(current) {
            formats.push(current.clone());
            labels.push(tf("Own: %1", &[current]));
        }
        let c = ctx.clone();
        let sel = formats.iter().position(|f| f == current);
        g.add(&w::combo_row(&t("Clock on the bar"), "", &labels, sel, move |i| {
            let f = formats[i].clone();
            c.run_then(move || clock::set_clock_format(&f), |_| {});
        }));
    }

    capture_folders(ctx, &p);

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

    if d.snapshots {
        snapshots(ctx, &p, d.systemd_boot);
    }
    about(&p, &d.hardware, &d.updates);

    let g = w::group(&p, &t("Updates and files"));
    let c = ctx.clone();
    g.add(&w::button_row(&t("Update Omarchy"), &t("Opens a terminal that updates the system."), &t("Update"), move || {
        let r = crate::security::run_in_terminal("update");
        c.notify(&r);
    }));
    let lua = ctx.backend.borrow().store.lua_path.clone();
    let shown = crate::paths::tilde(&lua);
    g.add(&w::button_row(&t("Kerma's settings file"), &shown, &t("Open"), move || system::open_path(&lua)));
    transfer_row(ctx, &g);
    p.upcast()
}

/// Export to a file and import from one, to move the settings to another
/// computer.
fn transfer_row(ctx: &Rc<Ctx>, g: &adw::PreferencesGroup) {
    let r = w::row(&t("Move the settings to another computer"), &t("Everything set in Kerma, in one file. Omarchy's own settings, like the theme, are not in it."));
    let c = ctx.clone();
    r.add_suffix(&w::button(&t("Export…"), move || {
        let home = gtk::gio::File::for_path(std::env::var_os("HOME").unwrap_or_default());
        let dialog = gtk::FileDialog::builder().title(t("Export the settings")).initial_folder(&home).initial_name("kerma-settings.json").build();
        let c2 = c.clone();
        dialog.save(Some(&c.window), gtk::gio::Cancellable::NONE, move |res| {
            if let Some(path) = res.ok().and_then(|f| f.path()) {
                let r = c2.backend.borrow().export_settings(&path);
                c2.notify(&r);
            }
        });
    }));
    let c = ctx.clone();
    r.add_suffix(&w::button(&t("Import…"), move || {
        let dialog = gtk::FileDialog::builder().title(t("Import the settings")).build();
        let c2 = c.clone();
        dialog.open(Some(&c.window), gtk::gio::Cancellable::NONE, move |res| {
            let Some(path) = res.ok().and_then(|f| f.path()) else { return };
            let c3 = c2.clone();
            w::confirm(&c2, &t("Replace the settings?"), &t("Everything set in Kerma is replaced by the file's settings. The current ones are kept in a backup file."), &t("Import"), true, move || {
                let r = c3.backend.borrow_mut().import_settings(&path);
                c3.notify(&r);
                c3.reload();
            });
        });
    }));
    g.add(&r);
}

fn capture_folders(ctx: &Rc<Ctx>, p: &adw::PreferencesPage) {
    let g = w::group(p, &t("Screenshots and recordings"));
    for (key, title) in [("screenshots", t("Screenshots folder")), ("recordings", t("Screen recordings folder"))] {
        let (dir, chosen) = ctx.backend.borrow().capture_folder(key);
        let r = w::row(&title, &dir.to_string_lossy());
        let d2 = dir.clone();
        r.add_suffix(&w::icon_button("folder-open-symbolic", &t("Open"), move || {
            let _ = std::fs::create_dir_all(&d2);
            let _ = std::process::Command::new("xdg-open").arg(&d2).spawn();
        }));
        if chosen {
            let c = ctx.clone();
            r.add_suffix(&w::icon_button("edit-undo-symbolic", &t("Restore the default"), move || {
                let r = c.backend.borrow_mut().set_capture_folder(key, None);
                c.notify(&r);
                c.reload();
            }));
        }
        let c = ctx.clone();
        r.add_suffix(&w::button(&t("Choose…"), move || {
            let dialog = gtk::FileDialog::builder().title(t("Choose a folder")).initial_folder(&gtk::gio::File::for_path(&dir)).build();
            let c2 = c.clone();
            dialog.select_folder(Some(&c.window), gtk::gio::Cancellable::NONE, move |res| {
                if let Some(path) = res.ok().and_then(|f| f.path()) {
                    let r = c2.backend.borrow_mut().set_capture_folder(key, Some(&path.to_string_lossy()));
                    c2.notify(&r);
                    c2.reload();
                }
            });
        }));
        g.add(&r);
    }
}

/// Btrfs snapshots: one is made before every update; here one can be made
/// by hand, and the system taken back to one.
fn snapshots(ctx: &Rc<Ctx>, p: &adw::PreferencesPage, systemd_boot: bool) {
    use crate::snapshots as snap;
    let g = w::group(p, &t("System snapshots"));
    g.set_description(Some(&t("A copy of the system as it was. Omarchy makes one before every update; if something breaks, the system can go back to it. Your home folder is not touched.")));
    if let Some(n) = snap::booted_snapshot() {
        let c = ctx.clone();
        let r = w::button_row(&tf("Started from snapshot %1", &[&n.to_string()]), &t("Nothing is changed until you restore it. Restart to go back to the normal system."), &t("Keep this state"), move || {
            let r = snap::restore(Some(n));
            c.notify(&r);
        });
        r.add_css_class("search-hit");
        g.add(&r);
    }
    let c = ctx.clone();
    g.add(&w::button_row(&t("Make a snapshot now"), &t("Opens a terminal; it asks for your password."), &t("Create"), move || {
        let r = snap::create();
        c.notify(&r);
    }));
    if !systemd_boot {
        // Limine lists the snapshots in its boot menu and restores from there.
        let c = ctx.clone();
        g.add(&w::button_row(&t("Go back to a snapshot"), &t("Pick one in the boot menu when the computer starts, then restore it from there or here."), &t("Restore…"), move || {
            let r = snap::restore(None);
            c.notify(&r);
        }));
    }
    let list = adw::ExpanderRow::builder().title(t("Snapshots")).subtitle(t("Showing them asks for your password.")).build();
    let loaded = std::cell::Cell::new(false);
    let c = ctx.clone();
    list.connect_expanded_notify(move |e| {
        if !e.is_expanded() || loaded.replace(true) {
            return;
        }
        let (c2, e2) = (c.clone(), e.clone());
        c.bg(snap::list, move |r: Result<Vec<snap::Snapshot>, String>| match r {
            Err(err) => {
                e2.add_row(&w::row(&err, ""));
            }
            Ok(all) if all.is_empty() => e2.add_row(&w::row(&t("No snapshots yet"), "")),
            Ok(all) => {
                for s in all {
                    let row = w::row(&format!("#{} · {}", s.number, s.date), &s.description);
                    if systemd_boot {
                        let (c3, n) = (c2.clone(), s.number);
                        row.add_suffix(&w::button(&t("Start from it"), move || {
                            let r = snap::boot_into(n);
                            c3.notify(&r);
                        }));
                        let c3 = c2.clone();
                        row.add_suffix(&w::button(&t("Restore…"), move || {
                            let r = snap::restore(Some(n));
                            c3.notify(&r);
                        }));
                    }
                    e2.add_row(&row);
                }
            }
        });
    });
    g.add(&list);
}

fn about(p: &adw::PreferencesPage, hw: &crate::about::Hardware, updates: &[crate::about::Update]) {
    let g = w::group(p, &t("About this computer"));
    let mut facts: Vec<(String, String)> = Vec::new();
    if !hw.model.is_empty() {
        facts.push((t("Model"), hw.model.clone()));
    }
    facts.push((t("Processor"), hw.cpu.clone()));
    for gpu in &hw.gpus {
        facts.push((t("Graphics"), gpu.clone()));
    }
    facts.push((t("Memory"), tf("%1 GB", &[&hw.memory_gb.to_string()])));
    facts.push((t("Disk"), hw.disk.clone()));
    for (k, v) in facts.into_iter().filter(|f| !f.1.is_empty()) {
        let r = w::row(&k, "");
        let l = w::dim(&v);
        l.set_selectable(true);
        // A wrapped label asks for almost no width, so only long values wrap.
        let len = v.chars().count() as i32;
        l.set_wrap(len > 40);
        l.set_width_chars(len.min(40));
        l.set_max_width_chars(40);
        l.set_justify(gtk::Justification::Right);
        l.set_xalign(1.0);
        r.add_suffix(&l);
        g.add(&r);
    }
    if !updates.is_empty() {
        let g = w::group(p, &t("Recent updates"));
        for u in updates {
            let e = adw::ExpanderRow::builder().title(&u.date).subtitle(tf("%1 packages", &[&u.packages.len().to_string()])).build();
            // Long lists stay readable: one row of names and versions.
            let text: Vec<String> = u.packages.iter().map(|(n, v)| format!("{n}  {v}")).collect();
            let l = gtk::Label::new(Some(&text.join("\n")));
            l.set_xalign(0.0);
            l.set_selectable(true);
            l.add_css_class("dim-label");
            l.add_css_class("monospace");
            l.set_margin_top(8);
            l.set_margin_bottom(8);
            l.set_margin_start(12);
            l.set_margin_end(12);
            e.add_row(&l);
            g.add(&e);
        }
    }
}
