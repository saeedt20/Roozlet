use super::{
    accessible, action, apply_direction, button, card::menu_item, clear, direction, entries,
    heading, horizontal, preferences, scroll, style, text, theme, vertical, wrapped,
};
use crate::{
    app::App,
    calendar::{gregorian, jalali, month_cells, month_length, shift_month, MAX_YEAR, MIN_YEAR},
    locale::{CalendarKind, Locale},
    search::{self, DateMode},
};
use chrono::{Datelike, Duration, NaiveDate, Weekday};
use gtk::{gdk, glib, pango, prelude::*};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Calendar,
    Occasions,
    Search,
    Personal,
    Settings,
    About,
}

impl View {
    const ALL: [Self; 6] = [
        Self::Calendar,
        Self::Occasions,
        Self::Search,
        Self::Personal,
        Self::Settings,
        Self::About,
    ];

    fn id(self) -> &'static str {
        match self {
            Self::Calendar => "calendar",
            Self::Occasions => "occasions",
            Self::Search => "search",
            Self::Personal => "personal",
            Self::Settings => "settings",
            Self::About => "about",
        }
    }
}

pub struct Shell {
    pub window: gtk::ApplicationWindow,
    layout: gtk::Box,
    sidebar: gtk::Box,
    navigation: gtk::ScrolledWindow,
    menu: gtk::MenuButton,
    header: gtk::HeaderBar,
    search_button: gtk::Button,
    stack: gtk::Stack,
    panes: HashMap<&'static str, gtk::Box>,
    active: Cell<View>,
    chrome: Cell<Option<(bool, View)>>,
    cells: RefCell<HashMap<NaiveDate, gtk::Button>>,
    year_picker: RefCell<Option<gtk::Popover>>,
    today_button: RefCell<Option<gtk::Button>>,
    search_entry: gtk::SearchEntry,
    search_mode: gtk::ComboBoxText,
    search_help: gtk::Label,
    search_coverage: gtk::Label,
    search_results: gtk::Box,
    search_rtl: Cell<Option<bool>>,
    pub personal_mode: RefCell<String>,
    pub preferences_section: RefCell<String>,
    pub preferences_built: Cell<bool>,
    pub preview: RefCell<Option<gtk::DrawingArea>>,
    pub notification_status: gtk::Label,
    about_section: RefCell<String>,
}

impl Shell {
    pub fn new(application: &gtk::Application) -> Self {
        let window = gtk::ApplicationWindow::builder()
            .application(application)
            .title("Roozlet")
            .default_width(880)
            .default_height(640)
            .build();
        window.set_size_request(360, 300);
        if let Some(monitor) = WidgetExt::display(&window).primary_monitor() {
            let area = monitor.workarea();
            window.set_default_size(
                (area.width() - 48).clamp(360, 880),
                (area.height() - 100).clamp(300, 640),
            );
        }
        window.set_icon_name(Some("rooz"));
        style(&window, "rooz");
        style(&window, "calendar-theme");
        let header = gtk::HeaderBar::new();
        header.set_title(Some("Roozlet"));
        header.set_show_close_button(true);
        window.set_titlebar(Some(&header));
        let menu = gtk::MenuButton::new();
        menu.add(&theme::icon("open-menu-symbolic"));
        menu.set_no_show_all(true);
        header.pack_start(&menu);
        let search_button = gtk::Button::new();
        search_button.add(&theme::icon("system-search-symbolic"));
        header.pack_end(&search_button);

        let layout = horizontal(4);
        let sidebar = vertical(6);
        sidebar.set_border_width(12);
        sidebar.set_size_request(146, -1);
        style(&sidebar, "sidebar");
        let navigation = scroll(&sidebar);
        navigation.set_no_show_all(true);
        layout.pack_start(&navigation, false, false, 0);
        let stack = gtk::Stack::new();
        stack.set_hhomogeneous(false);
        stack.set_vhomogeneous(false);
        stack.set_transition_duration(140);
        layout.pack_start(&stack, true, true, 0);
        window.add(&layout);

        let mut panes = HashMap::new();
        for view in View::ALL {
            let box_ = vertical(12);
            box_.set_border_width(14);
            let page = scroll(&box_);
            // GTK can only select a visible stack child, even before the shell maps.
            page.show();
            stack.add_named(&page, view.id());
            panes.insert(view.id(), box_);
        }

        let search_entry = gtk::SearchEntry::new();
        search_entry.set_max_length(500);
        let search_mode = gtk::ComboBoxText::new();
        let search_help = gtk::Label::new(None);
        let search_coverage = gtk::Label::new(None);
        for label in [&search_help, &search_coverage] {
            label.set_line_wrap(true);
            label.set_line_wrap_mode(pango::WrapMode::WordChar);
            label.set_max_width_chars(65);
            style(label, "muted");
        }
        let search_results = vertical(6);
        let search = &panes["search"];
        search.pack_start(&search_entry, false, false, 0);
        search.pack_start(&search_mode, false, false, 0);
        search.pack_start(&search_help, false, false, 0);
        search.pack_start(&search_coverage, false, false, 0);
        search.pack_start(&search_results, false, false, 0);

        let notification_status = gtk::Label::new(None);
        notification_status.set_line_wrap(true);
        notification_status.set_max_width_chars(55);
        style(&notification_status, "muted");
        Self {
            window,
            layout,
            sidebar,
            navigation,
            menu,
            header,
            search_button,
            stack,
            panes,
            active: Cell::new(View::Calendar),
            chrome: Cell::new(None),
            cells: RefCell::new(HashMap::new()),
            year_picker: RefCell::new(None),
            today_button: RefCell::new(None),
            search_entry,
            search_mode,
            search_help,
            search_coverage,
            search_results,
            search_rtl: Cell::new(None),
            personal_mode: RefCell::new("upcoming".into()),
            preferences_section: RefCell::new("appearance".into()),
            preferences_built: Cell::new(false),
            preview: RefCell::new(None),
            notification_status,
            about_section: RefCell::new("about".into()),
        }
    }

