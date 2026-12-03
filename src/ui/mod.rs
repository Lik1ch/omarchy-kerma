//! The window: a sidebar of pages, the open page, toasts for what happened.
//! Pages are built fresh when opened, so they always show the current state.

mod pages;
mod search;
mod widgets;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gdk, gio, glib};

use crate::backend::{Backend, Res};
use crate::i18n::{self, t};

pub struct PageDef {
    /// The sidebar group it is listed under.
    pub section: &'static str,
    pub id: &'static str,
    pub title: &'static str,
    pub icon: &'static str,
    pub build: fn(&Rc<Ctx>) -> gtk::Widget,
}

pub const PAGE_IDS: [&str; 16] =
    ["look", "layout", "rules", "bar", "keys", "displays", "input", "sound", "power", "storage", "network", "bluetooth", "apps", "security", "access", "system"];

fn page_defs() -> Vec<PageDef> {
    use pages::*;
    let p = |section, id, title, icon, build| PageDef { section, id, title, icon, build };
    vec![
        p("Desktop", "look", "Appearance", "preferences-desktop-appearance-symbolic", look::build as fn(&Rc<Ctx>) -> gtk::Widget),
        p("Desktop", "layout", "Window layout", "view-grid-symbolic", layout::build),
        p("Desktop", "rules", "Window rules", "preferences-system-windows-symbolic", rules::build),
        p("Desktop", "bar", "Bar and plugins", "application-x-addon-symbolic", bar::build),
        p("Desktop", "keys", "Key bindings", "input-keyboard-symbolic", keys::build),
        p("Devices", "displays", "Displays", "video-display-symbolic", displays::build),
        p("Devices", "input", "Keyboard and mouse", "input-mouse-symbolic", input::build),
        p("Devices", "sound", "Sound", "audio-volume-high-symbolic", sound::build),
        p("Devices", "power", "Power and battery", "battery-good-symbolic", power::build),
        p("Devices", "storage", "Drives and printers", "drive-harddisk-symbolic", storage::build),
        p("Connections", "network", "Network", "network-wireless-symbolic", network::build),
        p("Connections", "bluetooth", "Bluetooth", "bluetooth-symbolic", bluetooth::build),
        p("System", "apps", "Apps", "view-app-grid-symbolic", apps::build),
        p("System", "security", "Security", "security-high-symbolic", security::build),
        p("System", "access", "Accessibility", "preferences-desktop-accessibility-symbolic", access::build),
        p("System", "system", "System", "emblem-system-symbolic", system::build),
    ]
}

type PageAction = Rc<dyn Fn()>;

pub struct Ctx {
    pub backend: RefCell<Backend>,
    pub window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    holder: adw::Bin,
    title: adw::WindowTitle,
    sidebar: gtk::ListBox,
    split: adw::NavigationSplitView,
    spinner: gtk::Spinner,
    running: Cell<u32>,
    current: Cell<usize>,
    pages: Vec<PageDef>,
    css: gtk::CssProvider,
    /// Things a page wants to run when it is left (timers, processes).
    on_leave: RefCell<Vec<Box<dyn FnOnce()>>>,
    /// Page shortcuts (Ctrl+F, Ctrl+N) the open page answers.
    pub page_actions: RefCell<Vec<(String, PageAction)>>,
    /// What the open page shows inside itself (the app whose settings are
    /// open), kept across a reload and dropped when the page changes.
    pub page_state: RefCell<Option<String>>,
}

impl Ctx {
    /// Shows a change's outcome: its message, or its error for longer.
    pub fn notify(&self, r: &Res) {
        match r {
            Ok(Some(m)) => self.toast(m, false),
            Ok(None) => {}
            Err(e) => self.toast(e, true),
        }
    }

