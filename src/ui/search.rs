//! Search across every page: the names of settings, in the app's language
//! and in English, lead to their page, where the row is scrolled to and
//! lit up for a moment.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::glib;

use super::{Ctx, PAGE_IDS};
use crate::i18n::t;

/// (page, title of a row or group on it). The titles are the very strings
/// the pages show, so the translation is the same.
pub const INDEX: &[(&str, &str)] = &[
    ("look", "Theme"), ("look", "Font"), ("look", "Wallpaper"), ("look", "Gap between windows"),
    ("look", "Gap at the screen edges"), ("look", "Border width"), ("look", "Corner rounding"),
    ("look", "Opacity of the focused window"), ("look", "Opacity of other windows"), ("look", "Dim unfocused windows"),
    ("look", "Blur behind transparent windows"), ("look", "Shadows"), ("look", "Animations"),
    ("look", "Focus follows the mouse"), ("look", "Hide the pointer while typing"),
    ("look", "Pressing a workspace key again goes back to the previous workspace"), ("look", "Variable refresh rate (VRR)"),
    ("layout", "Workspaces with their own layout"), ("layout", "Switching"), ("layout", "Tiling"), ("layout", "Scrolling"),
    ("layout", "Split ratio"), ("layout", "Column width"), ("layout", "Where new windows go"),
    ("rules", "Rules"),
    ("bar", "Add to the bar"), ("bar", "Plugins"),
    ("keys", "Key bindings"),
    ("displays", "Resolution and refresh rate"), ("displays", "Scale"), ("displays", "Rotation"),
    ("displays", "Show a copy of"), ("displays", "10-bit color"), ("displays", "HDR"), ("displays", "Variable refresh rate"),
    ("displays", "Profiles"),
    ("input", "Layouts"), ("input", "Switch layouts with"), ("input", "Delay before repeat"), ("input", "Repeat rate"),
    ("input", "Num Lock on at startup"), ("input", "Caps Lock key"), ("input", "Sensitivity"), ("input", "Acceleration"),
    ("input", "Natural scrolling"), ("input", "Left-handed mouse"), ("input", "Touchpad"), ("input", "Tap to click"),
    ("input", "Two-finger right click"), ("input", "Disable while typing"), ("input", "Scroll speed"),
    ("sound", "Output"), ("sound", "Apps"), ("sound", "Input (microphones)"), ("sound", "Sound cards and headsets"),
    ("power", "Battery"), ("power", "Charge limit"), ("power", "Power profile"), ("power", "Screensaver after"),
    ("power", "Lock after"), ("power", "Stay awake"), ("power", "Closing the lid"), ("power", "Hibernation"),
    ("network", "Networks in range"), ("network", "Saved networks"), ("network", "Wired and VPN"),
    ("bluetooth", "My devices"), ("bluetooth", "Other devices"),
    ("apps", "Apps"),
    ("security", "Password"), ("security", "Lock the screen now"), ("security", "Fingerprints"),
    ("security", "Security key (FIDO2)"), ("security", "Passwordless sudo"), ("security", "Remote access (SSH server)"),
    ("security", "Firewall (ufw)"), ("security", "Disk encryption"), ("security", "Privacy"),
    ("security", "App crash notifications"), ("security", "Recent files"),
    ("access", "Pointer size"), ("access", "Pointer style"), ("access", "Screen magnifier"), ("access", "Text size"),
    ("access", "High contrast"),
    ("system", "Night light"),
    ("system", "Screenshots folder"), ("system", "Screen recordings folder"),
    ("system", "Move the settings to another computer"),
    ("system", "System snapshots"), ("system", "Make a snapshot now"),
    ("system", "About this computer"), ("system", "Recent updates"),
    ("storage", "Drives"), ("storage", "Printers"), ("storage", "Add a printer…"),
    ("sound", "Test the microphone"), ("sound", "Equalizer and effects"),
    ("system", "Time zone"), ("system", "Set the time automatically"), ("system", "Clock on the bar"), ("system", "Do not disturb"), ("system", "Language of this app"),
    ("system", "Omarchy language"), ("system", "Update Omarchy"), ("system", "Kerma's settings file"),
];

fn fold(s: &str) -> String {
    s.to_lowercase().replace(['’', '\''], "")
}

#[derive(Clone)]
struct Hit {
    page: usize,
    /// What the page shows; None for the page itself.
    title: Option<String>,
}

fn search(ctx: &Ctx, query: &str) -> Vec<Hit> {
    let q = fold(query.trim());
    if q.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(u8, Hit)> = Vec::new();
    for (i, p) in ctx.pages.iter().enumerate() {
        let shown = fold(&t(p.title));
        if shown.contains(&q) || fold(p.title).contains(&q) {
            hits.push((if shown.starts_with(&q) { 0 } else { 1 }, Hit { page: i, title: None }));
        }
    }
    for (page, title) in INDEX {
        let Some(i) = PAGE_IDS.iter().position(|p| p == page) else { continue };
        let shown = t(title);
        let f = fold(&shown);
        if f.contains(&q) || fold(title).contains(&q) {
            // A setting named like its page adds nothing.
            if hits.iter().any(|(_, h)| h.page == i && h.title.is_none()) && f == fold(&t(ctx.pages[i].title)) {
                continue;
            }
            let rank = if f.starts_with(&q) { 2 } else { 3 };
            hits.push((rank, Hit { page: i, title: Some(shown) }));
        }
    }
    hits.sort_by_key(|h| h.0);
    hits.into_iter().map(|h| h.1).take(40).collect()
}