    pub fn connect(&self, app: &Rc<App>) {
        self.window.connect_delete_event(|window, _| {
            window.hide();
            glib::Propagation::Stop
        });
        let search = action(app, |app| app.show(View::Search));
        self.search_button.connect_clicked(move |_| search());
        let sidebar = self.navigation.clone();
        let menu = self.menu.clone();
        self.layout.connect_size_allocate(move |_, alloc| {
            let wide = alloc.width() >= 660;
            sidebar.set_visible(wide);
            menu.set_visible(!wide);
        });
        let weak = Rc::downgrade(app);
        self.window.connect_key_press_event(move |_, event| {
            weak.upgrade()
                .map_or(glib::Propagation::Proceed, |app| app.shell.key(&app, event))
        });
        let query = action(app, |app| app.shell.render_search(app));
        self.search_entry.connect_search_changed(move |_| query());
        let query = action(app, |app| app.shell.render_search(app));
        self.search_mode.connect_changed(move |_| query());
        let first = action(app, |app| {
            if let Ok((results, _)) = app.shell.find(app) {
                if let Some(first) = results.first() {
                    app.select(first.day, true);
                }
            }
        });
        self.search_entry.connect_activate(move |_| first());
    }

    pub fn active(&self) -> View {
        self.active.get()
    }

    pub fn show(&self, app: &Rc<App>, view: View) {
        let previous = self.active.replace(view);
        app.apply_theme();
        self.stack
            .set_transition_type(theme::control_transition(&app.config.borrow()));
        if previous != view {
            self.dismiss_picker();
        }
        self.stack.set_visible_child_name(view.id());
        self.refresh(app);
        self.window.show_all();
        let wide = self.layout.allocated_width() >= 660;
        self.navigation.set_visible(wide);
        self.menu.set_visible(!wide);
        self.window.present();
        if view == View::Search {
            self.search_entry.grab_focus();
        }
    }

    pub fn invalidate_preferences(&self) {
        self.preferences_built.set(false);
    }

    pub fn refresh(&self, app: &Rc<App>) {
        self.dismiss_picker();
        let loc = app.locale();
        let view = self.active();
        self.layout.set_direction(direction(loc));
        self.header.set_direction(direction(loc));
        self.pane(view).set_direction(direction(loc));
        if self.chrome.replace(Some((loc.rtl, view))) != Some((loc.rtl, view)) {
            self.render_navigation(app);
        }
        match view {
            View::Calendar | View::Occasions => self.render_month(app, view),
            View::Search => self.render_search(app),
            View::Personal => entries::render(app, self.pane(view)),
            View::Settings => {
                if !self.preferences_built.replace(true) {
                    preferences::render(app, self.pane(view));
                }
                if let Some(preview) = self.preview.borrow().as_ref() {
                    preview.queue_draw();
                }
                self.update_personal_status(app);
            }
            View::About => self.render_about(app),
        }
        apply_direction(self.pane(view), loc);
        self.pane(view).show_all();
    }

