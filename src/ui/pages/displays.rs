//! Displays: drag them where they stand on the desk, pick a mode, scale and
//! rotation. Changes apply at once and go back by themselves after 15
//! seconds unless kept, in case the picture is lost. A layout can be kept
//! as a profile that comes back by itself with the same displays.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::glib;

use crate::i18n::{t, tf};
use crate::monitors::{snap, Monitor};
use crate::ui::widgets as w;
use crate::ui::Ctx;

struct State {
    cfgs: RefCell<Vec<Monitor>>,
    original: Vec<Monitor>,
    selected: Cell<usize>,
}

pub fn build(ctx: &Rc<Ctx>) -> gtk::Widget {
    let monitors = ctx.backend.borrow().monitors();
    let p = w::page("", &t("Drag the displays to arrange them. Settings are remembered for each display, whichever port it is plugged into."));
    if monitors.is_empty() {
        let g = w::group(&p, "");
        g.add(&w::row(&t("No displays found"), &t("Hyprland is not running")));
        return p.upcast();
    }
    let st = Rc::new(State { original: monitors.clone(), cfgs: RefCell::new(monitors), selected: Cell::new(0) });

    let g = w::group(&p, "");
    let canvas = gtk::DrawingArea::new();
    canvas.set_content_height(260);
    canvas.add_css_class("monitor-canvas");
    canvas.add_css_class("card");
    g.add(&canvas);

    let settings = adw::PreferencesGroup::new();
    p.add(&settings);
    let actions = adw::PreferencesGroup::new();
    p.add(&actions);

    // Layout scale: logical pixels → canvas pixels, and the offset.
    let geometry = {
        let st = st.clone();
        move |w: f64, h: f64| {
            let cfgs = st.cfgs.borrow();
            let shown: Vec<&Monitor> = cfgs.iter().filter(|c| c.shown()).collect();
            let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for c in &shown {
                let (lw, lh) = c.logical();
                x0 = x0.min(c.x as f64);
                y0 = y0.min(c.y as f64);
                x1 = x1.max(c.x as f64 + lw);
                y1 = y1.max(c.y as f64 + lh);
            }
            if shown.is_empty() {
                return (1.0, 0.0, 0.0, 0.0, 0.0);
            }
            // Room around for dragging a display past the others.
            let (bw, bh) = ((x1 - x0) * 1.6, (y1 - y0) * 1.6);
            let s = ((w - 24.0) / bw).min((h - 24.0) / bh);
            let ox = (w - (x1 - x0) * s) / 2.0 - x0 * s;
            let oy = (h - (y1 - y0) * s) / 2.0 - y0 * s;
            (s, ox, oy, x0, y0)
        }
    };
    let geometry = Rc::new(geometry);

    {
        let (st, geo) = (st.clone(), geometry.clone());
        let accent = crate::theme::load()
            .map
            .get("accent")
            .and_then(|a| gtk::gdk::RGBA::parse(a.as_str()).ok())
            .unwrap_or_else(|| gtk::gdk::RGBA::new(0.21, 0.52, 0.89, 1.0));
        canvas.set_draw_func(move |area, cr, w, h| {
            let (s, ox, oy, _, _) = geo(w as f64, h as f64);
            let fg = area.color();
            for (i, c) in st.cfgs.borrow().iter().enumerate() {
                if !c.shown() {
                    continue;
                }
                let (lw, lh) = c.logical();
                let (x, y, rw, rh) = (ox + c.x as f64 * s, oy + c.y as f64 * s, lw * s, lh * s);
                let sel = i == st.selected.get();
                let col = if sel { accent } else { fg };
                cr.set_source_rgba(col.red() as f64, col.green() as f64, col.blue() as f64, if sel { 0.28 } else { 0.10 });
                cr.rectangle(x + 2.0, y + 2.0, rw - 4.0, rh - 4.0);
                let _ = cr.fill_preserve();
                cr.set_source_rgba(col.red() as f64, col.green() as f64, col.blue() as f64, 0.9);
                cr.set_line_width(if sel { 2.5 } else { 1.0 });
                let _ = cr.stroke();
                let layout = area.create_pango_layout(Some(&format!("{}\n{}", c.name, c.mode.split('@').next().unwrap_or(""))));
                layout.set_alignment(gtk::pango::Alignment::Center);
                let (tw, th) = layout.pixel_size();
                cr.set_source_rgba(fg.red() as f64, fg.green() as f64, fg.blue() as f64, 1.0);
                cr.move_to(x + (rw - tw as f64) / 2.0, y + (rh - th as f64) / 2.0);
                pangocairo::functions::show_layout(cr, &layout);
            }
        });
    }

    type Refill = Rc<RefCell<Option<Box<dyn Fn()>>>>;
    let fill_settings: Refill = Rc::new(RefCell::new(None));
    // Clicking selects; dragging moves and snaps to the nearest edge.
    let drag = gtk::GestureDrag::new();
    let start: Rc<Cell<(f64, f64, i64, i64)>> = Rc::new(Cell::new((0.0, 0.0, 0, 0)));
    {
        let (st, geo, cv, start, fs) = (st.clone(), geometry.clone(), canvas.clone(), start.clone(), fill_settings.clone());
        drag.connect_drag_begin(move |_, x, y| {
            let (s, ox, oy, _, _) = geo(cv.width() as f64, cv.height() as f64);
            let hit = st.cfgs.borrow().iter().position(|c| {
                let (lw, lh) = c.logical();
                let (rx, ry) = (ox + c.x as f64 * s, oy + c.y as f64 * s);
                c.shown() && x >= rx && x <= rx + lw * s && y >= ry && y <= ry + lh * s
            });
            if let Some(i) = hit {
                st.selected.set(i);
                let c = &st.cfgs.borrow()[i];
                start.set((x, y, c.x, c.y));
                if let Some(f) = fs.borrow().as_ref() {
                    f();
                }
            }
            cv.queue_draw();
        });
    }
    {
        let (st, geo, cv, start) = (st.clone(), geometry.clone(), canvas.clone(), start.clone());
        drag.connect_drag_update(move |_, dx, dy| {
            let (s, ..) = geo(cv.width() as f64, cv.height() as f64);
            let (_, _, x0, y0) = start.get();
            let i = st.selected.get();
            let mut cfgs = st.cfgs.borrow_mut();
            cfgs[i].x = x0 + (dx / s).round() as i64;
            cfgs[i].y = y0 + (dy / s).round() as i64;
            drop(cfgs);
            cv.queue_draw();
        });
    }
    {
        let (st, cv) = (st.clone(), canvas.clone());
        drag.connect_drag_end(move |_, dx, dy| {
            if dx.abs() < 2.0 && dy.abs() < 2.0 {
                return;
            }
            let i = st.selected.get();
            let mut cfgs = st.cfgs.borrow_mut();
            let (x, y) = (cfgs[i].x as f64, cfgs[i].y as f64);
            snap(&mut cfgs, i, x, y);
            drop(cfgs);
            cv.queue_draw();
        });
    }
    canvas.add_controller(drag);

    // Settings of the selected display.
    let rows: Rc<RefCell<Vec<gtk::Widget>>> = Rc::new(RefCell::new(Vec::new()));
    let fill = {
        let (st, settings, rows, cv) = (st.clone(), settings.clone(), rows.clone(), canvas.clone());
        move || {
            for r in rows.borrow_mut().drain(..) {
                settings.remove(&r);
            }
            let i = st.selected.get();
            let c = st.cfgs.borrow()[i].clone();
            settings.set_title(&glib::markup_escape_text(&if c.model.is_empty() { c.name.clone() } else { format!("{} · {}", c.name, c.model) }));
            settings.set_description(Some(&c.description));
            let add = |wd: gtk::Widget| {
                settings.add(&wd);
                rows.borrow_mut().push(wd);
            };
            let (s2, cv2) = (st.clone(), cv.clone());
            add(w::switch_row(&t("On"), "", !c.disabled, move |on| {
                s2.cfgs.borrow_mut()[i].disabled = !on;
                cv2.queue_draw();
            }).upcast());
            let (s2, cv2) = (st.clone(), cv.clone());
            let modes = c.modes.clone();
            add(w::combo_row(&t("Resolution and refresh rate"), "", &c.modes.iter().map(|m| { let (res, hz) = m.split_once('@').unwrap_or((m, "")); format!("{res} · {}", tf("%1 Hz", &[hz])) }).collect::<Vec<_>>(),
                c.modes.iter().position(|m| *m == c.mode), move |k| {
                    s2.cfgs.borrow_mut()[i].mode = modes[k].clone();
                    cv2.queue_draw();
                }).upcast());
            let scales = [1.0, 1.25, 1.333333, 1.5, 1.6, 1.666667, 1.75, 2.0, 2.5, 3.0];
            let labels: Vec<String> = scales.iter().map(|s| format!("{}%", (s * 100.0_f64).round())).collect();
            let pos = scales.iter().position(|s| (s - c.scale).abs() < 0.01);
            let (s2, cv2) = (st.clone(), cv.clone());
            add(w::combo_row(&t("Scale"), &t("Interface size. Fractional values are supported."), &labels, pos, move |k| {
                s2.cfgs.borrow_mut()[i].scale = scales[k];
                cv2.queue_draw();
            }).upcast());
            let rot = vec![t("Normal"), t("90°"), t("180°"), t("270°"), t("Flipped"), t("Flipped 90°"), t("Flipped 180°"), t("Flipped 270°")];
            let (s2, cv2) = (st.clone(), cv.clone());
            add(w::combo_row(&t("Rotation"), "", &rot, Some(c.transform.clamp(0, 7) as usize), move |k| {
                s2.cfgs.borrow_mut()[i].transform = k as i64;
                cv2.queue_draw();
            }).upcast());
            let others: Vec<String> = st.cfgs.borrow().iter().filter(|o| o.name != c.name && o.mirror.is_empty()).map(|o| o.name.clone()).collect();
            if !others.is_empty() {
                let mut labels = vec![t("Its own picture")];
                labels.extend(others.iter().cloned());
                let (s2, cv2, o2) = (st.clone(), cv.clone(), others.clone());
                add(w::combo_row(&t("Show a copy of"), &t("Mirroring: the same picture as on another display."), &labels,
                    Some(others.iter().position(|o| *o == c.mirror).map(|k| k + 1).unwrap_or(0)), move |k| {
                        s2.cfgs.borrow_mut()[i].mirror = if k == 0 { String::new() } else { o2[k - 1].clone() };
                        cv2.queue_draw();
                    }).upcast());
            }
            let s2 = st.clone();
            add(w::switch_row(&t("10-bit color"), &t("Smoother gradients, if the display and cable support it."), c.ten_bit || c.hdr, move |on| {
                s2.cfgs.borrow_mut()[i].ten_bit = on;
            }).upcast());
            let s2 = st.clone();
            add(w::switch_row(&t("HDR"), &t("For HDR displays. Turns on 10-bit color; some apps may look washed out."), c.hdr, move |on| {
                s2.cfgs.borrow_mut()[i].hdr = on;
            }).upcast());
            let vrr = vec![t("As for all displays"), t("Off"), t("On"), t("Only for fullscreen windows")];
            let s2 = st.clone();
            add(w::combo_row(&t("Variable refresh rate"), &t("Adaptive Sync, FreeSync or G-Sync: smoother games, if the display supports it."), &vrr,
                Some((c.vrr + 1).clamp(0, 3) as usize), move |k| {
                    s2.cfgs.borrow_mut()[i].vrr = k as i64 - 1;
                }).upcast());
        }
    };
    fill();
    *fill_settings.borrow_mut() = Some(Box::new(fill));

    let r = w::row(&t("Apply the changes"), &t("You'll have 15 seconds to keep them."));
    let (c, s2) = (ctx.clone(), st.clone());
    let apply = w::button(&t("Apply"), move || {
        let cfgs = s2.cfgs.borrow().clone();
        if cfgs == s2.original {
            c.toast(&t("Nothing changed"), false);
            return;
        }
        let r = c.backend.borrow_mut().preview_monitors(&cfgs);
        if r.is_err() {
            c.notify(&r);
            return;
        }
        keep_dialog(&c, cfgs);
    });
    apply.add_css_class("suggested-action");
    r.add_suffix(&apply);
    let c = ctx.clone();
    r.add_suffix(&w::button(&t("Discard changes"), move || c.reload()));
    actions.add(&r);
    if ctx.backend.borrow().has_monitor_overrides() {
        let c = ctx.clone();
        actions.add(&w::button_row(&t("Use my files"), &t("Forget the display settings made here."), &t("Reset"), move || {
            let r = c.backend.borrow_mut().reset_monitors();
            c.notify(&r);
            c.reload();
        }));
    }
    profiles(ctx, &p, &st);
    p.upcast()
}

