use super::{
    accessible, action, button, card::menu_item, clear, density, dress, entries, heading,
    horizontal, mark, preferences, px, scroll, style, swap, swapper, tabs, text, theme, vertical,
    wrapped,
};
use crate::{
    app::App,
    calendar::{
        gregorian, jalali, month_cells, month_length, month_page, shift_month, MAX_YEAR, MIN_YEAR,
    },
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
/// The part of the leaf with the large day number.
const LEAF_HEAD: i32 = 172;
const SETTINGS_HEIGHT: i32 = 452;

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

/// The calendar page. Its stacks stay in place, so a new month slides in and a new day fades in.
struct MonthPage {
    header: gtk::Box,
    weekdays: gtk::Box,
    grids: gtk::Stack,
    legend: gtk::Box,
    leaves: gtk::Stack,
    /// The scrolling part of the current leaf.
    details: Rc<RefCell<Option<gtk::ScrolledWindow>>>,
    spread: Rc<Spread>,
    shown: Cell<Option<(i32, u32)>>,
}

impl MonthPage {
    fn new(root: &gtk::Box) -> Self {
        let [header, weekdays] = [0, 0].map(horizontal);
        let grids = swapper(240);
        let legend = horizontal(16);
        legend.set_halign(gtk::Align::Start);
        legend.set_margin_start(px(9));
        let month = vertical(8);
        for (child, grows) in [
            (header.upcast_ref::<gtk::Widget>(), false),
            (weekdays.upcast_ref(), false),
            (grids.upcast_ref(), true),
            (legend.upcast_ref(), false),
        ] {
            month.pack_start(child, grows, grows, 0);
        }
        let leaves = swapper(180);
        leaves.set_vhomogeneous(false);
        let leaf = vertical(0);
        leaf.pack_start(&leaves, true, true, 0);
        let page = horizontal(16);
        page.pack_start(&month, true, true, 0);
        page.pack_start(&leaf, false, false, 0);
        root.pack_start(&page, true, true, 0);
        let details: Rc<RefCell<Option<gtk::ScrolledWindow>>> = Rc::default();
        let scrolling = details.clone();
        let spread = Spread::new(page, month, leaf, move |wide| {
            if let Some(details) = scrolling.borrow().as_ref() {
                scroll_when(details, wide);
            }
        });
        Self {
            header,
            weekdays,
            grids,
            legend,
            leaves,
            details,
            spread: Rc::new(spread),
            shown: Cell::new(None),
        }
    }
}

/// The month's list of occasions, which slides like the calendar.
struct OccasionsPage {
    header: gtk::Box,
    lists: gtk::Stack,
    shown: Cell<Option<(i32, u32)>>,
}

impl OccasionsPage {
    fn new(root: &gtk::Box) -> Self {
        let header = horizontal(0);
        root.pack_start(&header, false, false, 0);
        let lists = swapper(240);
        lists.set_vhomogeneous(false);
        root.pack_start(&lists, false, false, 0);
        Self {
            header,
            lists,
            shown: Cell::new(None),
        }
    }
}

/// Whether the navigation has room for its names.
fn is_wide(width: i32) -> bool {
    width >= px(660)
}

fn scroll_when(area: &gtk::ScrolledWindow, scrolls: bool) {
    let policy = if scrolls {
        gtk::PolicyType::Automatic
    } else {
        gtk::PolicyType::Never
    };
    area.set_policy(gtk::PolicyType::Never, policy);
}

struct MonthHeader {
    root: gtk::Box,
    loc: Locale,
    /// Opens the month picker.
    button: gtk::Button,
    title: gtk::Label,
    range: gtk::Label,
    steps: [gtk::Button; 2],
}

impl MonthHeader {
    fn new(app: &Rc<App>, loc: Locale) -> Self {
        let root = horizontal(8);
        let title = text("", "", loc);
        let button = gtk::Button::new();
        let content = horizontal(6);
        content.pack_start(&title, false, false, 0);
        content.pack_start(&theme::icon("pan-down-symbolic"), false, false, 0);
        button.add(&content);
        button.set_halign(gtk::Align::Start);
        style(&button, "month-title");
        button.set_tooltip_text(Some(loc.t("choose_month")));
        let weak = Rc::downgrade(app);
        button.connect_clicked(move |anchor| {
            if let Some(app) = weak.upgrade() {
                app.shell.open_picker(&app, anchor);
            }
        });
        let range = text("", "muted", loc);
        range.set_ellipsize(pango::EllipsizeMode::End);
        range.set_margin_start(px(9));
        let titles = vertical(0);
        titles.pack_start(&button, false, false, 0);
        titles.pack_start(&range, false, false, 0);
        root.pack_start(&titles, true, true, 0);

        let actions = horizontal(4);
        actions.set_valign(gtk::Align::Center);
        let today = super::button(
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
        actions.pack_start(&today, false, false, 0);
        let steps = [
            (-1, "previous_month", "go-previous-symbolic"),
            (1, "next_month", "go-next-symbolic"),
        ]
        .map(|(delta, key, icon)| {
            let move_month = action(app, move |app| app.shell.move_month(app, delta));
            let step = super::button("", loc.t(key), move_month);
            step.add(&theme::icon(icon));
            style(&step, "step");
            actions.pack_start(&step, false, false, 0);
            step
        });
        root.pack_end(&actions, false, false, 0);
        root.show_all();
        Self {
            root,
            loc,
            button,
            title,
            range,
            steps,
        }
    }

    fn update(&self, (year, month): (i32, u32)) {
        let loc = self.loc;
        let name = &loc.months(CalendarKind::Shamsi)[month as usize - 1];
        let title = loc.number(format!("{name} {year}"));
        self.title.set_text(&title);
        accessible(
            &self.button,
            &format!("{title} · {}", loc.t("choose_month")),
        );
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
        self.range.set_text(&loc.number(range));
        for (step, delta) in self.steps.iter().zip([-1, 1]) {
            step.set_sensitive(shift_month(year, month, delta).is_some());
        }
    }
}

fn weekday_names(loc: Locale) -> gtk::Grid {
    let names = gtk::Grid::builder()
        .column_homogeneous(true)
        .column_spacing(px(4))
        .build();
    for (column, weekday) in (0..).zip([
        Weekday::Sat,
        Weekday::Sun,
        Weekday::Mon,
        Weekday::Tue,
        Weekday::Wed,
        Weekday::Thu,
        Weekday::Fri,
    ]) {
        let label = text(loc.weekday(weekday, true), "weekday", loc);
        if weekday == Weekday::Fri {
            style(&label, "friday");
        }
        label.set_xalign(0.5);
        label.set_ellipsize(pango::EllipsizeMode::End);
        label.set_tooltip_text(Some(loc.weekday(weekday, false)));
        names.attach(&label, column, 0, 1, 1);
    }
    names.show_all();
    names
}

pub struct Shell {
    pub window: gtk::ApplicationWindow,
    layout: gtk::Box,
    sidebar: gtk::Box,
    navigation: gtk::ScrolledWindow,
    /// The names in the navigation, which a narrow window hides.
    names: RefCell<Vec<gtk::Label>>,
    wide: Cell<bool>,
    stack: gtk::Stack,
    panes: HashMap<&'static str, gtk::Box>,
    month: MonthPage,
    occasions: OccasionsPage,
    headers: RefCell<HashMap<&'static str, MonthHeader>>,
    active: Cell<View>,
    /// The window height to return to after Settings.
    tall: Cell<Option<i32>>,
    chrome: Cell<Option<(bool, View)>>,
    cells: RefCell<HashMap<NaiveDate, gtk::Button>>,
    year_picker: RefCell<Option<gtk::Popover>>,
    click: RefCell<Option<gtk::GestureMultiPress>>,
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
        dress(&window);
        style(&window, "calendar-theme");
        // On Windows the system draws the title bar, with its own buttons, shadow and effects.
        #[cfg(unix)]
        {
            let header = gtk::HeaderBar::new();
            header.set_show_close_button(true);
            window.set_titlebar(Some(&header));
        }

        let layout = horizontal(0);
        let sidebar = vertical(4);
        style(&sidebar, "sidebar");
        let navigation = scroll(&sidebar);
        layout.pack_start(&navigation, false, false, 0);
        let stack = gtk::Stack::new();
        stack.set_hhomogeneous(false);
        stack.set_vhomogeneous(false);
        stack.set_transition_duration(200);
        layout.pack_start(&stack, true, true, 0);
        window.add(&layout);

        let mut panes = HashMap::new();
        for view in View::ALL {
            let box_ = vertical(12);
            box_.set_border_width(px(16) as u32);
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
            names: RefCell::default(),
            wide: Cell::new(true),
            stack,
            month: MonthPage::new(&panes["calendar"]),
            occasions: OccasionsPage::new(&panes["occasions"]),
            headers: RefCell::default(),
            panes,
            active: Cell::new(View::Calendar),
            tall: Cell::new(None),
            chrome: Cell::new(None),
            cells: RefCell::new(HashMap::new()),
            year_picker: RefCell::new(None),
            click: RefCell::new(None),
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
        // Show the focus ring for the keyboard only. GTK keeps it after a click.
        let click = gtk::GestureMultiPress::new(&self.window);
        click.set_propagation_phase(gtk::PropagationPhase::Capture);
        click.connect_pressed(|click, _, _, _| {
            if let Some(window) = click.widget().and_downcast::<gtk::Window>() {
                window.set_focus_visible(false);
            }
        });
        self.click.replace(Some(click));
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

    /// A narrow window keeps only the icons of the navigation.
    fn navigate(&self) {
        let wide = is_wide(self.window.size().0);
        self.wide.set(wide);
        for name in self.names.borrow().iter() {
            name.set_visible(wide);
            if let Some(content) = name.parent() {
                content.set_halign(if wide {
                    gtk::Align::Fill
                } else {
                    gtk::Align::Center
                });
            }
            if let Some(control) = name.ancestor(gtk::Button::static_type()) {
                control.set_has_tooltip(!wide);
            }
        }
        let width = if wide { px(168) } else { -1 };
        self.sidebar.set_size_request(width, -1);
    }

    /// The width of the leaf, or nothing when both columns do not fit in the window.
    fn leaf_width(&self, app: &App, spread: &Spread, width: i32) -> Option<i32> {
        let pane = width - self.navigation.preferred_width().1;
        let scale = app.config.borrow().appearance.text_scale.max(1.) * density();
        let scaled = |value: i32| (f64::from(value) * scale).round() as i32;
        // Stack the leaf before the two columns stop the window from getting narrower.
        let needed = spread.content.preferred_width().0 + scaled(LEAF_WIDTH) + px(80);
        (pane >= needed).then(|| (pane * 3 / 10).clamp(scaled(LEAF_WIDTH), scaled(360)))
    }

    /// Fit the page to the window. GTK skips a new size that is set while it allocates, so
    /// each change waits for that to end.
    fn adapt(&self, app: &Rc<App>, width: i32) {
        let later = |change: fn(&Shell)| {
            let app = Rc::downgrade(app);
            glib::idle_add_local_once(move || {
                if let Some(app) = app.upgrade() {
                    change(&app.shell);
                }
            });
        };
        if is_wide(width) != self.wide.get() {
            // The new navigation leaves another width for the page, which comes back here.
            later(Self::navigate);
            return;
        }
        let Some(spread) = self.spread.borrow().clone() else {
            return;
        };
        let leaf_width = self.leaf_width(app, &spread, width);
        if self.leaf_width.replace(leaf_width) != leaf_width {
            later(|shell| {
                if let Some(spread) = shell.spread.borrow().as_ref() {
                    spread.arrange(shell.leaf_width.get());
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
        self.stack.set_transition_type(theme::effect(
            &app.config.borrow(),
            gtk::StackTransitionType::Crossfade,
        ));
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
        self.navigate();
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
            View::Calendar => self.render_month(app),
            View::Occasions => self.render_occasions(app),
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
        let focused = self
            .window
            .focused_widget()
            .is_some_and(|widget| widget.is_ancestor(&self.sidebar));
        clear(&self.sidebar);
        let mut names = Vec::new();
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
            let child = horizontal(12);
            child.pack_start(&theme::icon(icon), false, false, 0);
            let name = text(label, "", loc);
            name.show();
            name.set_no_show_all(true);
            child.pack_start(&name, true, true, 0);
            names.push(name);
            control.add(&child);
            if current == view {
                style(&control, "selected");
                selected = Some(control.clone());
            }
            if view == View::Settings {
                self.sidebar.pack_start(&vertical(0), true, true, 0);
            }
            self.sidebar.pack_start(&control, false, false, 0);
        }
        self.names.replace(names);
        self.sidebar.show_all();
        self.navigate();
        if focused {
            if let Some(control) = selected {
                control.grab_focus();
            }
        }
    }

    fn render_month(&self, app: &Rc<App>) {
        let page = &self.month;
        let loc = app.locale();
        let solar = jalali(app.selected.get()).unwrap();
        let month = (solar.year, solar.month);
        self.month_header(app, View::Calendar, &page.header, month);
        clear(&page.weekdays);
        page.weekdays.pack_start(&weekday_names(loc), true, true, 0);
        clear(&page.legend);
        for (kind, key) in [
            ("", "occasions"),
            ("off", "holiday"),
            ("note", "personal_result"),
        ] {
            let pair = horizontal(6);
            pair.pack_start(&mark(kind), false, false, 0);
            pair.pack_start(&text(loc.t(key), "muted", loc), false, false, 0);
            page.legend.pack_start(&pair, false, false, 0);
        }
        page.legend.show_all();

        let grid = self.grid(app, month);
        let effect = self.turn(app, &page.shown, month);
        swap(&page.grids, &grid, effect);
        let fade = if effect == gtk::StackTransitionType::None {
            effect
        } else {
            gtk::StackTransitionType::Crossfade
        };
        self.render_leaf(app, fade);
        self.set_spread(page.spread.clone());
    }

    /// A new month comes in from the side it is on. GTK mirrors this in Persian.
    fn turn(
        &self,
        app: &App,
        shown: &Cell<Option<(i32, u32)>>,
        month: (i32, u32),
    ) -> gtk::StackTransitionType {
        let effect = match shown.replace(Some(month)) {
            Some(before) if before < month => gtk::StackTransitionType::SlideLeft,
            Some(before) if before > month => gtk::StackTransitionType::SlideRight,
            _ => gtk::StackTransitionType::None,
        };
        // The whole page is already fading in after a change of view.
        if self.stack.is_transition_running() {
            return gtk::StackTransitionType::None;
        }
        theme::effect(&app.config.borrow(), effect)
    }

    /// Move the selection inside the month on the page, which needs no new grid.
    pub fn select(&self, app: &Rc<App>, before: NaiveDate, day: NaiveDate) -> bool {
        let month = jalali(day).map(|solar| (solar.year, solar.month));
        if self.active() != View::Calendar
            || !self.window.is_visible()
            || self.month.shown.get() != month
        {
            return false;
        }
        self.dismiss_picker();
        if before != day {
            let cells = self.cells.borrow();
            if let Some(cell) = cells.get(&before) {
                cell.style_context().remove_class("selected");
            }
            if let Some(cell) = cells.get(&day) {
                style(cell, "selected");
            }
            let fade = theme::effect(&app.config.borrow(), gtk::StackTransitionType::Crossfade);
            self.render_leaf(app, fade);
        }
        self.window.present();
        true
    }

    fn render_leaf(&self, app: &Rc<App>, effect: gtk::StackTransitionType) {
        let day = app.selected.get();
        let leaf = vertical(0);
        style(&leaf, "leaf");
        self.connect_scene(app, &leaf, day);
        leaf.pack_start(&self.leaf_head(app, day), false, false, 0);
        let body = vertical(12);
        style(&body, "leaf-body");
        self.render_details(app, &body, day);
        // The details sit at the bottom and let the landscape use the rest of the leaf.
        body.set_valign(gtk::Align::End);
        let details = scroll(&body);
        scroll_when(&details, self.leaf_width.get().is_some());
        leaf.pack_start(&details, true, true, 0);
        self.month.details.replace(Some(details));
        swap(&self.month.leaves, &leaf, effect);
    }

    fn set_spread(&self, spread: Rc<Spread>) {
        spread.arrange(self.leaf_width.get());
        self.spread.replace(Some(spread));
    }

    fn grid(&self, app: &Rc<App>, (year, month): (i32, u32)) -> gtk::Grid {
        let loc = app.locale();
        let cfg = app.config.borrow();
        let selected = app.selected.get();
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
            .row_spacing(px(4))
            .column_spacing(px(4))
            .build();
        let mut cells = HashMap::new();
        for cell in month_page(year, month) {
            let day = cell.date;
            let holiday = cfg.events.show_public_holidays && app.repo.holiday(day);
            let friday = day.weekday() == Weekday::Fri;
            let has_entry = items.iter().any(|item| item.occurs_on(day));
            let titles: Vec<_> = app
                .repo
                .visible(day, &cfg.events)
                .map(|event| loc.event_title(event))
                .collect();
            let mut summary = app.full_date(day);
            if holiday {
                summary.push_str(&format!("\n{}", loc.t("holiday")));
            }
            if has_entry {
                summary.push_str(&format!("\n{}", loc.t("personal_result")));
            }
            for title in &titles {
                summary.push_str(&format!("\n{title}"));
            }
            let control = button("", "", action(app, move |app| app.select(day, true)));
            accessible(&control, &summary);
            // The cell shows everything else.
            if !titles.is_empty() {
                control.set_tooltip_text(Some(&titles.join("\n")));
            }
            style(&control, "day");
            for (applies, class) in [
                (holiday, "public-holiday"),
                (day == selected, "selected"),
                (day == app.today.get(), "today"),
                (
                    jalali(day).is_some_and(|solar| solar.month != month),
                    "outside",
                ),
            ] {
                if applies {
                    style(&control, class);
                }
            }
            let body = vertical(0);
            body.set_valign(gtk::Align::Center);
            let number = text(&loc.number(cell.day), "day-number", loc);
            number.set_xalign(0.5);
            if holiday {
                style(&number, "holiday");
            } else if friday {
                style(&number, "friday");
            }
            body.pack_start(&number, false, false, 0);
            if cfg.calendar.show_gregorian_cell_numbers {
                let gregorian = text(&loc.number(day.day()), "marker", loc);
                gregorian.set_xalign(0.5);
                body.pack_start(&gregorian, false, false, 0);
            }
            // The marks keep their own line, so the numbers align in every cell.
            let marks = horizontal(4);
            marks.set_halign(gtk::Align::Center);
            style(&marks, "marks");
            if !holiday && !titles.is_empty() {
                marks.pack_start(&mark(""), false, false, 0);
            }
            if has_entry {
                marks.pack_start(&mark("note"), false, false, 0);
            }
            body.pack_start(&marks, false, false, 0);
            control.add(&body);
            grid.attach(&control, cell.column, cell.row, 1, 1);
            cells.insert(day, control);
        }
        self.cells.replace(cells);
        grid
    }

    /// The month's name and the buttons that change it. They stay in place while browsing.
    fn month_header(&self, app: &Rc<App>, view: View, root: &gtk::Box, month: (i32, u32)) {
        let loc = app.locale();
        let mut headers = self.headers.borrow_mut();
        let header = headers
            .entry(view.id())
            .and_modify(|header| {
                if header.loc != loc {
                    *header = MonthHeader::new(app, loc);
                }
            })
            .or_insert_with(|| MonthHeader::new(app, loc));
        header.update(month);
        if header.root.parent().is_none() {
            clear(root);
            root.pack_start(&header.root, true, true, 0);
        }
        self.picker_anchor.replace(Some(header.button.clone()));
    }

    /// Paint the season's landscape behind the whole leaf. The details cover its lower part.
    fn connect_scene(&self, app: &Rc<App>, leaf: &gtk::Box, day: NaiveDate) {
        let weak = Rc::downgrade(app);
        leaf.connect_draw(move |leaf, cr| {
            if let Some(app) = weak.upgrade() {
                let cfg = app.config.borrow();
                let today = app.today.get();
                let month = jalali(day).map(|solar| solar.month);
                let size = (
                    f64::from(leaf.allocated_width()),
                    f64::from(leaf.allocated_height()),
                );
                let _ = cr.save();
                let corner = theme::LEAF_CORNER * density();
                theme::rounded(cr, 0., 0., size.0, size.1, corner);
                cr.clip();
                if cfg.appearance.scenic() {
                    let season = theme::season(&cfg, today, month);
                    let head = f64::from(px(LEAF_HEAD));
                    let strength = cfg.appearance.artwork_intensity;
                    app.artwork.scene(cr, season, size, head, strength);
                } else {
                    let palette = theme::palette(&cfg, today, month);
                    theme::source(cr, palette.panel, 1.);
                    let _ = cr.paint();
                    theme::source(cr, &palette.accent, 0.12);
                    let _ = cr.paint();
                }
                let _ = cr.restore();
            }
            glib::Propagation::Proceed
        });
    }

    /// The top of the leaf: the selected day's number over the season's landscape.
    fn leaf_head(&self, app: &Rc<App>, day: NaiveDate) -> gtk::Overlay {
        let loc = app.locale();
        let cfg = app.config.borrow();
        let solar = jalali(day).unwrap();
        let head = gtk::Overlay::new();
        let content = vertical(0);
        content.set_size_request(-1, px(LEAF_HEAD));
        let lines = vertical(0);
        lines.set_valign(gtk::Align::Center);
        content.pack_start(&lines, true, true, 0);
        let mut weekday = loc.weekday(day.weekday(), false).to_string();
        if day == app.today.get() {
            let comma = if loc.rtl { '،' } else { ',' };
            weekday = format!("{}{comma} {weekday}", loc.t("today"));
        }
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
            (weekday.as_str(), "leaf-date"),
            (loc.number(solar.day).as_str(), "leaf-day"),
            (date.as_str(), "leaf-date"),
        ] {
            let label = text(value, class, loc);
            label.set_xalign(0.5);
            lines.pack_start(&label, false, false, 0);
        }
        head.add(&content);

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
        head.add_overlay(&copy);
        head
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

    fn render_occasions(&self, app: &Rc<App>) {
        let loc = app.locale();
        let solar = jalali(app.selected.get()).unwrap();
        let (year, month) = (solar.year, solar.month);
        self.cells.borrow_mut().clear();
        self.spread.replace(None);
        let page = &self.occasions;
        self.month_header(app, View::Occasions, &page.header, (year, month));
        let root = &vertical(8);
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
            root.pack_start(
                &wrapped(loc.t("empty_month"), "muted", loc),
                false,
                false,
                0,
            );
        }
        let effect = self.turn(app, &page.shown, (year, month));
        swap(&page.lists, root, effect);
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
        let picker = self.year_picker.take();
        if let Some(picker) = picker {
            picker.popdown();
        }
    }

    fn open_picker(&self, app: &Rc<App>, anchor: &gtk::Button) {
        self.dismiss_picker();
        // GTK hides a popover while the page is scrolled past the button it belongs to.
        let area = anchor.ancestor(gtk::ScrolledWindow::static_type());
        if let Some(area) = area.and_downcast::<gtk::ScrolledWindow>() {
            area.vadjustment().set_value(0.);
        }
        let selected = jalali(app.selected.get()).unwrap();
        let popover = gtk::Popover::new(Some(anchor));
        let content = vertical(8);
        content.set_border_width(px(10) as u32);
        style(&popover, "rooz");
        popover.add(&content);
        self.year_picker.replace(Some(popover.clone()));
        let month = fill_picker(app, &content, selected.year, 0);
        // It stays visible while it fades out, but the shortcuts work again at once.
        let weak = Rc::downgrade(app);
        popover.connect_closed(move |popover| {
            if let Some(app) = weak.upgrade() {
                let mut picker = app.shell.year_picker.borrow_mut();
                if picker.as_ref() == Some(popover) {
                    picker.take();
                }
            }
        });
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
        let picking = self.year_picker.borrow().is_some();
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
    let prev = button("", loc.t("previous_year"), move || {
        if let (Some(app), Some(widget)) = (weak.upgrade(), widget.upgrade()) {
            fill_picker(&app, &widget, year - 1, -1).grab_focus();
        }
    });
    prev.add(&theme::icon("go-previous-symbolic"));
    prev.set_sensitive(year > MIN_YEAR);
    header.pack_start(&prev, false, false, 0);
    let title = text(&loc.number(year), "heading", loc);
    title.set_xalign(0.5);
    header.pack_start(&title, true, true, 0);
    let weak = Rc::downgrade(app);
    let widget = root.downgrade();
    let next = button("", loc.t("next_year"), move || {
        if let (Some(app), Some(widget)) = (weak.upgrade(), widget.upgrade()) {
            fill_picker(&app, &widget, year + 1, 1).grab_focus();
        }
    });
    next.add(&theme::icon("go-next-symbolic"));
    next.set_sensitive(year < MAX_YEAR);
    header.pack_start(&next, false, false, 0);
    let grid = gtk::Grid::builder()
        .column_homogeneous(true)
        .row_spacing(px(4))
        .column_spacing(px(4))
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
    let mut tags: Vec<_> = event.categories.iter().map(|key| loc.t(key)).collect();
    if holiday {
        tags.insert(0, loc.t("holiday"));
    }
    let entry = horizontal(8);
    let point = mark(if holiday { "off" } else { "" });
    // Level with the first line of the title.
    point.set_valign(gtk::Align::Start);
    point.set_margin_top(px(if holiday { 6 } else { 8 }));
    entry.pack_start(&point, false, false, 0);
    let lines = vertical(1);
    let class = if holiday { "holiday" } else { "" };
    let title = wrapped(&loc.event_title(event), class, loc);
    lines.pack_start(&title, false, false, 0);
    let tags = tags.join(if loc.rtl { "، " } else { ", " });
    lines.pack_start(&wrapped(&tags, "muted", loc), false, false, 0);
    entry.pack_start(&lines, true, true, 0);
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