    fn pane(&self, view: View) -> &gtk::Box {
        &self.panes[view.id()]
    }

    fn render_navigation(&self, app: &Rc<App>) {
        let loc = app.locale();
        let current = self.active();
        let brand = if loc.rtl { "روزلت" } else { "Roozlet" };
        self.window
            .set_title(&format!("{brand} · {}", loc.t(current.id())));
        accessible(&self.search_button, loc.t("search"));
        self.search_button.set_tooltip_text(Some(loc.t("search")));
        self.menu.set_tooltip_text(Some(loc.t("open")));
        clear(&self.sidebar);
        let menu = gtk::Menu::new();
        menu.set_direction(direction(loc));
        style(&menu, "rooz");
        for (view, icon) in View::ALL.into_iter().zip([
            "x-office-calendar-symbolic",
            "starred-symbolic",
            "system-search-symbolic",
            "document-edit-symbolic",
            "emblem-system-symbolic",
            "help-about-symbolic",
        ]) {
            let label = loc.t(view.id());
            let control = button("", label, action(app, move |app| app.show(view)));
            let child = horizontal(6);
            child.pack_start(&theme::icon(icon), false, false, 0);
            let title = wrapped(label, "", loc);
            title.set_max_width_chars(14);
            child.pack_start(&title, true, true, 0);
            control.add(&child);
            if current == view {
                style(&control, "selected");
            }
            self.sidebar.pack_start(&control, false, false, 0);
            menu.append(&menu_item(label, action(app, move |app| app.show(view))));
        }
        menu.show_all();
        self.menu.set_popup(Some(&menu));
        apply_direction(&self.sidebar, loc);
        self.sidebar.show_all();
    }

    fn render_month(&self, app: &Rc<App>, view: View) {
        let root = self.pane(view);
        clear(root);
        self.cells.borrow_mut().clear();
        let selected = app.selected.get();
        let solar = jalali(selected).unwrap();
        let loc = app.locale();
        let header = self.month_header(app, loc, solar.year, solar.month);
        root.pack_start(&header, false, false, 0);
        if view == View::Occasions {
            self.render_occasions(app, root, solar.year, solar.month);
            return;
        }
        let cfg = app.config.borrow();
        let grid = gtk::Grid::builder()
            .column_homogeneous(true)
            .row_spacing(3)
            .column_spacing(3)
            .build();
        grid.set_direction(direction(loc));
        let weekdays = [
            Weekday::Sat,
            Weekday::Sun,
            Weekday::Mon,
            Weekday::Tue,
            Weekday::Wed,
            Weekday::Thu,
            Weekday::Fri,
        ];
        for (column, weekday) in weekdays.into_iter().enumerate() {
            let label = text(
                loc.weekday(weekday, true),
                if weekday == Weekday::Fri {
                    "friday"
                } else {
                    "muted"
                },
                loc,
            );
            label.set_xalign(0.5);
            label.set_ellipsize(pango::EllipsizeMode::End);
            label.set_tooltip_text(Some(loc.weekday(weekday, false)));
            grid.attach(&label, column as i32, 0, 1, 1);
        }
        let items = match app
            .personal
            .borrow()
            .as_ref()
            .map(|store| store.items())
            .transpose()
        {
            Ok(items) => items.unwrap_or_default(),
            Err(error) => {
                app.personal_failed(&error);
                Vec::new()
            }
        };
        for cell in month_cells(solar.year, solar.month) {
            let day = cell.date;
            let holiday = cfg.events.show_public_holidays && app.repo.holiday(day);
            let friday = day.weekday() == Weekday::Fri;
            let has_entry = items.iter().any(|item| item.occurs_on(day));
            let mut summary = app.full_date(day);
            if holiday {
                summary.push_str(&format!("\n{}", loc.t("holiday")));
            }
            if has_entry {
                summary.push_str(&format!("\n{}", loc.t("personal_result")));
            }
            for event in app.repo.visible(day, &cfg.events) {
                summary.push_str(&format!("\n{}", loc.event_title(event)));
            }
            let control = button("", &summary, action(app, move |app| app.select(day, true)));
            style(&control, "day");
            if day == selected {
                style(&control, "selected");
            }
            if day == app.today.get() {
                style(&control, "today");
            }
            let body = vertical(0);
            let number = text(&loc.number(cell.day), "day-number", loc);
            number.set_xalign(0.5);
            if holiday {
                style(&number, "holiday");
            } else if friday {
                style(&number, "friday");
            }
            body.pack_start(&number, false, false, 0);
            let mut markers = String::new();
            if cfg.calendar.show_gregorian_cell_numbers {
                markers.push_str(&loc.number(day.day()));
            }
            if holiday {
                markers.push_str(" ◆");
            }
            if !holiday && app.repo.visible(day, &cfg.events).next().is_some() {
                markers.push_str(" •");
            }
            if has_entry {
                markers.push_str(" ◇");
            }
            let marker = text(markers.trim(), "marker", loc);
            marker.set_xalign(0.5);
            body.pack_start(&marker, false, false, 0);
            control.add(&body);
            grid.attach(&control, cell.column, cell.row + 1, 1, 1);
            self.cells.borrow_mut().insert(day, control);
        }
        root.pack_start(&grid, false, false, 0);
        drop(cfg);
        self.render_details(app, root, selected);
    }

