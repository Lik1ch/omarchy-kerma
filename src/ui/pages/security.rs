//! Security and privacy.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use adw::prelude::*;
use gtk::glib;

use crate::i18n::{t, tf};
use crate::security::{self, EnrollEvent, Status, FINGERS};
use crate::ui::widgets as w;
use crate::ui::Ctx;

pub fn build(ctx: &Rc<Ctx>) -> gtk::Widget {
    w::async_page(ctx, security::status, page)
}

fn terminal(ctx: &Rc<Ctx>, action: &'static str) -> impl Fn() + 'static {
    let c = ctx.clone();
    move || {
        let r = security::run_in_terminal(action);
        c.notify(&r);
    }
}

fn page(ctx: &Rc<Ctx>, s: Status) -> gtk::Widget {
    let p = w::page(
        "",
        &t("Actions that need administrator rights open in Omarchy's terminal, where you can type your password or touch the fingerprint sensor."),
    );

    let g = w::group(&p, &t("Password"));
    let c = ctx.clone();
    g.add(&w::button_row(&t("User password"), &t("Used to log in, for sudo and to unlock the screen."), &t("Change…"), move || {
        password_dialog(&c)
    }));
    g.add(&w::button_row(&t("Lock the screen now"), "", &t("Lock"), security::lock_now));

    let g = w::group(&p, &t("Fingerprints"));
    if !s.fingerprint_device {
        g.set_description(Some(&t("No fingerprint sensor found. If it is connected through a monitor's USB hub, check that the monitor is on.")));
    } else {
        let r = w::row(&t("Sensor"), &s.fingerprint_device_name);
        r.add_suffix(&w::status(true, &t("Connected"), ""));
        g.add(&r);
        for f in &s.enrolled {
            let (c, finger) = (ctx.clone(), f.clone());
            g.add(&w::button_row(&security::finger_name(f), &t("Enrolled fingerprint"), &t("Delete"), move || {
                let (c2, f2) = (c.clone(), finger.clone());
                w::confirm(
                    &c,
                    &t("Delete the fingerprint?"),
                    &tf("“%1” will no longer unlock sudo and the lock screen.", &[&security::finger_name(&finger)]),
                    &t("Delete"),
                    true,
                    move || {
                        let f3 = f2.clone();
                        c2.run(move || security::delete_finger(&f3));
                    },
                );
            }));
        }
        let names: Vec<String> = FINGERS.iter().map(|(_, n)| t(n)).collect();
        let pick = std::rc::Rc::new(Cell::new(0usize));
        let p2 = pick.clone();
        let combo = w::combo_row(&t("Enroll a new fingerprint"), "", &names, Some(0), move |i| p2.set(i));
        let c = ctx.clone();
        let b = w::button(&t("Enroll"), move || enroll_dialog(&c, FINGERS[pick.get()].0));
        b.add_css_class("suggested-action");
        combo.add_suffix(&b);
        g.add(&combo);
    }
    let r = w::row(
        &t("Fingerprint for sudo and password prompts"),
        &if s.fingerprint_lock {
            t("A finger instead of the password in the terminal, system dialogs and on the lock screen.")
        } else {
            t("A finger instead of the password in the terminal and system dialogs.")
        },
    );
    r.add_suffix(&w::status(s.fingerprint_sudo, &t("On"), &t("Off")));
    r.add_suffix(&w::button(
        &if s.fingerprint_sudo { t("Switch off") } else { t("Set up") },
        terminal(ctx, if s.fingerprint_sudo { "fingerprint-remove" } else { "fingerprint-setup" }),
    ));
    g.add(&r);

    let g = w::group(&p, &t("Sign-in and access"));
    let r = w::row(&t("Security key (FIDO2)"), &t("A YubiKey or another key instead of the password for sudo."));
    r.add_suffix(&w::status(s.fido2, &t("On"), &t("Off")));
    r.add_suffix(&w::button(&if s.fido2 { t("Switch off") } else { t("Set up") }, terminal(ctx, if s.fido2 { "fido2-remove" } else { "fido2-setup" })));
    g.add(&r);
    let r = w::row(&t("Passwordless sudo"), &t("Don't ask for the sudo password for a while. Safer to keep off."));
    r.add_suffix(&w::status(s.passwordless_sudo, &t("Active"), &t("Off")));
    if s.passwordless_sudo {
        r.add_suffix(&w::button(&t("Switch off"), terminal(ctx, "sudo-off")));
    } else {
        r.add_suffix(&w::button(&t("For 15 min"), terminal(ctx, "sudo-15")));
    }
    g.add(&r);
    let r = w::row(&t("Remote access (SSH server)"), &t("Lets others connect to this computer over ssh."));
    r.add_suffix(&w::status(s.sshd, &t("On"), &t("Off")));
    r.add_suffix(&w::button(&if s.sshd { t("Switch off") } else { t("Set up") }, terminal(ctx, if s.sshd { "sshd-remove" } else { "sshd-setup" })));
    g.add(&r);

    let g = w::group(&p, &t("System and disk"));
    let c = ctx.clone();
    let r = w::switch_row(&t("Firewall (ufw)"), &t("Blocks incoming connections you haven't allowed."), s.firewall, move |on| {
        c.run(move || security::set_firewall(on));
    });
    r.add_suffix(&w::button(&t("Rules"), terminal(ctx, "firewall-status")));
    g.add(&r);
    let r = w::row(
        &t("Disk encryption"),
        &if s.encrypted { t("The disk is encrypted (LUKS). The password is asked for at startup.") } else { t("No encrypted partitions found.") },
    );
    r.add_suffix(&w::status(s.encrypted, &t("Encrypted"), &t("None")));
    if s.encrypted {
        r.add_suffix(&w::button(&t("Change the disk password"), terminal(ctx, "drive-password")));
    }
    g.add(&r);
    let r = w::row("Secure Boot", &t("Checks the boot loader's signature at startup."));
    r.add_suffix(&w::status(s.secure_boot == Some(true), &t("On"), &if s.secure_boot.is_none() { t("Unknown") } else { t("Off") }));
    g.add(&r);

    let g = w::group(&p, &t("Privacy"));
    let mic = w::row(&t("Using the microphone now"), "");
    let cam = w::row(&t("Using the camera now"), "");
    let mic_status = gtk::Label::new(None);
    let cam_status = gtk::Label::new(None);
    mic.add_suffix(&mic_status);
    cam.add_suffix(&cam_status);
    g.add(&mic);
    g.add(&cam);
    // Who holds the microphone and camera, checked every few seconds while the page is open.
    let update = {
        let (c, mic, cam, ms, cs) = (ctx.clone(), mic.clone(), cam.clone(), mic_status.clone(), cam_status.clone());
        move || {
            let (mic, cam, ms, cs) = (mic.clone(), cam.clone(), ms.clone(), cs.clone());
            c.bg(
                || (security::mic_users(), security::camera_users()),
                move |(m, k)| {
                    for (row, label, list, on) in [(&mic, &ms, &m, t("Recording")), (&cam, &cs, &k, t("On"))] {
                        row.set_subtitle(&glib::markup_escape_text(&if list.is_empty() { t("Nobody") } else { list.join(", ") }));
                        label.set_text(&if list.is_empty() { t("Not in use") } else { on });
                        label.set_css_classes(&[if list.is_empty() { "status-off" } else { "status-on" }]);
                    }
                },
            );
        }
    };
    update();
    let timer = glib::timeout_add_local(Duration::from_secs(3), move || {
        update();
        glib::ControlFlow::Continue
    });
    let timer = Cell::new(Some(timer));
    ctx.on_leave(move || {
        if let Some(t) = timer.take() {
            t.remove();
        }
    });
    let c = ctx.clone();
    g.add(&w::switch_row(&t("App crash notifications"), &t("Omarchy shows which app crashed and offers to look into it."), s.crash_reports, move |on| {
        c.run(move || security::set_crash_reports(on));
    }));
    let c = ctx.clone();
    g.add(&w::button_row(&t("Recent files"), &t("The list of recently opened files in the file manager and apps."), &t("Clear"), move || {
        let r = security::clear_recent_files();
        c.notify(&r);
    }));
    p.upcast()
}

fn password_dialog(ctx: &Rc<Ctx>) {
    let d = adw::Dialog::builder().title(t("Change password")).content_width(440).build();
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    let list = gtk::ListBox::new();
    list.add_css_class("boxed-list");
    list.set_selection_mode(gtk::SelectionMode::None);
    let current = adw::PasswordEntryRow::builder().title(t("Current password")).build();
    let next1 = adw::PasswordEntryRow::builder().title(t("New password")).build();
    let next2 = adw::PasswordEntryRow::builder().title(t("New password again")).build();
    list.append(&current);
    list.append(&next1);
    list.append(&next2);
    let message = w::label("");
    message.set_visible(false);
    let spinner = gtk::Spinner::new();
    let change = gtk::Button::with_label(&t("Change"));
    change.add_css_class("suggested-action");
    change.add_css_class("pill");
    change.set_sensitive(false);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    buttons.set_halign(gtk::Align::End);
    buttons.append(&spinner);
    buttons.append(&change);
    let body = gtk::Box::new(gtk::Orientation::Vertical, 16);
    body.set_margin_top(12);
    body.set_margin_bottom(18);
    body.set_margin_start(18);
    body.set_margin_end(18);
    body.append(&list);
    body.append(&message);
    body.append(&buttons);
    view.set_content(Some(&body));
    d.set_child(Some(&view));

    let validate = {
        let (c1, n1, n2, ch, msg) = (current.clone(), next1.clone(), next2.clone(), change.clone(), message.clone());
        move || {
            let mismatch = !n2.text().is_empty() && n1.text() != n2.text();
            msg.set_visible(mismatch);
            if mismatch {
                msg.set_text(&t("The passwords don't match."));
                msg.set_css_classes(&["error"]);
            }
            ch.set_sensitive(!c1.text().is_empty() && !n1.text().is_empty() && n1.text() == n2.text());
        }
    };
    let v = Rc::new(validate);
    for e in [&current, &next1, &next2] {
        let v = v.clone();
        e.connect_changed(move |_| v());
    }
    let (c, cur, n1, n2, msg, sp, dd) = (ctx.clone(), current.clone(), next1.clone(), next2.clone(), message.clone(), spinner.clone(), d.clone());
    change.connect_clicked(move |b| {
        b.set_sensitive(false);
        sp.set_spinning(true);
        let (old, new) = (cur.text().to_string(), n1.text().to_string());
        let (msg, sp, dd, b, cur, n1, n2) = (msg.clone(), sp.clone(), dd.clone(), b.clone(), cur.clone(), n1.clone(), n2.clone());
        c.bg(
            move || security::change_password(&old, &new),
            move |(ok, text)| {
                sp.set_spinning(false);
                msg.set_visible(true);
                msg.set_text(&text);
                msg.set_css_classes(&[if ok { "success" } else { "error" }]);
                if ok {
                    for e in [&cur, &n1, &n2] {
                        e.set_text("");
                    }
                    let dd = dd.clone();
                    glib::timeout_add_local_once(Duration::from_millis(1500), move || {
                        dd.close();
                    });
                } else {
                    b.set_sensitive(true);
                }
            },
        );
    });
    d.present(Some(&ctx.window));
}

fn enroll_dialog(ctx: &Rc<Ctx>, finger: &'static str) {
    let d = adw::AlertDialog::new(Some(&tf("Enroll fingerprint: %1", &[&security::finger_name(finger)])), Some(&t("Touch the fingerprint sensor")));
    let icon = gtk::Image::from_icon_name("fingerprint-symbolic");
    icon.set_pixel_size(64);
    let count = w::dim("");
    count.set_halign(gtk::Align::Center);
    let extra = gtk::Box::new(gtk::Orientation::Vertical, 8);
    extra.append(&icon);
    extra.append(&count);
    d.set_extra_child(Some(&extra));
    d.add_response("cancel", &t("Cancel"));

    let (tx, rx) = mpsc::channel::<EnrollEvent>();
    let pid = security::enroll_finger(finger, move |e| {
        let _ = tx.send(e);
    });
    let Some(pid) = pid else {
        ctx.toast(&t("Fingerprint enrollment did not finish."), true);
        return;
    };
    let running = Rc::new(Cell::new(true));
    let (dd, c, run) = (d.clone(), ctx.clone(), running.clone());
    glib::timeout_add_local(Duration::from_millis(100), move || {
        while let Ok(e) = rx.try_recv() {
            match e {
                EnrollEvent::Progress(text, passed) => {
                    dd.set_body(&text);
                    count.set_text(&tf("Successful touches: %1", &[&passed.to_string()]));
                }
                EnrollEvent::Done(ok, text) => {
                    run.set(false);
                    dd.set_body(&text);
                    dd.set_response_label("cancel", &t("Close"));
                    if ok {
                        icon.add_css_class("success");
                    }
                    c.reload();
                    return glib::ControlFlow::Break;
                }
            }
        }
        glib::ControlFlow::Continue
    });
    d.connect_response(None, move |_, _| {
        if running.get() {
            security::cancel_enroll(pid);
        }
    });
    d.present(Some(&ctx.window));
}