    pub fn toast(&self, text: &str, error: bool) {
        // A toast holds one line well; long errors are cut to their start.
        let mut shown: String = text.lines().collect::<Vec<_>>().join(" · ");
        if shown.chars().count() > 300 {
            shown = shown.chars().take(300).collect::<String>() + "…";
        }
        let toast = adw::Toast::builder().title(glib::markup_escape_text(&shown)).timeout(if error { 7 } else { 3 }).build();
        if error {
            toast.set_priority(adw::ToastPriority::High);
        }
        self.toasts.add_toast(toast);
    }

    fn set_busy(&self, delta: i32) {
        let n = (self.running.get() as i32 + delta).max(0) as u32;
        self.running.set(n);
        self.spinner.set_visible(n > 0);
        self.spinner.set_spinning(n > 0);
    }

    /// Runs `work` off the main thread and hands its result to `done` back on it.
    pub fn bg<T: Send + 'static>(self: &Rc<Self>, work: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(T) + 'static) {
        self.set_busy(1);
        let handle = gio::spawn_blocking(work);
        let ctx = self.clone();
        glib::spawn_future_local(async move {
            let result = handle.await;
            ctx.set_busy(-1);
            if let Ok(v) = result {
                done(v);
            }
        });
    }

    /// A change that may take a while: toast its outcome, then reload the page.
    pub fn run(self: &Rc<Self>, work: impl FnOnce() -> Res + Send + 'static) {
        let ctx = self.clone();
        self.bg(work, move |r| {
            ctx.notify(&r);
            ctx.reload();
        });
    }

    /// A change that may take a while; `then` sees how it went.
    pub fn run_then(self: &Rc<Self>, work: impl FnOnce() -> Res + Send + 'static, then: impl FnOnce(bool) + 'static) {
        let ctx = self.clone();
        self.bg(work, move |r| {
            ctx.notify(&r);
            then(r.is_ok());
        });
    }

    pub fn on_leave(&self, f: impl FnOnce() + 'static) {
        self.on_leave.borrow_mut().push(Box::new(f));
    }

    pub fn add_page_action(&self, name: &str, f: impl Fn() + 'static) {
        self.page_actions.borrow_mut().push((name.to_owned(), Rc::new(f)));
    }

    /// Runs the open page's action; false when the page has none.
    fn page_action(&self, name: &str) -> bool {
        let f = self.page_actions.borrow().iter().find(|(n, _)| n == name).map(|(_, f)| f.clone());
        match f {
            Some(f) => {
                f();
                true
            }
            None => false,
        }
    }

    /// The open page's widget.
    pub fn page_widget(&self) -> Option<gtk::Widget> {
        self.holder.child()
    }

    pub fn show_page(self: &Rc<Self>, index: usize) {
        let index = index.min(self.pages.len() - 1);
        for f in self.on_leave.borrow_mut().drain(..) {
            f();
        }
        self.page_actions.borrow_mut().clear();
        if index != self.current.get() {
            self.page_state.borrow_mut().take();
        }
        self.current.set(index);
        let page = &self.pages[index];
        self.title.set_title(&t(page.title));
        if let Some(row) = self.sidebar.row_at_index(index as i32) {
            if !row.is_selected() {
                self.sidebar.select_row(Some(&row));
            }
        }
        let widget = (page.build)(self);
        self.holder.set_child(Some(&widget));
        self.split.set_show_content(true);
    }

    /// Builds the open page again, keeping the scroll position.
    pub fn reload(self: &Rc<Self>) {
        let scroll = self.holder.child().and_then(|c| find_scrolled(&c)).map(|s| s.vadjustment().value());
        self.show_page(self.current.get());
        if let Some(v) = scroll {
            let holder = self.holder.clone();
            glib::idle_add_local_once(move || {
                if let Some(s) = holder.child().and_then(|c| find_scrolled(&c)) {
                    s.vadjustment().set_value(v);
                }
            });
        }
    }

    fn fill_sidebar(&self) {
        while let Some(row) = self.sidebar.row_at_index(0) {
            self.sidebar.remove(&row);
        }
        for (i, p) in self.pages.iter().enumerate() {
            let b = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            b.set_margin_top(8);
            b.set_margin_bottom(8);
            b.set_margin_start(6);
            b.append(&gtk::Image::from_icon_name(p.icon));
            let l = gtk::Label::new(Some(&t(p.title)));
            l.set_xalign(0.0);
            l.set_ellipsize(gtk::pango::EllipsizeMode::End);
            b.append(&l);
            let row = gtk::ListBoxRow::new();
            row.set_child(Some(&b));
            if i < 9 {
                row.set_tooltip_text(Some(&format!("Alt+{}", i + 1)));
            }
            self.sidebar.append(&row);
        }
        // A heading above the first page of each group.
        let sections: Vec<&'static str> = self.pages.iter().map(|p| p.section).collect();
        self.sidebar.set_header_func(move |row, before| {
            let i = row.index().max(0) as usize;
            let starts = before.is_none() || sections.get(i.wrapping_sub(1)) != sections.get(i);
            if !starts {
                row.set_header(None::<&gtk::Widget>);
                return;
            }
            let l = gtk::Label::new(Some(&t(sections[i])));
            l.set_xalign(0.0);
            l.add_css_class("sidebar-heading");
            if before.is_some() {
                l.add_css_class("not-first");
            }
            row.set_header(Some(&l));
        });
    }

    /// After a language switch everything is built again in the new one.
    fn retranslate(self: &Rc<Self>) {
        apply_direction();
        self.window.set_title(Some(&t("Settings (Kerma)")));
        self.backend.borrow_mut().ui_language = String::new();
        self.fill_sidebar();
        self.show_page(self.current.get());
    }

    pub fn apply_theme(&self) {
        let colors = crate::theme::load();
        let font = crate::system::current_font();
        self.css.load_from_string(&crate::theme::css(&colors, &font, adw::minor_version()));
        adw::StyleManager::default().set_color_scheme(if colors.map.is_empty() {
            adw::ColorScheme::PreferDark
        } else if colors.light {
            adw::ColorScheme::ForceLight
        } else {
            adw::ColorScheme::ForceDark
        });
    }
}