fn profiles(ctx: &Rc<Ctx>, p: &adw::PreferencesPage, st: &Rc<State>) {
    let g = w::group(p, &t("Profiles"));
    g.set_description(Some(&t("A profile keeps the layout for a set of displays, like “at home” or “at work”, and comes back by itself when exactly those displays are plugged in. A built-in screen it turns off comes back when they are unplugged.")));
    let list = ctx.backend.borrow().monitor_profiles();
    let active = crate::monitors::matching_profile(&list, &st.original);
    for (i, pr) in list.iter().enumerate() {
        let r = w::row(&pr.name, &pr.displays.join(", "));
        if active == Some(i) {
            r.add_suffix(&w::status(true, &t("Active"), ""));
        }
        let c = ctx.clone();
        let name = pr.name.clone();
        r.add_suffix(&w::icon_button("user-trash-symbolic", &t("Remove"), move || {
            let c2 = c.clone();
            w::confirm(&c, &tf("Remove the profile “%1”?", &[&name]), &t("The displays keep the settings they have now."), &t("Remove"), true, move || {
                let r = c2.backend.borrow_mut().remove_monitor_profile(i);
                c2.notify(&r);
                c2.reload();
            });
        }));
        g.add(&r);
    }
    let entry = adw::EntryRow::builder().title(t("Save the current layout as a profile named…")).show_apply_button(true).build();
    let (c, s2) = (ctx.clone(), st.clone());
    entry.connect_apply(move |e| {
        if *s2.cfgs.borrow() != s2.original {
            c.toast(&t("Apply and keep the changes first."), false);
            return;
        }
        let r = c.backend.borrow_mut().save_monitor_profile(&e.text(), &s2.original);
        let ok = r.is_ok();
        c.notify(&r);
        if ok {
            c.reload();
        }
    });
    g.add(&entry);
}