/// The search entry above the page list and the results that replace the
/// list while something is typed.
pub fn install(ctx: &Rc<Ctx>, entry: &gtk::SearchEntry, stack: &gtk::Stack, results: &gtk::ListBox) {
    let (c, st, res) = (ctx.clone(), stack.clone(), results.clone());
    let hits: Rc<std::cell::RefCell<Vec<Hit>>> = Rc::default();
    let h = hits.clone();
    entry.connect_search_changed(move |e| {
        while let Some(row) = res.row_at_index(0) {
            res.remove(&row);
        }
        let found = search(&c, &e.text());
        if e.text().trim().is_empty() {
            st.set_visible_child_name("pages");
            *h.borrow_mut() = found;
            return;
        }
        st.set_visible_child_name("results");
        if found.is_empty() {
            let l = gtk::Label::new(Some(&t("Nothing found")));
            l.add_css_class("dim-label");
            l.set_margin_top(18);
            let row = gtk::ListBoxRow::builder().child(&l).activatable(false).selectable(false).build();
            res.append(&row);
        }
        for hit in &found {
            let page = &c.pages[hit.page];
            let b = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            b.set_margin_top(6);
            b.set_margin_bottom(6);
            b.set_margin_start(6);
            b.append(&gtk::Image::from_icon_name(page.icon));
            let text = gtk::Box::new(gtk::Orientation::Vertical, 2);
            let title = gtk::Label::new(Some(&hit.title.clone().unwrap_or_else(|| t(page.title))));
            title.set_xalign(0.0);
            title.set_wrap(true);
            text.append(&title);
            if hit.title.is_some() {
                let sub = gtk::Label::new(Some(&t(page.title)));
                sub.set_xalign(0.0);
                sub.add_css_class("dim-label");
                sub.add_css_class("caption");
                text.append(&sub);
            }
            b.append(&text);
            res.append(&gtk::ListBoxRow::builder().child(&b).build());
        }
        *h.borrow_mut() = found;
    });
    let (c, e) = (ctx.clone(), entry.clone());
    let open = Rc::new(move |i: usize| {
        let Some(hit) = hits.borrow().get(i).cloned() else { return };
        c.show_page(hit.page);
        if let Some(title) = hit.title {
            reveal(&c, title);
        }
        e.set_text("");
    });
    let o = open.clone();
    results.connect_row_activated(move |_, row| o(row.index().max(0) as usize));
    // Enter in the entry opens the first result.
    entry.connect_activate(move |_| open(0));
    let st = stack.clone();
    entry.connect_stop_search(move |e| {
        e.set_text("");
        st.set_visible_child_name("pages");
    });
}

/// Finds the row or group titled `title` on the page now shown, waiting a
/// little for pages that load their data first.
fn reveal(ctx: &Rc<Ctx>, title: String) {
    let tries = Rc::new(Cell::new(0));
    let c = ctx.clone();
    glib::timeout_add_local(Duration::from_millis(120), move || {
        tries.set(tries.get() + 1);
        let Some(root) = c.page_widget() else { return glib::ControlFlow::Break };
        if let Some(w) = find(&root, &title) {
            w.grab_focus();
            w.add_css_class("search-hit");
            glib::timeout_add_local_once(Duration::from_millis(1600), move || w.remove_css_class("search-hit"));
            return glib::ControlFlow::Break;
        }
        if tries.get() > 40 {
            glib::ControlFlow::Break
        } else {
            glib::ControlFlow::Continue
        }
    });
}

fn find(w: &gtk::Widget, title: &str) -> Option<gtk::Widget> {
    if let Some(r) = w.downcast_ref::<adw::PreferencesRow>() {
        if r.title() == glib::markup_escape_text(title).as_str() || r.title() == title {
            return Some(w.clone());
        }
    }
    if let Some(g) = w.downcast_ref::<adw::PreferencesGroup>() {
        if g.title() == glib::markup_escape_text(title).as_str() || g.title() == title {
            // A group has no row of its own to light: its first row stands in.
            return first_row(w).or_else(|| Some(w.clone()));
        }
    }
    let mut child = w.first_child();
    while let Some(ch) = child {
        if let Some(found) = find(&ch, title) {
            return Some(found);
        }
        child = ch.next_sibling();
    }
    None
}

fn first_row(w: &gtk::Widget) -> Option<gtk::Widget> {
    if w.is::<adw::PreferencesRow>() {
        return Some(w.clone());
    }
    let mut child = w.first_child();
    while let Some(ch) = child {
        if let Some(r) = first_row(&ch) {
            return Some(r);
        }
        child = ch.next_sibling();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_names_real_pages() {
        for (page, _) in INDEX {
            assert!(PAGE_IDS.contains(page), "{page}");
        }
    }
}