fn find_scrolled(w: &gtk::Widget) -> Option<gtk::ScrolledWindow> {
    if let Some(s) = w.downcast_ref::<gtk::ScrolledWindow>() {
        return Some(s.clone());
    }
    let mut child = w.first_child();
    while let Some(c) = child {
        if let Some(s) = find_scrolled(&c) {
            return Some(s);
        }
        child = c.next_sibling();
    }
    None
}

fn apply_direction() {
    gtk::Widget::set_default_direction(if i18n::is_rtl(&i18n::language()) {
        gtk::TextDirection::Rtl
    } else {
        gtk::TextDirection::Ltr
    });
}

/// Calls `f` (debounced) whenever something in `dir` changes.
pub fn watch_dir(dir: &std::path::Path, holder: &Rc<RefCell<Vec<gio::FileMonitor>>>, f: impl Fn() + 'static) {
    let file = gio::File::for_path(dir);
    let Ok(monitor) = file.monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE) else { return };
    let pending: Rc<Cell<Option<glib::SourceId>>> = Rc::new(Cell::new(None));
    let f = Rc::new(f);
    monitor.connect_changed(move |_, _, _, _| {
        if let Some(id) = pending.take() {
            id.remove();
        }
        let f = f.clone();
        let pending2 = pending.clone();
        pending.set(Some(glib::timeout_add_local_once(Duration::from_millis(150), move || {
            pending2.set(None);
            f();
        })));
    });
    holder.borrow_mut().push(monitor);
}