fn keep_dialog(ctx: &Rc<Ctx>, cfgs: Vec<Monitor>) {
    let left = Rc::new(Cell::new(15));
    let d = adw::AlertDialog::new(Some(&t("Keep these settings?")), Some(&tf("If the picture is broken, do nothing: the previous settings come back in %1 s.", &["15"])));
    d.add_response("revert", &t("Revert"));
    d.add_response("keep", &t("Keep"));
    d.set_response_appearance("keep", adw::ResponseAppearance::Suggested);
    d.set_default_response(Some("revert"));
    d.set_close_response("revert");
    let decided = Rc::new(Cell::new(false));
    let (dd, l, dec) = (d.clone(), left.clone(), decided.clone());
    glib::timeout_add_local(Duration::from_secs(1), move || {
        if dec.get() {
            return glib::ControlFlow::Break;
        }
        l.set(l.get() - 1);
        if l.get() <= 0 {
            dd.close();
            return glib::ControlFlow::Break;
        }
        dd.set_body(&tf("If the picture is broken, do nothing: the previous settings come back in %1 s.", &[&l.get().to_string()]));
        glib::ControlFlow::Continue
    });
    let c = ctx.clone();
    d.connect_response(None, move |_, resp| {
        if decided.replace(true) {
            return;
        }
        if resp == "keep" {
            let r = c.backend.borrow_mut().keep_monitors(&cfgs);
            c.notify(&r);
        } else {
            c.backend.borrow_mut().revert_monitors();
            c.toast(&t("Display settings put back"), false);
        }
        c.reload();
    });
    d.present(Some(&ctx.window));
}
