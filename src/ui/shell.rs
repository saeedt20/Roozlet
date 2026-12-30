use super::{
    accessible, action, button, card::menu_item, clear, density, entries, heading, horizontal,
    preferences, px, scroll, style, tabs, text, theme, vertical, wrapped,
};
use crate::{
    app::App,
    calendar::{gregorian, jalali, month_cells, month_length, shift_month, MAX_YEAR, MIN_YEAR},
    events::Event,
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

pub const LEAF_WIDTH: i32 = 256;
const SETTINGS_HEIGHT: i32 = 448;

/// The month grid with the selected day's leaf beside it, or below it in a narrow window.
pub struct Spread {
    page: gtk::Box,
    content: gtk::Widget,
    leaf: gtk::Box,
    arranged: Box<dyn Fn(bool)>,
}

impl Spread {
    /// The columns fit beside each other when `content` has its minimum width, so that
    /// width must be the same in both layouts. `arranged` runs after each change, with
    /// whether the columns are side by side.
    pub fn new(
        page: gtk::Box,
        content: impl IsA<gtk::Widget>,
        leaf: gtk::Box,
        arranged: impl Fn(bool) + 'static,
    ) -> Self {
        Self {
            page,
            content: content.upcast(),
            leaf,
            arranged: Box::new(arranged),
        }
    }

    fn arrange(&self, leaf_width: Option<i32>) {
        self.page.set_orientation(if leaf_width.is_some() {
            gtk::Orientation::Horizontal
        } else {
            gtk::Orientation::Vertical
        });
        self.leaf.set_size_request(leaf_width.unwrap_or(-1), -1);
        (self.arranged)(leaf_width.is_some());
    }
}

pub struct Shell {
    pub window: gtk::ApplicationWindow,
    layout: gtk::Box,
    sidebar: gtk::Box,
    navigation: gtk::ScrolledWindow,
    menu: gtk::MenuButton,
    search_button: gtk::Button,
    stack: gtk::Stack,
    panes: HashMap<&'static str, gtk::Box>,
    active: Cell<View>,
    /// The window height to return to after Settings.
    tall: Cell<Option<i32>>,
    chrome: Cell<Option<(bool, View)>>,
    cells: RefCell<HashMap<NaiveDate, gtk::Button>>,
    year_picker: RefCell<Option<gtk::Popover>>,
    picker_anchor: RefCell<Option<gtk::Button>>,
    spread: RefCell<Option<Rc<Spread>>>,
    leaf_width: Cell<Option<i32>>,
    search_entry: gtk::SearchEntry,
    search_mode: gtk::ComboBoxText,
    search_help: gtk::Label,
    search_coverage: gtk::Label,
    search_results: gtk::Box,
    search_rtl: Cell<Option<bool>>,
    pub personal_mode: RefCell<String>,
    pub preferences_section: RefCell<String>,
    preferences: RefCell<Option<Rc<preferences::Page>>>,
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
                (area.width() - 48).clamp(360, px(880)),
                (area.height() - 100).clamp(300, px(640)),
            );
        }
        #[cfg(windows)]
        window.set_position(gtk::WindowPosition::Center);
        window.set_icon_name(Some("rooz"));
        style(&window, "rooz");
        style(&window, "calendar-theme");
        let header = gtk::HeaderBar::new();
        header.set_title(Some("Roozlet"));
        header.set_show_close_button(true);
        window.set_titlebar(Some(&header));
        let menu = gtk::MenuButton::new();
        let menu_icon = theme::icon("open-menu-symbolic");
        menu_icon.show();
        menu.add(&menu_icon);
        menu.set_no_show_all(true);
        header.pack_start(&menu);
        let search_button = gtk::Button::new();
        search_button.add(&theme::icon("system-search-symbolic"));
        header.pack_end(&search_button);

        let layout = horizontal(0);
        let sidebar = vertical(4);
        sidebar.set_size_request(px(158), -1);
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
            box_.set_border_width(px(14) as u32);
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
        let query = horizontal(8);
        query.pack_start(&search_entry, true, true, 0);
        query.pack_start(&search_mode, false, false, 0);
        search.pack_start(&query, false, false, 0);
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
            search_button,
            stack,
            panes,
            active: Cell::new(View::Calendar),
            tall: Cell::new(None),
            chrome: Cell::new(None),
            cells: RefCell::new(HashMap::new()),
            year_picker: RefCell::new(None),
            picker_anchor: RefCell::new(None),
            spread: RefCell::new(None),
            leaf_width: Cell::new(Some(LEAF_WIDTH)),
            search_entry,
            search_mode,
            search_help,
            search_coverage,
            search_results,
            search_rtl: Cell::new(None),
            personal_mode: RefCell::new("upcoming".into()),
            preferences_section: RefCell::new("appearance".into()),
            preferences: RefCell::new(None),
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
        let weak = Rc::downgrade(app);
        self.layout.connect_size_allocate(move |_, alloc| {
            if let Some(app) = weak.upgrade() {
                app.shell.adapt(&app, alloc.width());
            }
        });
        let weak = Rc::downgrade(app);
        self.window.connect_is_maximized_notify(move |_| {
            // A window maximized in Settings goes back to the height it had there.
            let app = weak.clone();
            glib::idle_add_local_once(move || {
                if let Some(app) = app.upgrade() {
                    if app.shell.active() != View::Settings {
                        app.shell.grow();
                    }
                }
            });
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

    /// A narrow window moves the navigation to a menu.
    fn navigate(&self, width: i32) -> bool {
        let wide = width >= 660;
        self.navigation.set_visible(wide);
        self.menu.set_visible(!wide);
        wide
    }

    /// The width of the leaf, or nothing when both columns do not fit in the window.
    fn leaf_width(&self, app: &App, spread: &Spread, width: i32) -> Option<i32> {
        let wide = self.navigate(width);
        let navigation = self.navigation.preferred_width().1;
        let pane = width - if wide { navigation } else { 0 };
        let scale = app.config.borrow().appearance.text_scale.max(1.) * density();
        let scaled = |value: i32| (f64::from(value) * scale).round() as i32;
        // Stack the leaf before the two columns stop the window from getting narrower.
        let needed = spread.content.preferred_width().0 + scaled(LEAF_WIDTH) + px(80);
        (pane >= needed).then(|| (pane * 3 / 10).clamp(scaled(LEAF_WIDTH), scaled(360)))
    }

    fn adapt(&self, app: &Rc<App>, width: i32) {
        let spread = self.spread.borrow().clone();
        let Some(spread) = spread else {
            self.navigate(width);
            return;
        };
        let leaf_width = self.leaf_width(app, &spread, width);
        if self.leaf_width.replace(leaf_width) != leaf_width {
            // Changing the layout while GTK allocates it would skip the new size.
            let app = Rc::downgrade(app);
            glib::idle_add_local_once(move || {
                if let Some(app) = app.upgrade() {
                    let spread = app.shell.spread.borrow().clone();
                    if let Some(spread) = spread {
                        spread.arrange(app.shell.leaf_width.get());
                    }
                }
            });
        }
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
        self.layout.show_all();
        if previous == View::Settings && view != previous {
            self.grow();
        } else if view == View::Settings && view != previous {
            self.shrink(app);
        }
        self.window.show_all();
        self.navigate(self.window.size().0);
        self.window.present();
        if view == View::Search {
            self.search_entry.grab_focus();
        }
    }

    /// Settings need less height than the calendar when both columns fit.
    fn shrink(&self, app: &App) {
        let (width, height) = self.window.size();
        let scale = app.config.borrow().appearance.text_scale.max(1.) * density();
        let short = (f64::from(SETTINGS_HEIGHT) * scale).round() as i32;
        let spread = self.spread.borrow().clone();
        let columns = spread.and_then(|spread| self.leaf_width(app, &spread, width));
        if columns.is_some() && height > short && !self.window.is_maximized() {
            self.tall.set(Some(height));
            self.window.resize(width, short);
        }
    }

    fn grow(&self) {
        if self.window.is_maximized() {
            return;
        }
        if let Some(height) = self.tall.take() {
            self.window.resize(self.window.size().0, height);
        }
    }

    pub fn invalidate_preferences(&self) {
        self.preferences.replace(None);
    }

    pub fn refresh(&self, app: &Rc<App>) {
        self.dismiss_picker();
        let loc = app.locale();
        let view = self.active();
        if self.chrome.replace(Some((loc.rtl, view))) != Some((loc.rtl, view)) {
            self.render_navigation(app);
        }
        match view {
            View::Calendar | View::Occasions => self.render_month(app, view),
            View::Search => self.render_search(app),
            View::Personal => entries::render(app, self.pane(view)),
            View::Settings => {
                let built = self.preferences.borrow().clone();
                let page = built.unwrap_or_else(|| {
                    let page = Rc::new(preferences::render(app, self.pane(view)));
                    self.preferences.replace(Some(page.clone()));
                    page
                });
                self.set_spread(page.spread.clone());
                self.update_personal_status(app);
            }
            View::About => self.render_about(app),
        }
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
        let focused = self
            .window
            .focused_widget()
            .is_some_and(|widget| widget.is_ancestor(&self.sidebar));
        clear(&self.sidebar);
        let menu = gtk::Menu::new();
        style(&menu, "rooz");
        let mut selected = None;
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
            let child = horizontal(9);
            child.pack_start(&theme::icon(icon), false, false, 0);
            child.pack_start(&text(label, "", loc), true, true, 0);
            control.add(&child);
            if current == view {
                style(&control, "selected");
                selected = Some(control.clone());
            }
            if view == View::Settings {
                self.sidebar.pack_start(&vertical(0), true, true, 0);
            }
            self.sidebar.pack_start(&control, false, false, 0);
            menu.append(&menu_item(label, action(app, move |app| app.show(view))));
        }
        menu.show_all();
        self.menu.set_popup(Some(&menu));
        self.sidebar.show_all();
        if focused {
            if let Some(control) = selected {
                control.grab_focus();
            }
        }
    }

    fn render_month(&self, app: &Rc<App>, view: View) {
        let root = self.pane(view);
        clear(root);
        self.cells.borrow_mut().clear();
        self.spread.replace(None);
        let selected = app.selected.get();
        let solar = jalali(selected).unwrap();
        let loc = app.locale();
        let header = self.month_header(app, loc, solar.year, solar.month);
        if view == View::Occasions {
            root.pack_start(&header, false, false, 0);
            self.render_occasions(app, root, solar.year, solar.month);
            return;
        }
        let month = vertical(8);
        month.pack_start(&header, false, false, 0);
        self.render_grid(app, &month, solar.year, solar.month);

        let page = horizontal(16);
        page.pack_start(&month, true, true, 0);
        let leaf = vertical(0);
        style(&leaf, "leaf");
        leaf.pack_start(&self.leaf_scene(app, selected), false, false, 0);
        let body = vertical(12);
        style(&body, "leaf-body");
        self.render_details(app, &body, selected);
        let details = scroll(&body);
        leaf.pack_start(&details, true, true, 0);
        page.pack_start(&leaf, false, false, 0);
        root.pack_start(&page, true, true, 0);
        self.set_spread(Rc::new(Spread::new(page, month, leaf, move |wide| {
            let policy = if wide {
                gtk::PolicyType::Automatic
            } else {
                gtk::PolicyType::Never
            };
            details.set_policy(gtk::PolicyType::Never, policy);
        })));
    }

    fn set_spread(&self, spread: Rc<Spread>) {
        spread.arrange(self.leaf_width.get());
        self.spread.replace(Some(spread));
    }

    fn render_grid(&self, app: &Rc<App>, root: &gtk::Box, year: i32, month: u32) {
        let loc = app.locale();
        let cfg = app.config.borrow();
        let selected = app.selected.get();
        let header = gtk::Grid::builder()
            .column_homogeneous(true)
            .column_spacing(4)
            .build();
        for (column, weekday) in [
            Weekday::Sat,
            Weekday::Sun,
            Weekday::Mon,
            Weekday::Tue,
            Weekday::Wed,
            Weekday::Thu,
            Weekday::Fri,
        ]
        .into_iter()
        .enumerate()
        {
            let label = text(loc.weekday(weekday, true), "weekday", loc);
            if weekday == Weekday::Fri {
                style(&label, "friday");
            }
            label.set_xalign(0.5);
            label.set_ellipsize(pango::EllipsizeMode::End);
            label.set_tooltip_text(Some(loc.weekday(weekday, false)));
            header.attach(&label, column as i32, 0, 1, 1);
        }
        root.pack_start(&header, false, false, 0);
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
        let grid = gtk::Grid::builder()
            .column_homogeneous(true)
            .row_homogeneous(true)
            .row_spacing(4)
            .column_spacing(4)
            .build();
        for cell in month_cells(year, month) {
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
            if holiday {
                style(&control, "public-holiday");
            }
            if day == selected {
                style(&control, "selected");
            }
            if day == app.today.get() {
                style(&control, "today");
            }
            // The marks keep their own line, so the numbers align in every cell.
            let marks = horizontal(2);
            marks.set_halign(gtk::Align::End);
            style(&marks, "marks");
            let occasion = app.repo.visible(day, &cfg.events).next().is_some();
            for (shown, mark, class) in [
                (has_entry, "◇", "accent"),
                (!holiday && occasion, "●", "dot"),
                (holiday, "◆", "holiday"),
            ] {
                if shown {
                    marks.pack_start(&text(mark, class, loc), false, false, 0);
                }
            }
            let numbers = vertical(0);
            numbers.set_valign(gtk::Align::Center);
            let number = text(&loc.number(cell.day), "day-number", loc);
            number.set_xalign(0.5);
            if holiday {
                style(&number, "holiday");
            } else if friday {
                style(&number, "friday");
            }
            numbers.pack_start(&number, false, false, 0);
            if cfg.calendar.show_gregorian_cell_numbers {
                let gregorian = text(&loc.number(day.day()), "marker", loc);
                gregorian.set_xalign(0.5);
                numbers.pack_start(&gregorian, false, false, 0);
            }
            let body = vertical(0);
            body.pack_start(&marks, false, false, 0);
            body.pack_start(&numbers, true, true, 0);
            control.add(&body);
            grid.attach(&control, cell.column, cell.row, 1, 1);
            self.cells.borrow_mut().insert(day, control);
        }
        // Six rows in every month keep the cells the same size while browsing.
        for row in 0..6 {
            if grid.child_at(0, row).is_none() && grid.child_at(6, row).is_none() {
                grid.attach(&gtk::Label::new(None), 0, row, 1, 1);
            }
        }
        root.pack_start(&grid, true, true, 0);

        let legend = horizontal(14);
        legend.set_halign(gtk::Align::Start);
        legend.set_margin_start(px(9));
        for (mark, class, key) in [
            ("●", "dot", "occasions"),
            ("◆", "holiday", "holiday"),
            ("◇", "accent", "personal_result"),
        ] {
            let pair = horizontal(5);
            pair.pack_start(&text(mark, class, loc), false, false, 0);
            pair.pack_start(&text(loc.t(key), "muted", loc), false, false, 0);
            legend.pack_start(&pair, false, false, 0);
        }
        root.pack_start(&legend, false, false, 0);
    }

    fn month_header(&self, app: &Rc<App>, loc: Locale, year: i32, month: u32) -> gtk::Box {
        let header = horizontal(8);
        let titles = vertical(0);
        let title = loc.number(format!(
            "{} {year}",
            loc.months(CalendarKind::Shamsi)[month as usize - 1]
        ));
        let month_title = gtk::Button::new();
        let content = horizontal(6);
        content.pack_start(&text(&title, "", loc), false, false, 0);
        content.pack_start(&theme::icon("pan-down-symbolic"), false, false, 0);
        month_title.add(&content);
        month_title.set_halign(gtk::Align::Start);
        style(&month_title, "month-title");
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
        self.picker_anchor.replace(Some(month_title.clone()));
        titles.pack_start(&month_title, false, false, 0);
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
        sub.set_ellipsize(pango::EllipsizeMode::End);
        sub.set_margin_start(px(9));
        titles.pack_start(&sub, false, false, 0);
        header.pack_start(&titles, true, true, 0);

        let actions = horizontal(2);
        actions.set_valign(gtk::Align::Center);
        let today = button(
            loc.t("today"),
            loc.t("today_help"),
            action(app, |app| app.shell.go_today(app)),
        );
        style(&today, "bordered");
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
        for (delta, key, arrow) in [
            (-1, "previous_month", if loc.rtl { "›" } else { "‹" }),
            (1, "next_month", if loc.rtl { "‹" } else { "›" }),
        ] {
            let step = button(
                arrow,
                loc.t(key),
                action(app, move |app| app.shell.move_month(app, delta)),
            );
            style(&step, "step");
            step.set_sensitive(shift_month(year, month, delta).is_some());
            actions.pack_start(&step, false, false, 0);
            if delta < 0 {
                actions.pack_start(&today, false, false, 0);
            }
        }
        header.pack_end(&actions, false, false, 0);
        header
    }

    /// The top of the leaf: the selected day's number over the season's landscape.
    fn leaf_scene(&self, app: &Rc<App>, day: NaiveDate) -> gtk::Overlay {
        let loc = app.locale();
        let cfg = app.config.borrow();
        let solar = jalali(day).unwrap();
        let scene = gtk::Overlay::new();
        let art = gtk::DrawingArea::new();
        art.set_size_request(-1, px(172));
        let weak = Rc::downgrade(app);
        art.connect_draw(move |area, cr| {
            if let Some(app) = weak.upgrade() {
                let cfg = app.config.borrow();
                let today = app.today.get();
                let (w, h) = (
                    f64::from(area.allocated_width()),
                    f64::from(area.allocated_height()),
                );
                // Only the top corners are round. The dates continue below.
                theme::rounded(cr, 0., 0., w, h + 15., 15.);
                cr.clip();
                cr.rectangle(0., 0., w, h);
                cr.clip();
                if cfg.appearance.scenic() {
                    let season = theme::season(&cfg, today, Some(solar.month));
                    app.artwork
                        .scene(cr, season, w, h, cfg.appearance.artwork_intensity);
                } else {
                    let palette = theme::palette(&cfg, today, Some(solar.month));
                    theme::source(cr, &palette.accent, 0.12);
                    let _ = cr.paint();
                }
            }
            glib::Propagation::Proceed
        });
        scene.add(&art);
        let content = vertical(0);
        content.set_valign(gtk::Align::Center);
        let date = if cfg.calendar.prefer_numerical_dates {
            loc.dates(day, &app.repo, true)[0].clone()
        } else {
            loc.number(format!(
                "{} {}",
                loc.months(CalendarKind::Shamsi)[solar.month as usize - 1],
                solar.year
            ))
        };
        for (value, class) in [
            (loc.weekday(day.weekday(), false), "leaf-date"),
            (loc.number(solar.day).as_str(), "leaf-day"),
            (date.as_str(), "leaf-date"),
        ] {
            let label = text(value, class, loc);
            label.set_xalign(0.5);
            content.pack_start(&label, false, false, 0);
        }
        scene.add_overlay(&content);

        let copy = gtk::MenuButton::new();
        copy.add(&theme::icon("edit-copy-symbolic"));
        copy.set_tooltip_text(Some(loc.t("copy_date")));
        accessible(&copy, loc.t("copy_date"));
        copy.set_halign(gtk::Align::End);
        copy.set_valign(gtk::Align::Start);
        copy.set_margin_top(px(8));
        copy.set_margin_end(px(8));
        // The menu inherits styles from its button's parents, so mark only these two.
        if cfg.appearance.scenic() {
            style(&content, "scenic");
            style(&copy, "over-scene");
        }
        let menu = gtk::Menu::new();
        style(&menu, "rooz");
        copy_items(app, &menu, day);
        menu.show_all();
        copy.set_popup(Some(&menu));
        scene.add_overlay(&copy);
        scene
    }

    fn render_details(&self, app: &Rc<App>, root: &gtk::Box, day: NaiveDate) {
        let loc = app.locale();
        let cfg = app.config.borrow();
        let dates = loc.dates(day, &app.repo, cfg.calendar.prefer_numerical_dates);
        let equivalents = vertical(4);
        for (key, date) in [("gregorian", &dates[1]), ("hijri", &dates[2])] {
            let row = horizontal(8);
            row.pack_start(&text(loc.t(key), "muted", loc), false, false, 0);
            let value = wrapped(date, "", loc);
            value.set_xalign(1.);
            row.pack_end(&value, true, true, 0);
            equivalents.pack_start(&row, false, false, 0);
        }
        root.pack_start(&equivalents, false, false, 0);
        let divider = || gtk::Separator::new(gtk::Orientation::Horizontal);
        root.pack_start(&divider(), false, false, 0);

        let events: Vec<_> = app.repo.visible(day, &cfg.events).collect();
        for event in &events {
            root.pack_start(&occasion(event, loc), false, false, 0);
        }
        if events.is_empty() {
            let message = wrapped(app.event_message(day), "muted", loc);
            root.pack_start(&message, false, false, 0);
        } else if !app.repo.known(day) {
            root.pack_start(&wrapped(loc.t("incomplete"), "muted", loc), false, false, 0);
        }
        drop(cfg);
        root.pack_start(&divider(), false, false, 0);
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
            let events: Vec<_> = app.repo.visible(day, &cfg.events).collect();
            if events.is_empty() {
                continue;
            }
            count += events.len();
            let description = format!("{}\n{}", app.full_date(day), loc.t("open_occasion"));
            let row = button(
                "",
                &description,
                action(app, move |app| app.select(day, false)),
            );
            style(&row, "surface");
            let body = horizontal(14);
            let date = vertical(0);
            date.set_size_request(px(58), -1);
            let number = text(&loc.number(cell.day), "entry-date", loc);
            if events.iter().any(|event| event.is_public_holiday) {
                style(&number, "holiday");
            } else if day.weekday() == Weekday::Fri {
                style(&number, "friday");
            }
            for label in [
                number,
                text(loc.weekday(day.weekday(), false), "muted", loc),
            ] {
                label.set_xalign(0.5);
                date.pack_start(&label, false, false, 0);
            }
            body.pack_start(&date, false, false, 0);
            let titles = vertical(8);
            titles.set_valign(gtk::Align::Center);
            for event in events {
                titles.pack_start(&occasion(event, loc), false, false, 0);
            }
            body.pack_start(&titles, true, true, 0);
            row.add(&body);
            root.pack_start(&row, false, false, 0);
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
        content.set_border_width(px(10) as u32);
        style(&popover, "rooz");
        popover.add(&content);
        self.year_picker.replace(Some(popover.clone()));
        let month = fill_picker(app, &content, selected.year, 0);
        popover.show_all();
        popover.popup();
        // The popover chooses its own focus while opening, so select the month afterward.
        month.grab_focus();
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
        let picking = self
            .year_picker
            .borrow()
            .as_ref()
            .is_some_and(WidgetExt::is_visible);
        if val == key::Escape {
            if picking {
                self.dismiss_picker();
            } else if self.active() == View::Calendar {
                self.window.hide();
            } else {
                app.show(View::Calendar);
            }
            return glib::Propagation::Stop;
        }
        // GTK moves the focus within an open picker.
        if picking || !matches!(self.active(), View::Calendar | View::Occasions) {
            return glib::Propagation::Proceed;
        }
        if val == key::F10 && event.state().contains(gdk::ModifierType::SHIFT_MASK) {
            let anchor = self.picker_anchor.borrow().clone();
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
        let choose = |app: &Rc<App>, tab: &'static str| {
            app.shell.about_section.replace(tab.into());
            app.shell.refresh(app);
        };
        let sections = ["about", "credits", "licenses"];
        root.pack_start(&tabs(app, &sections, &active, choose), false, false, 0);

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
        let page = self.preferences.borrow().clone();
        if let Some(page) = page.filter(|_| self.active() == View::Settings) {
            page.update(app);
        }
    }
}