fn build(app: &adw::Application, start: Option<String>, item: Option<String>) -> Rc<Ctx> {
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title(t("Settings (Kerma)"))
        .default_width(1120)
        .default_height(760)
        .width_request(360)
        .height_request(400)
        .build();

    let sidebar = gtk::ListBox::new();
    sidebar.add_css_class("navigation-sidebar");
    sidebar.set_selection_mode(gtk::SelectionMode::Single);
    let side_scroll = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(&sidebar).vexpand(true).build();
    // Search over every page's settings; its results stand in for the list.
    let search_entry = gtk::SearchEntry::builder().placeholder_text(t("Search settings")).build();
    search_entry.set_margin_start(10);
    search_entry.set_margin_end(10);
    search_entry.set_margin_bottom(6);
    let results = gtk::ListBox::new();
    results.add_css_class("navigation-sidebar");
    let results_scroll = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(&results).vexpand(true).build();
    let side_stack = gtk::Stack::new();
    side_stack.add_named(&side_scroll, Some("pages"));
    side_stack.add_named(&results_scroll, Some("results"));
    let side_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    side_box.append(&search_entry);
    side_box.append(&side_stack);
    let side_header = adw::HeaderBar::new();
    side_header.set_title_widget(Some(&adw::WindowTitle::new(&t("Settings"), "Omarchy")));
    let side_view = adw::ToolbarView::new();
    side_view.add_top_bar(&side_header);
    side_view.set_content(Some(&side_box));
    let help_label = gtk::Label::new(Some(&t("F1 — help")));
    help_label.add_css_class("dim-label");
    help_label.add_css_class("caption");
    help_label.set_margin_bottom(10);
    side_view.add_bottom_bar(&help_label);
    let side_page = adw::NavigationPage::builder().title("Kerma").child(&side_view).build();

    let title = adw::WindowTitle::new("", "");
    let header = adw::HeaderBar::new();
    header.set_title_widget(Some(&title));
    let spinner = gtk::Spinner::new();
    spinner.set_visible(false);
    header.pack_end(&spinner);
    let refresh = gtk::Button::from_icon_name("view-refresh-symbolic");
    refresh.set_tooltip_text(Some("Ctrl+R"));
    header.pack_end(&refresh);
    let holder = adw::Bin::new();
    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&holder));
    let content_view = adw::ToolbarView::new();
    content_view.add_top_bar(&header);
    content_view.set_content(Some(&toasts));
    let content_page = adw::NavigationPage::builder().title("Kerma").child(&content_view).build();

    let split = adw::NavigationSplitView::new();
    split.set_sidebar(Some(&side_page));
    split.set_content(Some(&content_page));
    split.set_min_sidebar_width(220.0);
    split.set_max_sidebar_width(280.0);
    window.set_content(Some(&split));

    // Narrow windows show one pane at a time.
    let bp = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
        adw::BreakpointConditionLengthType::MaxWidth,
        640.0,
        adw::LengthUnit::Sp,
    ));
    bp.add_setter(&split, "collapsed", Some(&true.to_value()));
    window.add_breakpoint(bp);

    let css = gtk::CssProvider::new();
    gtk::style_context_add_provider_for_display(
        &gdk::Display::default().expect("a display"),
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );

    let ctx = Rc::new(Ctx {
        backend: RefCell::new(Backend::new()),
        window: window.clone(),
        toasts,
        holder,
        title,
        sidebar: sidebar.clone(),
        split,
        spinner,
        running: Cell::new(0),
        current: Cell::new(0),
        pages: page_defs(),
        css,
        on_leave: RefCell::new(Vec::new()),
        page_actions: RefCell::new(Vec::new()),
        page_state: RefCell::new(None),
    });
    ctx.apply_theme();
    ctx.fill_sidebar();

    let c = ctx.clone();
    sidebar.connect_row_activated(move |_, row| {
        let i = row.index().max(0) as usize;
        if i != c.current.get() || c.holder.child().is_none() {
            c.show_page(i);
        } else {
            c.split.set_show_content(true);
        }
    });
    let c = ctx.clone();
    refresh.connect_clicked(move |_| c.reload());

    search::install(&ctx, &search_entry, &side_stack, &results);
    install_shortcuts(&ctx, app, &search_entry);

    // Follow the Omarchy language and theme while open.
    let monitors: Rc<RefCell<Vec<gio::FileMonitor>>> = Rc::new(RefCell::new(Vec::new()));
    for dir in [i18n::language_file(), i18n::override_file()] {
        let _ = std::fs::create_dir_all(dir.parent().unwrap());
        let c = ctx.clone();
        watch_dir(dir.parent().unwrap(), &monitors, move || {
            if i18n::reload() {
                c.retranslate();
            }
        });
    }
    let c = ctx.clone();
    let theme_parent = crate::theme::theme_dir().parent().map(|p| p.to_path_buf()).unwrap();
    watch_dir(&theme_parent, &monitors, move || c.apply_theme());
    let c = ctx.clone();
    watch_dir(&crate::theme::theme_dir(), &monitors, move || c.apply_theme());
    // Kept alive as long as the window.
    unsafe {
        window.set_data("kerma-monitors", monitors);
    }

    let fresh = start.is_none();
    let index = start.and_then(|s| PAGE_IDS.iter().position(|p| *p == s)).unwrap_or(0);
    ctx.current.set(index);
    *ctx.page_state.borrow_mut() = item;
    ctx.show_page(index);
    if ctx.split.is_collapsed() && fresh {
        ctx.split.set_show_content(false);
    }
    window.present();
    ctx
}