    fn month_header(&self, app: &Rc<App>, loc: Locale, year: i32, month: u32) -> gtk::Overlay {
        let hero = gtk::Overlay::new();
        style(&hero, "panel");
        let art = gtk::DrawingArea::new();
        art.set_size_request(-1, 103);
        let weak = Rc::downgrade(app);
        art.connect_draw(move |area, cr| {
            if let Some(app) = weak.upgrade() {
                let cfg = app.config.borrow();
                if cfg.appearance.style == "seasonal"
                    && cfg.appearance.show_artwork
                    && cfg.appearance.artwork_intensity > 0.
                {
                    let season = theme::season(&cfg, app.today.get(), Some(month));
                    let (w, h) = (
                        f64::from(area.allocated_width()),
                        f64::from(area.allocated_height()),
                    );
                    theme::rounded(cr, 0., 0., w, h, 9.);
                    cr.clip();
                    app.artwork
                        .paint(cr, season, w, h, cfg.appearance.artwork_intensity);
                    theme::source(cr, "#101A28", 0.55);
                    let _ = cr.paint();
                }
            }
            glib::Propagation::Proceed
        });
        hero.add(&art);
        let cfg = app.config.borrow();
        if cfg.appearance.style == "seasonal"
            && cfg.appearance.show_artwork
            && cfg.appearance.artwork_intensity > 0.
        {
            style(&hero, "scenic");
        }
        let contents = vertical(5);
        contents.set_valign(gtk::Align::Center);
        contents.set_direction(direction(loc));
        style(&contents, "hero-overlay");
        let actions = horizontal(4);
        actions.set_halign(gtk::Align::Center);
        let title = loc.number(format!(
            "{} {year}",
            loc.months(CalendarKind::Shamsi)[month as usize - 1]
        ));
        let month_title = gtk::Button::with_label(&title);
        month_title.set_halign(gtk::Align::Center);
        style(&month_title, "heading");
        month_title.set_tooltip_text(Some(loc.t("choose_month")));
        accessible(
            &month_title,
            &format!("{title} · {}", loc.t("choose_month")),
        );
        let weak = Rc::downgrade(app);
        month_title.connect_clicked(move |anchor| {
            if let Some(app) = weak.upgrade() {
                app.shell.open_picker(&app, anchor);
            }
        });
        contents.pack_start(&month_title, false, false, 0);
        let first = gregorian(year, month, 1).unwrap();
        let last = gregorian(year, month, month_length(year, month).unwrap()).unwrap();
        let months = loc.months(CalendarKind::Gregorian);
        let first_month = &months[first.month0() as usize];
        let last_month = &months[last.month0() as usize];
        let range = if first.year() != last.year() {
            format!(
                "{first_month} {} – {last_month} {}",
                first.year(),
                last.year()
            )
        } else if first.month() != last.month() {
            format!("{first_month} – {last_month} {}", first.year())
        } else {
            format!("{first_month} {}", first.year())
        };
        let sub = text(&loc.number(range), "muted", loc);
        sub.set_xalign(0.5);
        contents.pack_start(&sub, false, false, 0);
        let today = button(
            loc.t("today"),
            loc.t("today_help"),
            action(app, |app| app.shell.go_today(app)),
        );
        let weak = Rc::downgrade(app);
        today.connect_button_press_event(move |anchor, event| {
            if event.button() == 3 {
                if let Some(app) = weak.upgrade() {
                    app.shell.open_picker(&app, anchor);
                }
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        self.today_button.replace(Some(today.clone()));
        for (delta, key, arrow) in [
            (-1, "previous_month", if loc.rtl { "›" } else { "‹" }),
            (1, "next_month", if loc.rtl { "‹" } else { "›" }),
        ] {
            let step = button(
                arrow,
                loc.t(key),
                action(app, move |app| app.shell.move_month(app, delta)),
            );
            step.set_sensitive(shift_month(year, month, delta).is_some());
            actions.pack_start(&step, false, false, 0);
            if delta < 0 {
                actions.pack_start(&today, false, false, 0);
            }
        }
        contents.pack_start(&actions, false, false, 0);
        hero.add_overlay(&contents);
        hero
    }

    fn render_details(&self, app: &Rc<App>, root: &gtk::Box, day: NaiveDate) {
        let loc = app.locale();
        let panel = vertical(8);
        style(&panel, "panel");
        let details = app.full_date(day);
        let dates = horizontal(8);
        let date = wrapped(&details, "day-detail-title", loc);
        dates.pack_start(&date, true, true, 0);
        let copy = gtk::MenuButton::new();
        copy.add(&theme::icon("edit-copy-symbolic"));
        copy.set_tooltip_text(Some(loc.t("copy_date")));
        accessible(&copy, loc.t("copy_date"));
        copy.set_valign(gtk::Align::Start);
        let menu = gtk::Menu::new();
        style(&menu, "rooz");
        menu.set_direction(direction(loc));
        copy_items(app, &menu, day);
        menu.show_all();
        copy.set_popup(Some(&menu));
        dates.pack_end(&copy, false, false, 0);
        panel.pack_start(&dates, false, false, 0);
        let cfg = app.config.borrow();
        let events: Vec<_> = app.repo.visible(day, &cfg.events).collect();
        if events.is_empty() {
            panel.pack_start(
                &wrapped(app.event_message(day), "muted", loc),
                false,
                false,
                0,
            );
        } else {
            for event in events {
                let mut title = loc.event_title(event);
                let tags = event
                    .categories
                    .iter()
                    .map(|key| loc.t(key))
                    .collect::<Vec<_>>()
                    .join(" · ");
                if event.is_public_holiday {
                    title = format!("◆ {title} · {}", loc.t("holiday"));
                }
                let entry = vertical(2);
                entry.pack_start(
                    &wrapped(
                        &title,
                        if event.is_public_holiday {
                            "holiday"
                        } else {
                            ""
                        },
                        loc,
                    ),
                    false,
                    false,
                    0,
                );
                entry.pack_start(&wrapped(&tags, "muted", loc), false, false, 0);
                panel.pack_start(&entry, false, false, 0);
            }
            if !app.repo.known(day) {
                panel.pack_start(&wrapped(loc.t("incomplete"), "muted", loc), false, false, 0);
            }
        }
        drop(cfg);
        root.pack_start(&panel, false, false, 0);
        entries::render_day(app, root, day);
    }

    fn render_occasions(&self, app: &Rc<App>, root: &gtk::Box, year: i32, month: u32) {
        let loc = app.locale();
        let cfg = app.config.borrow();
        if !app.repo.verified_month(year, month) {
            root.pack_start(&wrapped(loc.t("incomplete"), "muted", loc), false, false, 0);
        }
        let mut count = 0;
        for cell in month_cells(year, month) {
            let day = cell.date;
            for event in app.repo.visible(day, &cfg.events) {
                let date =
                    loc.dates(day, &app.repo, cfg.calendar.prefer_numerical_dates)[0].clone();
                let title = format!(
                    "{}{} · {date}",
                    if event.is_public_holiday { "◆ " } else { "" },
                    loc.event_title(event)
                );
                let row = result_button(
                    &title,
                    loc.t("open_occasion"),
                    loc,
                    action(app, move |app| app.select(day, false)),
                );
                root.pack_start(&row, false, false, 0);
                count += 1;
            }
        }
        if count == 0 && app.repo.verified_month(year, month) {
            root.pack_start(&wrapped(loc.t("empty"), "muted", loc), false, false, 0);
        }
    }

    pub fn focus_selected(&self, selected: NaiveDate) {
        if let Some(cell) = self.cells.borrow().get(&selected) {
            cell.grab_focus();
        }
    }

    fn choose_month(&self, app: &Rc<App>, year: i32, month: u32) {
        let dom = jalali(app.selected.get()).unwrap().day;
        if let Some(length) = month_length(year, month) {
            let day = gregorian(year, month, dom.min(length)).unwrap();
            app.selected.set(day);
            self.show(app, self.active());
            self.focus_selected(day);
        }
    }

    fn move_month(&self, app: &Rc<App>, delta: i32) {
        let j = jalali(app.selected.get()).unwrap();
        if let Some((year, month)) = shift_month(j.year, j.month, delta) {
            self.choose_month(app, year, month);
        }
    }

    fn go_today(&self, app: &Rc<App>) {
        app.selected
            .set(crate::calendar::clamp_day(app.today.get()));
        self.show(app, self.active());
    }

    fn dismiss_picker(&self) {
        if let Some(picker) = self.year_picker.borrow_mut().take() {
            picker.popdown();
        }
    }

    fn open_picker(&self, app: &Rc<App>, anchor: &gtk::Button) {
        self.dismiss_picker();
        let selected = jalali(app.selected.get()).unwrap();
        let popover = gtk::Popover::new(Some(anchor));
        let content = vertical(8);
        content.set_border_width(10);
        content.set_direction(direction(app.locale()));
        style(&popover, "rooz");
        popover.add(&content);
        self.year_picker.replace(Some(popover.clone()));
        fill_picker(app, &content, selected.year);
        popover.show_all();
        popover.popup();
    }

    fn key(&self, app: &Rc<App>, event: &gdk::EventKey) -> glib::Propagation {
        use gdk::keys::constants as key;
        let val = event.keyval();
        if event.state().contains(gdk::ModifierType::CONTROL_MASK) {
            match val {
                key::f | key::F | key::k | key::K => app.show(View::Search),
                key::n | key::N => entries::edit(app, app.selected.get(), None),
                _ => return glib::Propagation::Proceed,
            }
            return glib::Propagation::Stop;
        }
        if val == key::Escape {
            if self
                .year_picker
                .borrow()
                .as_ref()
                .is_some_and(WidgetExt::is_visible)
            {
                self.dismiss_picker();
            } else if self.active() == View::Calendar {
                self.window.hide();
            } else {
                app.show(View::Calendar);
            }
            return glib::Propagation::Stop;
        }
        if !matches!(self.active(), View::Calendar | View::Occasions) {
            return glib::Propagation::Proceed;
        }
        if val == key::F10 && event.state().contains(gdk::ModifierType::SHIFT_MASK) {
            let anchor = self.today_button.borrow().clone();
            if let Some(anchor) = anchor {
                self.open_picker(app, &anchor);
            }
            return glib::Propagation::Stop;
        }
        match val {
            key::Page_Up => self.move_month(app, -1),
            key::Page_Down => self.move_month(app, 1),
            key::Home | key::End if self.active() == View::Calendar => {
                let j = jalali(app.selected.get()).unwrap();
                let day = if val == key::Home {
                    1
                } else {
                    month_length(j.year, j.month).unwrap()
                };
                app.select(gregorian(j.year, j.month, day).unwrap(), true);
            }
            key::Left | key::Right | key::Up | key::Down if self.active() == View::Calendar => {
                let rtl = if app.locale().rtl { -1 } else { 1 };
                let delta = match val {
                    key::Left => -rtl,
                    key::Right => rtl,
                    key::Up => -7,
                    _ => 7,
                };
                app.select(app.selected.get() + Duration::days(delta), true);
            }
            _ => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    }

    fn find(&self, app: &App) -> anyhow::Result<(Vec<search::Match>, usize)> {
        let mode = match self.search_mode.active_id().as_deref() {
            Some("shamsi") => DateMode::Shamsi,
            Some("gregorian") => DateMode::Gregorian,
            _ => DateMode::Auto,
        };
        let personal = || match app
            .personal
            .borrow()
            .as_ref()
            .map(|store| store.items())
            .transpose()
        {
            Ok(items) => items.unwrap_or_default(),
            Err(error) => {
                app.personal_failed(&error);
                Vec::new()
            }
        };
        search::matches(
            &self.search_entry.text(),
            mode,
            &app.repo,
            personal,
            app.locale(),
            app.today.get(),
        )
    }

    fn render_search(&self, app: &Rc<App>) {
        let loc = app.locale();
        if self.search_rtl.replace(Some(loc.rtl)) != Some(loc.rtl) {
            self.search_entry
                .set_placeholder_text(Some(loc.t("search_placeholder")));
            self.search_help.set_text(loc.t("search_help"));
            self.search_coverage.set_text(loc.t("search_coverage"));
            self.search_help.set_xalign(0.);
            self.search_coverage.set_xalign(0.);
            let mode = self.search_mode.active_id();
            self.search_mode.remove_all();
            for (id, label) in [
                ("auto", "detect_date"),
                ("shamsi", "shamsi"),
                ("gregorian", "gregorian"),
            ] {
                self.search_mode.append(Some(id), loc.t(label));
            }
            self.search_mode
                .set_active_id(Some(mode.as_deref().unwrap_or("auto")));
            accessible(&self.search_mode, loc.t("date_calendar"));
        }
        clear(&self.search_results);
        if self.search_entry.text().trim().is_empty() {
            return;
        }
        match self.find(app) {
            Err(_) => self.search_results.pack_start(
                &wrapped(loc.t("invalid_date"), "holiday", loc),
                false,
                false,
                0,
            ),
            Ok((results, total)) => {
                let summary = if total == 0 {
                    loc.t("search_empty").into()
                } else {
                    format!("{} {}", loc.number(total), loc.t("search_results"))
                };
                self.search_results
                    .pack_start(&wrapped(&summary, "muted", loc), false, false, 0);
                if total > search::LIMIT {
                    self.search_results.pack_start(
                        &wrapped(loc.t("search_limit"), "muted", loc),
                        false,
                        false,
                        0,
                    );
                }
                let cfg = app.config.borrow();
                for result in results {
                    let day = result.day;
                    let dates = loc.dates(day, &app.repo, cfg.calendar.prefer_numerical_dates);
                    let detail = format!("{} · {} · {}", loc.t(result.kind), dates[0], dates[1]);
                    self.search_results.pack_start(
                        &result_button(
                            &result.title,
                            &detail,
                            loc,
                            action(app, move |app| app.select(day, false)),
                        ),
                        false,
                        false,
                        0,
                    );
                }
            }
        }
        if app.personal_error.get() {
            self.search_results.pack_start(
                &wrapped(loc.t("personal_unavailable"), "muted", loc),
                false,
                false,
                0,
            );
        }
        self.search_results.show_all();
    }

    fn render_about(&self, app: &Rc<App>) {
        let root = self.pane(View::About);
        clear(root);
        let loc = app.locale();
        let active = self.about_section.borrow().clone();
        let tabs = horizontal(5);
        for tab in ["about", "credits", "licenses"] {
            let control = button(
                loc.t(tab),
                "",
                action(app, move |app| {
                    app.shell.about_section.replace(tab.into());
                    app.shell.refresh(app);
                }),
            );
            if tab == active {
                style(&control, "selected");
            }
            tabs.pack_start(&control, false, false, 0);
        }
        root.pack_start(&tabs, false, false, 0);

        match active.as_str() {
            "credits" => {
                for (title, detail) in [
                    ("created_by", "creator_credit"),
                    ("font", "font_credit"),
                    ("calendar_source", "calendar_credit"),
                    ("data_coverage", "rust_calendar_credit"),
                    ("seasonal_artwork", "artwork_credit"),
                    ("native_toolkit", "rust_toolkit_credit"),
                ] {
                    heading(root, loc.t(title), loc);
                    root.pack_start(&wrapped(loc.t(detail), "", loc), false, false, 0);
                }
            }
            "licenses" => {
                heading(root, loc.t("license_text"), loc);
                root.pack_start(
                    &wrapped(loc.t("license_help"), "muted", loc),
                    false,
                    false,
                    0,
                );
                for (title, value) in [
                    ("MIT", include_str!("../../LICENSE")),
                    (
                        "Vazirmatn · SIL OFL 1.1",
                        include_str!("../../data/fonts/vazirmatn/OFL.txt"),
                    ),
                    (
                        loc.t("licenses_notice"),
                        include_str!("../../THIRD_PARTY_NOTICES.md"),
                    ),
                ] {
                    let expander = gtk::Expander::new(Some(title));
                    let license = wrapped(value, "license-body", loc);
                    license.set_direction(gtk::TextDirection::Ltr);
                    license.set_xalign(0.);
                    license.set_selectable(true);
                    expander.add(&license);
                    root.pack_start(&expander, false, false, 0);
                }
            }
            _ => {
                heading(root, loc.t("about_title"), loc);
                root.pack_start(
                    &wrapped(
                        &format!(
                            "{} {}",
                            loc.t("version"),
                            loc.number(env!("CARGO_PKG_VERSION"))
                        ),
                        "muted",
                        loc,
                    ),
                    false,
                    false,
                    0,
                );
                for key in ["about_summary", "made_by", "about_coverage"] {
                    root.pack_start(&wrapped(loc.t(key), "", loc), false, false, 0);
                }
                for (url, label) in [
                    ("https://github.com/saeedt20/Roozlet", "GitHub"),
                    (
                        "https://github.com/saeedt20/Roozlet/issues",
                        loc.t("report_issue"),
                    ),
                ] {
                    let link = gtk::LinkButton::with_label(url, label);
                    link.set_halign(gtk::Align::Start);
                    root.pack_start(&link, false, false, 0);
                }
            }
        }
    }

    pub fn update_personal_status(&self, app: &App) {
        let loc = app.locale();
        let message = if app.personal_error.get() {
            loc.t("personal_unavailable")
        } else if !app.config.borrow().personal.notifications_enabled {
            loc.t("notifications_off")
        } else {
            match app.notification_available.get() {
                Some(true) => loc.t("notification_sent"),
                Some(false) => loc.t("notification_unavailable"),
                None => loc.t("reminder_runtime_short"),
            }
        };
        self.notification_status.set_text(message);
    }
}

fn fill_picker(app: &Rc<App>, root: &gtk::Box, year: i32) {
    clear(root);
    let loc = app.locale();
    heading(root, loc.t("choose_month"), loc);
    let header = horizontal(5);
    header.set_direction(direction(loc));
    root.pack_start(&header, false, false, 0);
    let weak = Rc::downgrade(app);
    let widget = root.downgrade();
    let prev = button(
        if loc.rtl { "›" } else { "‹" },
        loc.t("previous_year"),
        move || {
            if let (Some(app), Some(widget)) = (weak.upgrade(), widget.upgrade()) {
                fill_picker(&app, &widget, year - 1);
            }
        },
    );
    prev.set_sensitive(year > MIN_YEAR);
    header.pack_start(&prev, false, false, 0);
    let title = text(&loc.number(year), "heading", loc);
    title.set_xalign(0.5);
    header.pack_start(&title, true, true, 0);
    let weak = Rc::downgrade(app);
    let widget = root.downgrade();
    let next = button(
        if loc.rtl { "‹" } else { "›" },
        loc.t("next_year"),
        move || {
            if let (Some(app), Some(widget)) = (weak.upgrade(), widget.upgrade()) {
                fill_picker(&app, &widget, year + 1);
            }
        },
    );
    next.set_sensitive(year < MAX_YEAR);
    header.pack_start(&next, false, false, 0);
    let grid = gtk::Grid::builder()
        .column_homogeneous(true)
        .row_spacing(4)
        .column_spacing(4)
        .build();
    grid.set_direction(direction(loc));
    root.pack_start(&grid, false, false, 0);
    let selected = jalali(app.selected.get()).unwrap();
    let today = jalali(app.today.get());
    let mut selected_button = None;
    for (index, month) in loc.months(CalendarKind::Shamsi).iter().enumerate() {
        let m = index as u32 + 1;
        let control = button(
            month,
            &loc.number(format!("{month} {year}")),
            action(app, move |app| app.shell.choose_month(app, year, m)),
        );
        if (year, m) == (selected.year, selected.month) {
            style(&control, "selected");
            selected_button = Some(control.clone());
        }
        if today.is_some_and(|day| (day.year, day.month) == (year, m)) {
            style(&control, "today");
        }
        grid.attach(&control, (index % 3) as i32, (index / 3) as i32, 1, 1);
    }
    root.show_all();
    if let Some(control) = selected_button {
        control.grab_focus();
    }
}

pub fn result_button(
    title: &str,
    detail: &str,
    loc: Locale,
    clicked: impl Fn() + 'static,
) -> gtk::Button {
    let control = button("", &format!("{title}\n{detail}"), clicked);
    style(&control, "bordered");
    let body = vertical(3);
    body.pack_start(&wrapped(title, "", loc), false, false, 0);
    body.pack_start(&wrapped(detail, "muted", loc), false, false, 0);
    control.add(&body);
    control
}

pub fn copy_items(app: &Rc<App>, menu: &gtk::Menu, day: NaiveDate) {
    let loc = app.locale();
    let add = |menu: &gtk::Menu, numerical: Option<bool>| {
        for (key, index) in [
            ("copy_persian", Some(0)),
            ("copy_gregorian", Some(1)),
            ("copy_hijri", Some(2)),
            ("copy_all", None),
        ] {
            let item = menu_item(
                loc.t(key),
                action(app, move |app| app.copy(day, index, numerical)),
            );
            if index == Some(2) {
                item.set_sensitive(app.repo.hijri(day).is_some());
            }
            menu.append(&item);
        }
    };
    add(menu, None);
    let item = gtk::MenuItem::with_label(loc.t("copy_numeric"));
    let submenu = gtk::Menu::new();
    submenu.set_direction(direction(loc));
    style(&submenu, "rooz");
    add(&submenu, Some(true));
    item.set_submenu(Some(&submenu));
    menu.append(&item);
}