/// Show a year and return the control to focus: the selected month when opening (`step` 0),
/// or the arrow just used to change the year.
fn fill_picker(app: &Rc<App>, root: &gtk::Box, year: i32, step: i32) -> gtk::Button {
    clear(root);
    let loc = app.locale();
    heading(root, loc.t("choose_month"), loc);
    let header = horizontal(5);
    root.pack_start(&header, false, false, 0);
    let weak = Rc::downgrade(app);
    let widget = root.downgrade();
    let prev = button(
        if loc.rtl { "›" } else { "‹" },
        loc.t("previous_year"),
        move || {
            if let (Some(app), Some(widget)) = (weak.upgrade(), widget.upgrade()) {
                fill_picker(&app, &widget, year - 1, -1).grab_focus();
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
                fill_picker(&app, &widget, year + 1, 1).grab_focus();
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
    root.pack_start(&grid, false, false, 0);
    let selected = jalali(app.selected.get()).unwrap();
    let today = jalali(app.today.get());
    // The first and last years disable one arrow, so keep the focus on the other.
    let mut focus = if (step < 0 && prev.is_sensitive()) || !next.is_sensitive() {
        prev
    } else {
        next
    };
    for (index, month) in loc.months(CalendarKind::Shamsi).iter().enumerate() {
        let m = index as u32 + 1;
        let control = button(
            month,
            &loc.number(format!("{month} {year}")),
            action(app, move |app| app.shell.choose_month(app, year, m)),
        );
        if (year, m) == (selected.year, selected.month) {
            style(&control, "selected");
            if step == 0 {
                focus = control.clone();
            }
        }
        if today.is_some_and(|day| (day.year, day.month) == (year, m)) {
            style(&control, "today");
        }
        grid.attach(&control, (index % 3) as i32, (index / 3) as i32, 1, 1);
    }
    root.show_all();
    focus
}

fn occasion(event: &Event, loc: Locale) -> gtk::Box {
    let holiday = event.is_public_holiday;
    let mut title = loc.event_title(event);
    let mut tags: Vec<_> = event.categories.iter().map(|key| loc.t(key)).collect();
    if holiday {
        title = format!("◆ {title}");
        tags.insert(0, loc.t("holiday"));
    }
    let entry = vertical(1);
    let class = if holiday { "holiday" } else { "" };
    entry.pack_start(&wrapped(&title, class, loc), false, false, 0);
    let tags = tags.join(if loc.rtl { "، " } else { ", " });
    entry.pack_start(&wrapped(&tags, "muted", loc), false, false, 0);
    entry
}

pub fn result_button(
    title: &str,
    detail: &str,
    loc: Locale,
    clicked: impl Fn() + 'static,
) -> gtk::Button {
    let control = button("", &format!("{title}\n{detail}"), clicked);
    style(&control, "surface");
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
    style(&submenu, "rooz");
    add(&submenu, Some(true));
    item.set_submenu(Some(&submenu));
    menu.append(&item);
}