fn install_shortcuts(ctx: &Rc<Ctx>, app: &adw::Application, search_entry: &gtk::SearchEntry) {
    let add = |name: &str, accels: &[&str], f: Box<dyn Fn()>| {
        let action = gio::SimpleAction::new(name, None);
        action.connect_activate(move |_, _| f());
        ctx.window.add_action(&action);
        app.set_accels_for_action(&format!("win.{name}"), accels);
    };
    let c = ctx.clone();
    add("quit", &["<Ctrl>q", "<Ctrl>w"], Box::new(move || c.window.close()));
    let c = ctx.clone();
    add("refresh", &["<Ctrl>r", "F5"], Box::new(move || c.reload()));
    let c = ctx.clone();
    add("next-page", &["<Ctrl>Page_Down"], Box::new(move || c.show_page((c.current.get() + 1) % c.pages.len())));
    let c = ctx.clone();
    add(
        "prev-page",
        &["<Ctrl>Page_Up"],
        Box::new(move || c.show_page((c.current.get() + c.pages.len() - 1) % c.pages.len())),
    );
    let c = ctx.clone();
    add("help", &["F1"], Box::new(move || show_help(&c)));
    let c = ctx.clone();
    let e = search_entry.clone();
    add(
        "find",
        &["<Ctrl>f"],
        Box::new(move || {
            // Pages with a list of their own search it; elsewhere, all settings.
            if !c.page_action("find") {
                c.split.set_show_content(false);
                e.grab_focus();
            }
        }),
    );
    let (c, e) = (ctx.clone(), search_entry.clone());
    add(
        "find-all",
        &["<Ctrl><Shift>f", "<Ctrl>k"],
        Box::new(move || {
            c.split.set_show_content(false);
            e.grab_focus();
        }),
    );
    let c = ctx.clone();
    add(
        "new",
        &["<Ctrl>n"],
        Box::new(move || {
            c.page_action("new");
        }),
    );
    let c = ctx.clone();
    add(
        "back",
        &["<Alt>Left"],
        Box::new(move || {
            c.page_action("back");
        }),
    );
    for i in 0..9.min(ctx.pages.len()) {
        let c = ctx.clone();
        add(&format!("page-{i}"), &[&format!("<Alt>{}", i + 1)], Box::new(move || c.show_page(i)));
    }
}

fn show_help(ctx: &Rc<Ctx>) {
    let rows = [
        ("Alt + 1…9", t("Go to a page")),
        ("Ctrl + PgUp / PgDn", t("Previous / next page")),
        ("Ctrl + F", t("Search bindings")),
        ("Ctrl + K", t("Search settings")),
        ("Ctrl + N", t("New binding")),
        ("Ctrl + R", t("Refresh")),
        ("F1", t("This help")),
        ("Ctrl + Q", t("Quit")),
    ];
    let text = rows.iter().map(|(k, v)| format!("<b>{k}</b>   {}", glib::markup_escape_text(v))).collect::<Vec<_>>().join("\n");
    let d = adw::AlertDialog::new(Some(&t("Keys")), None);
    d.set_body_use_markup(true);
    d.set_body(&format!(
        "{text}\n\n{}",
        glib::markup_escape_text(&crate::i18n::tf("Kerma %1 — settings for Omarchy.", &[crate::VERSION]))
    ));
    d.add_response("close", &t("Close"));
    d.present(Some(&ctx.window));
}

/// KERMA_SCREENSHOTS=<dir> saves every page as a PNG and quits; used for
/// checking the layout without a desktop, and for the README.
fn save_window(ctx: &Ctx, file: &str) {
    let widget = ctx.window.clone().upcast::<gtk::Widget>();
    let (w, h) = (widget.width(), widget.height());
    if w <= 0 || h <= 0 {
        return;
    }
    let paintable = gtk::WidgetPaintable::new(Some(&widget));
    let snap = gtk::Snapshot::new();
    paintable.snapshot(&snap, w as f64, h as f64);
    if let (Some(node), Some(native)) = (snap.to_node(), widget.native()) {
        if let Some(renderer) = native.renderer() {
            let _ = renderer.render_texture(&node, None).save_to_png(file);
        }
    }
}

/// With a page (and item) given on the command line, only that one is saved.
fn screenshots(ctx: &Rc<Ctx>, dir: String, only: bool) {
    if only {
        let c = ctx.clone();
        glib::timeout_add_local_once(Duration::from_millis(3000), move || {
            save_window(&c, &format!("{dir}/{}.png", c.pages[c.current.get()].id));
            // A dialog left open would hold the window: quit outright.
            match c.window.application() {
                Some(app) => app.quit(),
                None => c.window.close(),
            }
        });
        return;
    }
    let step = Rc::new(Cell::new(0usize));
    let c = ctx.clone();
    glib::timeout_add_local(Duration::from_millis(1800), move || {
        let i = step.get();
        save_window(&c, &format!("{dir}/{i:02}-{}.png", c.pages[i].id));
        if i + 1 >= c.pages.len() {
            c.window.close();
            return glib::ControlFlow::Break;
        }
        step.set(i + 1);
        c.show_page(i + 1);
        glib::ControlFlow::Continue
    });
}

/// `kerma <page> [item]`: the item opens inside the page (an app's desktop
/// file name on the Apps page).
pub fn run(start: Option<String>, item: Option<String>) -> i32 {
    i18n::reload();
    if adw::init().is_err() {
        eprintln!("kerma: {}", t("Could not open a window: no display."));
        return 1;
    }
    apply_direction();
    let app = adw::Application::builder()
        .application_id("io.github.lik1ch.Kerma")
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();
    let ctx: Rc<RefCell<Option<Rc<Ctx>>>> = Rc::new(RefCell::new(None));
    let first = Rc::new(RefCell::new(start));
    app.connect_command_line(move |app, cmd| {
        // A second `kerma <page>` opens that page in the running window.
        let args: Vec<String> = cmd.arguments().iter().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
        let (page, item) = match args.first() {
            Some(p) => (Some(p.clone()), args.get(1).cloned()),
            None => (first.borrow_mut().take(), item.clone()),
        };
        let existing = ctx.borrow().clone();
        match existing {
            Some(c) => {
                if let Some(i) = page.and_then(|p| PAGE_IDS.iter().position(|x| *x == p)) {
                    c.current.set(i);
                    *c.page_state.borrow_mut() = item;
                    c.show_page(i);
                }
                c.window.present();
            }
            None => {
                let only = page.is_some();
                let c = build(app, page, item);
                if let Ok(dir) = std::env::var("KERMA_SCREENSHOTS") {
                    screenshots(&c, dir, only);
                }
                *ctx.borrow_mut() = Some(c);
            }
        }
        0.into()
    });
    let argv: Vec<String> = std::iter::once("kerma".to_owned()).chain(std::env::args().skip(1)).collect();
    let code: u8 = app.run_with_args(&argv).into();
    code as i32
}
