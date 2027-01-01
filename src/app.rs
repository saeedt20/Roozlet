use crate::{
    calendar::{civil_day, clamp_day, jalali},
    config::Config,
    events::Repository,
    locale::Locale,
    notifications::Notifier,
    personal::Store,
    ui::{
        card::Card,
        direction,
        shell::{Shell, View},
        theme,
    },
};
use anyhow::Result;
use chrono::{Datelike, NaiveDate, Utc};
use gtk::{gdk, gio, glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub const COMMANDS: [&str; 9] = [
    "--widget",
    "--calendar",
    "--search",
    "--personal",
    "--settings",
    "--reset-position",
    "--quit",
    "--check-data",
    "--version",
];

pub fn run(mut args: Vec<String>) -> u8 {
    #[cfg(windows)]
    crate::windows::attach_console();
    if args.is_empty() {
        args.push("rooz".into());
    }
    if args.len() > 2 {
        eprintln!("Usage: rooz [{}]", COMMANDS.join(" | "));
        return 2;
    }
    match args.get(1).map(String::as_str) {
        Some("-h" | "--help") => {
            println!(
                "Roozlet — Persian calendar for {}\n\nUsage: rooz [{}]",
                if cfg!(windows) { "Windows" } else { "Xfce" },
                COMMANDS.join(" | ")
            );
            return 0;
        }
        Some("--version") => {
            println!("Roozlet {}", env!("CARGO_PKG_VERSION"));
            return 0;
        }
        Some("--check-data") => {
            let repo = Repository::load();
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "datasets": repo.reports,
                    "issues": repo.errors,
                    "conversion_range": "1350–1450",
                    "hijri_policy": "Official 1405 only; unavailable elsewhere",
                }))
                .expect("serializable calendar report")
            );
            return u8::from(!repo.errors.is_empty());
        }
        Some(command) if !COMMANDS.contains(&command) => {
            eprintln!("rooz: unrecognized option {command}. Use --help.");
            return 2;
        }
        _ => {}
    }
    #[cfg(windows)]
    if crate::windows::forward(args.get(1).map_or("", String::as_str)) {
        return 0;
    }
    #[cfg(windows)]
    if !crate::windows::use_fontconfig() {
        eprintln!("Roozlet: the font settings could not be loaded.");
    }
    if gtk::init().is_err() {
        eprintln!(
            "Roozlet needs a graphical display. Use --check-data or --version without a desktop."
        );
        return 1;
    }
    theme::register_gtk_names();
    let application = gtk::Application::new(
        Some("org.roozcalendar.Rooz"),
        if cfg!(windows) {
            // `windows::forward` has already found out that this is the only copy.
            gio::ApplicationFlags::HANDLES_COMMAND_LINE | gio::ApplicationFlags::NON_UNIQUE
        } else {
            gio::ApplicationFlags::HANDLES_COMMAND_LINE
        },
    );
    let current: Rc<RefCell<Option<Rc<App>>>> = Rc::new(RefCell::new(None));
    let state = current.clone();
    let respond = move |application: &gtk::Application, command: &str| {
        if command == "--quit" {
            application.quit();
            return 0;
        }
        let (app, was_running) = if let Some(app) = state.borrow().as_ref() {
            (app.clone(), true)
        } else {
            match App::new(application) {
                Ok(app) => (app, false),
                Err(error) => {
                    eprintln!("Roozlet: {error:#}");
                    return 1;
                }
            }
        };
        if !was_running {
            state.replace(Some(app.clone()));
        }
        match command {
            "--widget" => {}
            "--settings" => app.show(View::Settings),
            "--search" => app.show(View::Search),
            "--personal" => app.show(View::Personal),
            "--reset-position" => app.reset_position(),
            "--calendar" => app.show(app.shell.active()),
            "" if was_running => app.show(app.shell.active()),
            _ => {}
        }
        0
    };
    let respond = Rc::new(respond);
    #[cfg(windows)]
    {
        let (respond, application) = (respond.clone(), application.downgrade());
        crate::windows::listen(move |command| {
            if let Some(application) = application.upgrade() {
                respond(&application, command);
            }
        });
    }
    application.connect_command_line(move |application, cmd| {
        let args = cmd.arguments();
        let command = args.get(1).and_then(|arg| arg.to_str()).unwrap_or_default();
        respond(application, command)
    });
    application.connect_shutdown(move |_| {
        if let Some(app) = current.borrow_mut().take() {
            if let Some(source) = app.timer.take() {
                source.remove();
            }
            app.notifier.close();
            app.card.cancel_position_save();
        }
    });
    application.run_with_args(&args).value() as u8
}

pub struct App {
    pub application: gtk::Application,
    pub config: RefCell<Config>,
    pub config_recovered: bool,
    pub fonts_loaded: bool,
    pub today: Cell<NaiveDate>,
    pub selected: Cell<NaiveDate>,
    pub repo: Repository,
    pub personal: RefCell<Option<Store>>,
    pub personal_error: Cell<bool>,
    pub last_deleted: RefCell<Option<String>>,
    pub notification_available: Cell<Option<bool>>,
    pub artwork: theme::Artwork,
    pub card: Card,
    pub shell: Shell,
    pub notifier: Notifier,
    provider: gtk::CssProvider,
    timer: Cell<Option<glib::SourceId>>,
}

impl App {
    fn new(application: &gtk::Application) -> Result<Rc<Self>> {
        let (config, recovered) = Config::load(&Config::path())?;
        // GTK's internal title-bar buttons and popup controls use the process default.
        gtk::Widget::set_default_direction(direction(Locale::from(&config)));
        let now = civil_day(&config.timezone, Utc::now());
        let personal = match Store::open(&Store::path()) {
            Ok(store) => Some(store),
            Err(error) => {
                eprintln!("Roozlet: personal data could not be opened: {error}");
                None
            }
        };
        let fonts_loaded = theme::register_fonts();
        let screen = gdk::Screen::default().expect("initialized GTK display");
        let provider = gtk::CssProvider::new();
        gtk::StyleContext::add_provider_for_screen(
            &screen,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        let app = Rc::new(Self {
            application: application.clone(),
            config: RefCell::new(config),
            config_recovered: recovered,
            fonts_loaded,
            today: Cell::new(now),
            selected: Cell::new(clamp_day(now)),
            repo: Repository::load(),
            personal_error: Cell::new(personal.is_none()),
            personal: RefCell::new(personal),
            last_deleted: RefCell::new(None),
            notification_available: Cell::new(None),
            artwork: theme::Artwork::default(),
            card: Card::new(application),
            shell: Shell::new(application),
            notifier: Notifier::default(),
            provider,
            timer: Cell::new(None),
        });
        app.card.connect(&app);
        app.shell.connect(&app);
        app.apply_theme();
        app.card.update(&app);
        app.card.window.show_all();
        let weak = Rc::downgrade(&app);
        app.timer
            .set(Some(glib::timeout_add_seconds_local(30, move || {
                let Some(app) = weak.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                app.reconcile();
                glib::ControlFlow::Continue
            })));
        app.notifier.tick(&app);
        Ok(app)
    }

    pub fn locale(&self) -> Locale {
        Locale::from(&*self.config.borrow())
    }

    pub fn event_message(&self, day: NaiveDate) -> &'static str {
        self.locale().t(if !self.repo.events(day).is_empty() {
            "filtered"
        } else if self.repo.known(day) && day == self.today.get() {
            "none"
        } else if self.repo.known(day) {
            "empty"
        } else if self.repo.errors.is_empty() {
            "incomplete"
        } else {
            "unavailable"
        })
    }

    pub fn full_date(&self, day: NaiveDate) -> String {
        let loc = self.locale();
        let dates = loc.dates(
            day,
            &self.repo,
            self.config.borrow().calendar.prefer_numerical_dates,
        );
        format!(
            "{}\n{}",
            loc.weekday(day.weekday(), false),
            dates.join("\n")
        )
    }

    pub fn copy(&self, day: NaiveDate, index: Option<usize>, numerical: Option<bool>) {
        let dates = self.locale().dates(
            day,
            &self.repo,
            numerical.unwrap_or(self.config.borrow().calendar.prefer_numerical_dates),
        );
        let text = index.map_or_else(|| dates.join("\n"), |index| dates[index].clone());
        let clipboard = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
        clipboard.set_text(&text);
        clipboard.store();
    }

    pub fn show(self: &Rc<Self>, view: View) {
        self.shell.show(self, view);
    }

    pub fn select(self: &Rc<Self>, day: NaiveDate, focus: bool) {
        let day = clamp_day(day);
        let before = self.selected.replace(day);
        if !self.shell.select(self, before, day) {
            self.show(View::Calendar);
        }
        if focus {
            self.shell.focus_selected(self.selected.get());
        }
    }

    pub fn change(self: &Rc<Self>, apply: impl FnOnce(&mut Config)) {
        let mut next = self.config.borrow().clone();
        let old_language = next.language.clone();
        let old_digits = next.digits.clone();
        apply(&mut next);
        if let Err(error) = next.save(&Config::path()) {
            self.error(&error.to_string());
            self.shell.invalidate_preferences();
            self.shell.refresh(self);
            return;
        }
        let language_changed = next.language != old_language;
        let locale_changed = language_changed || next.digits != old_digits;
        let day = civil_day(&next.timezone, Utc::now());
        let day_changed = self.today.replace(day) != day;
        self.config.replace(next);
        if language_changed {
            gtk::Widget::set_default_direction(direction(self.locale()));
        }
        if locale_changed {
            self.shell.invalidate_preferences();
        }
        self.apply_theme();
        self.card.update(self);
        if self.shell.window.is_visible() {
            self.shell.refresh(self);
        }
        if day_changed || self.config.borrow().personal.notifications_enabled {
            self.notifier.tick(self);
        }
    }

    pub fn reset_position(self: &Rc<Self>) {
        self.card.cancel_position_save();
        self.change(|config| {
            config.window.position = None;
            config.window.monitor = "primary".into();
        });
    }

    pub fn apply_theme(&self) {
        let cfg = self.config.borrow();
        let viewed = matches!(self.shell.active(), View::Calendar | View::Occasions)
            .then(|| jalali(self.selected.get()).unwrap().month);
        theme::apply(&self.provider, &cfg, self.today.get(), viewed);
    }

    fn reconcile(self: &Rc<Self>) {
        let date = civil_day(&self.config.borrow().timezone, Utc::now());
        if self.today.replace(date) != date {
            self.apply_theme();
            self.card.update(self);
            self.shell.refresh(self);
        }
        self.notifier.tick(self);
    }

    pub fn personal_changed(self: &Rc<Self>) {
        self.personal_error.set(false);
        self.shell.refresh(self);
        self.notifier.tick(self);
    }

    pub fn personal_failed(&self, error: &anyhow::Error) {
        eprintln!("Roozlet: {error}");
        self.personal_error.set(true);
        self.shell.update_personal_status(self);
    }

    pub fn error(&self, message: &str) {
        let parent = if self.shell.window.is_visible() {
            &self.shell.window
        } else {
            &self.card.window
        };
        let dialog = gtk::MessageDialog::new(
            Some(parent),
            gtk::DialogFlags::MODAL,
            gtk::MessageType::Error,
            gtk::ButtonsType::None,
            message,
        );
        crate::ui::dress(&dialog);
        dialog.add_button(self.locale().t("close"), gtk::ResponseType::Close);
        dialog.set_default_response(gtk::ResponseType::Close);
        dialog.connect_response(|dialog, _| {
            // No further access to this transient is needed after its response.
            unsafe {
                dialog.destroy();
            }
        });
        dialog.show();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{calendar::gregorian, personal::Item, ui::shell::LEAF_WIDTH};
    use chrono::Duration;
    use glib::variant::ToVariant;
    use std::{
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc, Mutex,
        },
        time::{Duration as WallTime, Instant},
    };

    const NOTIFICATION_SERVICE: &str = "org.freedesktop.Notifications";
    const NOTIFICATION_PATH: &str = "/org/freedesktop/Notifications";
    const NOTIFICATION_INTERFACE: &str = r#"
        <node><interface name="org.freedesktop.Notifications">
          <method name="GetCapabilities"><arg type="as" direction="out"/></method>
          <method name="Notify">
            <arg type="s" direction="in"/><arg type="u" direction="in"/><arg type="s" direction="in"/>
            <arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="as" direction="in"/>
            <arg type="a{sv}" direction="in"/><arg type="i" direction="in"/><arg type="u" direction="out"/>
          </method>
          <signal name="ActionInvoked"><arg type="u"/><arg type="s"/></signal>
        </interface></node>
    "#;

    #[track_caller]
    fn iterate_until(predicate: impl Fn() -> bool) {
        let deadline = Instant::now() + WallTime::from_secs(6);
        let context = glib::MainContext::default();
        while !predicate() {
            assert!(
                Instant::now() < deadline,
                "GTK or D-Bus operation timed out"
            );
            context.iteration(false);
            std::thread::sleep(WallTime::from_millis(5));
        }
    }

    fn widgets(widget: &gtk::Widget) -> Vec<gtk::Widget> {
        let mut list = vec![widget.clone()];
        if let Some(container) = widget.downcast_ref::<gtk::Container>() {
            for child in container.children() {
                list.extend(widgets(&child));
            }
        }
        list
    }

    fn window_buttons(window: &gtk::ApplicationWindow) -> Vec<(i32, &'static str)> {
        fn collect(
            widget: &gtk::Widget,
            window: &gtk::ApplicationWindow,
            buttons: &mut Vec<(i32, &'static str)>,
        ) {
            let style = widget.style_context();
            if style.has_class("titlebutton") {
                for name in ["close", "maximize", "minimize"] {
                    if style.has_class(name) {
                        if let Some((x, _)) = widget.translate_coordinates(window, 0, 0) {
                            buttons.push((x, name));
                        }
                    }
                }
            }
            if let Some(container) = widget.downcast_ref::<gtk::Container>() {
                container.forall(|child| collect(child, window, buttons));
            }
        }
        let mut buttons = Vec::new();
        collect(&window.titlebar().unwrap(), window, &mut buttons);
        buttons.sort_unstable();
        buttons
    }

    fn check_window_buttons(window: &gtk::ApplicationWindow, rtl: bool) {
        iterate_until(|| {
            let buttons = window_buttons(window);
            buttons.len() == 3
                && buttons.windows(2).all(|pair| pair[0].0 < pair[1].0)
                && buttons
                    .iter()
                    .all(|(x, _)| (*x < window.allocated_width() / 2) == rtl)
        });
        let order: Vec<_> = window_buttons(window)
            .into_iter()
            .map(|(_, name)| name)
            .collect();
        let expected = if rtl {
            ["close", "maximize", "minimize"]
        } else {
            ["minimize", "maximize", "close"]
        };
        assert_eq!(order, expected);
    }

    fn check_direction(root: &gtk::Widget, expected: gtk::TextDirection) {
        for widget in widgets(root) {
            let direction = if widget.style_context().has_class("license-body") {
                gtk::TextDirection::Ltr
            } else {
                expected
            };
            assert_eq!(widget.direction(), direction, "{}", widget.type_());
            let popup = widget
                .downcast_ref::<gtk::MenuButton>()
                .and_then(gtk::prelude::MenuButtonExt::popup)
                .map(|menu| menu.upcast())
                .or_else(|| {
                    widget
                        .downcast_ref::<gtk::MenuItem>()
                        .and_then(|item| item.submenu())
                });
            if let Some(popup) = popup {
                check_direction(&popup, expected);
            }
        }
    }

    fn check_week_order(root: &gtk::Widget, loc: Locale) {
        let find_day = |weekday| {
            widgets(root)
                .into_iter()
                .filter_map(|widget| widget.downcast::<gtk::Label>().ok())
                .find(|label| label.text() == loc.weekday(weekday, true))
                .unwrap()
        };
        let saturday = find_day(chrono::Weekday::Sat);
        let friday = find_day(chrono::Weekday::Fri);
        let positions = || {
            Some((
                saturday.translate_coordinates(root, 0, 0)?.0,
                friday.translate_coordinates(root, 0, 0)?.0,
            ))
        };
        iterate_until(|| positions().is_some_and(|(sat, fri)| sat != fri));
        let (sat, fri) = positions().unwrap();
        assert_eq!(sat > fri, loc.rtl);
    }

    fn check_picker_keys(app: &Rc<App>, day: NaiveDate) {
        use gdk::keys::constants as key;
        let window = &app.shell.window;
        let send = |key: gdk::keys::Key, modifiers| {
            assert!(gtk::test_widget_send_key(window, *key, modifiers));
        };
        let focused_label = || {
            window
                .focused_widget()
                .filter(|widget| widget.ancestor(gtk::Popover::static_type()).is_some())
                // Arrow keys need the button positions from the first layout.
                .filter(|widget| widget.allocated_width() > 1)
                .and_downcast::<gtk::Button>()
                // The arrows beside the year have an icon instead of a label.
                .and_then(|button| button.label().or_else(|| button.tooltip_text()))
        };
        let months = app.locale().months(crate::locale::CalendarKind::Shamsi);
        let wait_for = |month: usize| {
            iterate_until(|| focused_label().as_deref() == Some(months[month - 1].as_str()));
            assert_eq!(app.selected.get(), day);
        };
        // The picker lays out three months per row, mirrored in Persian. It opens on Mehr.
        send(key::F10, gdk::ModifierType::SHIFT_MASK);
        wait_for(7);
        for (key, month) in [
            (key::Left, 8),
            (key::Down, 11),
            (key::Right, 10),
            (key::Up, 7),
        ] {
            send(key, gdk::ModifierType::empty());
            wait_for(month);
        }
        // Changing the year keeps the focus on its arrow, so it can be pressed again.
        for (key, month) in [(key::Up, 4), (key::Up, 1)] {
            send(key, gdk::ModifierType::empty());
            wait_for(month);
        }
        let wait_for_year = |arrow: &str, year: i32| {
            iterate_until(|| {
                focused_label().as_deref() == Some(arrow)
                    && window.focused_widget().is_some_and(|arrow| {
                        let header = arrow.parent().unwrap();
                        widgets(&header)
                            .into_iter()
                            .filter_map(|widget| widget.downcast::<gtk::Label>().ok())
                            .any(|label| label.text() == app.locale().number(year))
                    })
            });
            assert_eq!(app.selected.get(), day);
        };
        send(key::Up, gdk::ModifierType::empty());
        wait_for_year(app.locale().t("previous_year"), 1405);
        for year in [1404, 1403] {
            send(key::Return, gdk::ModifierType::empty());
            wait_for_year(app.locale().t("previous_year"), year);
        }
        send(key::Left, gdk::ModifierType::empty());
        wait_for_year(app.locale().t("next_year"), 1403);
        for year in [1404, 1405] {
            send(key::Return, gdk::ModifierType::empty());
            wait_for_year(app.locale().t("next_year"), year);
        }
        // Calendar shortcuts must not move the hidden selection while the picker is open.
        for key in [key::Page_Down, key::Home, key::End] {
            send(key, gdk::ModifierType::empty());
        }
        send(key::Down, gdk::ModifierType::empty());
        wait_for(3);
        send(key::Escape, gdk::ModifierType::empty());
        iterate_until(|| focused_label().is_none());
        assert_eq!(app.selected.get(), day);
        assert!(window.is_visible());

        send(key::F10, gdk::ModifierType::SHIFT_MASK);
        wait_for(7);
        send(key::Left, gdk::ModifierType::empty());
        wait_for(8);
        send(key::Return, gdk::ModifierType::empty());
        iterate_until(|| app.selected.get() == gregorian(1405, 8, 20).unwrap());
        app.select(day, false);
    }

    fn check_effects(app: &Rc<App>, day: NaiveDate) {
        let stacks = || {
            widgets(app.shell.window.upcast_ref())
                .into_iter()
                .filter(|widget| widget.is_mapped())
                .filter_map(|widget| widget.downcast::<gtk::Stack>().ok())
                .collect::<Vec<_>>()
        };
        let running = || {
            let effects = stacks().into_iter().filter(|s| s.is_transition_running());
            effects.map(|s| s.transition_type()).collect::<Vec<_>>()
        };
        use gtk::StackTransitionType::{Crossfade, SlideLeft, SlideRight};
        iterate_until(|| running().is_empty());
        // A day in the same month fades in, and another month comes from its own side.
        app.select(day + chrono::Duration::days(1), true);
        assert_eq!(running(), [Crossfade]);
        iterate_until(|| running().is_empty());
        for (distance, slide) in [(40, SlideLeft), (0, SlideRight)] {
            app.select(day + chrono::Duration::days(distance), true);
            assert_eq!(running(), [slide, Crossfade]);
            iterate_until(|| running().is_empty());
        }
        // What was shown before is gone once the effect has ended.
        let single = || stacks().iter().skip(1).all(|s| s.children().len() == 1);
        iterate_until(single);

        app.change(|cfg| cfg.appearance.motion_effects = false);
        app.select(day + chrono::Duration::days(40), true);
        assert!(running().is_empty());
        app.select(day, false);
        app.change(|cfg| cfg.appearance.motion_effects = true);
    }

    #[test]
    #[ignore = "requires an isolated graphical display, XDG profile and D-Bus session"]
    fn gtk_smoke() {
        assert_eq!(std::env::var("ROOZ_GUI_TESTS").as_deref(), Ok("1"));
        gtk::init().unwrap();
        gtk::Widget::set_default_direction(gtk::TextDirection::Ltr);
        gtk::Settings::default()
            .unwrap()
            .set_property("gtk-decoration-layout", ":minimize,maximize,close");
        let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).unwrap();
        let ready = Arc::new(AtomicBool::new(false));
        let acquired = ready.clone();
        let owner = gio::bus_own_name_on_connection(
            &bus,
            NOTIFICATION_SERVICE,
            gio::BusNameOwnerFlags::NONE,
            move |_, _| acquired.store(true, Ordering::Relaxed),
            |_, _| (),
        );
        iterate_until(|| ready.load(Ordering::Relaxed));

        let received = Arc::new(Mutex::new(Vec::new()));
        let recorder = received.clone();
        let xml = gio::DBusNodeInfo::for_xml(NOTIFICATION_INTERFACE).unwrap();
        let interface = xml.lookup_interface(NOTIFICATION_SERVICE).unwrap();
        let registration = bus
            .register_object(
                NOTIFICATION_PATH,
                &interface,
                move |_, _, _, _, method, params, invocation| {
                    if method == "GetCapabilities" {
                        invocation
                            .return_value(Some(&(vec!["body-markup", "actions"],).to_variant()));
                    } else {
                        recorder.lock().unwrap().push(params);
                        invocation.return_value(Some(&(42u32,).to_variant()));
                    }
                },
                |_, _, _, _, _| false.to_variant(),
                |_, _, _, _, _, _| false,
            )
            .unwrap();

        let application = gtk::Application::new(
            Some("org.roozcalendar.Rooz.Smoke"),
            gio::ApplicationFlags::NON_UNIQUE,
        );
        application.register(gio::Cancellable::NONE).unwrap();
        let app = App::new(&application).unwrap();
        let view = app.shell.window.clone();
        let all = || widgets(view.upcast_ref());
        let shell_stack = all()
            .into_iter()
            .find_map(|widget| widget.downcast::<gtk::Stack>().ok())
            .unwrap();
        let gear = widgets(app.card.window.upcast_ref())
            .into_iter()
            .filter_map(|widget| widget.downcast::<gtk::Button>().ok())
            .find(|button| button.label().as_deref() == Some("⚙"))
            .unwrap();
        assert!(!view.is_visible());
        gear.clicked();
        assert_eq!(app.shell.active(), View::Settings);
        assert_eq!(
            shell_stack.visible_child_name().as_deref(),
            Some("settings")
        );
        let settings_stack = || {
            widgets(&shell_stack.visible_child().unwrap())
                .into_iter()
                .find_map(|widget| widget.downcast::<gtk::Stack>().ok())
                .unwrap()
        };
        let appearance = settings_stack();
        assert_eq!(
            appearance.visible_child_name().as_deref(),
            Some("appearance")
        );
        iterate_until(|| appearance.visible_child().unwrap().is_mapped());
        check_window_buttons(&view, true);
        check_direction(&view.titlebar().unwrap(), gtk::TextDirection::Rtl);

        app.error("Synthetic GUI test message");
        let message = gtk::Window::list_toplevels()
            .into_iter()
            .filter_map(|window| window.downcast::<gtk::MessageDialog>().ok())
            .find(gtk::prelude::WidgetExt::is_visible)
            .unwrap();
        let close = message
            .widget_for_response(gtk::ResponseType::Close)
            .and_downcast::<gtk::Button>()
            .unwrap();
        assert_eq!(close.label().as_deref(), Some("بستن"));
        check_direction(message.upcast_ref(), gtk::TextDirection::Rtl);
        message.response(gtk::ResponseType::Close);

        let official_day = gregorian(1405, 7, 20).unwrap();
        app.select(official_day, false);
        assert_eq!(app.shell.active(), View::Calendar);
        iterate_until(|| app.card.window.allocated_width() == 320);
        assert_eq!(app.card.window.allocated_height(), 236);
        assert!(app.fonts_loaded);
        assert!(all()
            .into_iter()
            .any(|widget| widget.style_context().has_class("day")));
        check_direction(
            &shell_stack.visible_child().unwrap(),
            gtk::TextDirection::Rtl,
        );
        check_week_order(&shell_stack.visible_child().unwrap(), app.locale());
        for pane in [
            View::Occasions,
            View::Settings,
            View::About,
            View::Personal,
            View::Search,
        ] {
            app.show(pane);
            assert_eq!(app.shell.active(), pane);
            assert_eq!(app.shell.window, view);
            check_direction(
                &shell_stack.visible_child().unwrap(),
                gtk::TextDirection::Rtl,
            );
        }

        let search = all()
            .into_iter()
            .find_map(|widget| widget.downcast::<gtk::SearchEntry>().ok())
            .unwrap();
        search.set_text("۱۴۰۵/۰۷/۲۰");
        search.emit_activate();
        assert_eq!(app.shell.active(), View::Calendar);
        assert_eq!(app.selected.get(), official_day);
        app.show(View::Search);
        assert_eq!(search.text(), "۱۴۰۵/۰۷/۲۰");
        app.select(official_day, false);
        // The finished page transition drops the focus.
        iterate_until(|| !shell_stack.is_transition_running());
        check_picker_keys(&app, official_day);
        check_effects(&app, official_day);

        let add = all()
            .into_iter()
            .filter(|widget| widget.is_mapped())
            .filter_map(|widget| widget.downcast::<gtk::Button>().ok())
            .find(|button| button.label().as_deref() == Some(app.locale().t("new_entry")))
            .unwrap();
        add.clicked();
        let editor = gtk::Window::list_toplevels()
            .into_iter()
            .find_map(|widget| {
                widget
                    .downcast::<gtk::Dialog>()
                    .ok()
                    .filter(|dialog| dialog.is_visible())
            })
            .unwrap();
        check_direction(editor.upcast_ref(), gtk::TextDirection::Rtl);
        let save = editor
            .widget_for_response(gtk::ResponseType::Accept)
            .unwrap();
        let cancel = editor
            .widget_for_response(gtk::ResponseType::Cancel)
            .unwrap();
        let action_positions = || {
            Some((
                save.translate_coordinates(&editor, 0, 0)?.0,
                cancel.translate_coordinates(&editor, 0, 0)?.0,
            ))
        };
        iterate_until(|| action_positions().is_some_and(|(save, cancel)| save != cancel));
        let (save, cancel) = action_positions().unwrap();
        assert!(save < cancel);
        editor.response(gtk::ResponseType::Accept);
        assert!(editor.is_visible());
        let title = widgets(editor.upcast_ref())
            .into_iter()
            .filter_map(|widget| widget.downcast::<gtk::Entry>().ok())
            .find(|entry| entry.max_length() == 200)
            .unwrap();
        title.set_text("Synthetic Roozlet note");
        // Escape and the window's X button keep changes too.
        let discard = editor
            .widget_for_response(gtk::ResponseType::Reject)
            .unwrap();
        editor.close();
        iterate_until(|| discard.is_visible());
        assert!(editor.is_visible());
        editor.response(gtk::ResponseType::Cancel);
        assert!(editor.is_visible());
        editor.response(gtk::ResponseType::Accept);
        assert_eq!(
            app.personal
                .borrow()
                .as_ref()
                .unwrap()
                .on(official_day)
                .unwrap()[0]
                .item
                .title,
            "Synthetic Roozlet note"
        );
        assert!(all()
            .into_iter()
            .filter(|widget| widget.style_context().has_class("day"))
            .flat_map(|day| widgets(&day))
            .any(|widget| widget.style_context().has_class("note")));

        // A narrow window stacks the day below the month and shrinks the navigation.
        let leaf = || {
            all()
                .into_iter()
                .find(|widget| widget.style_context().has_class("leaf"))
                .unwrap()
        };
        let stacked = || leaf().translate_coordinates(&view, 0, 0).unwrap().1 > 300;
        assert!(!stacked());
        iterate_until(|| {
            view.resize(400, 640);
            view.allocated_width() < 440 && stacked()
        });
        // Only the icons of the navigation are left, and each says its name.
        let places = || {
            all()
                .into_iter()
                .filter(|widget| widget.is::<gtk::Button>() && widget.is_mapped())
                .filter(|widget| {
                    widget
                        .ancestor(gtk::Box::static_type())
                        .is_some_and(|parent| parent.style_context().has_class("sidebar"))
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(places().len(), 6);
        for place in places() {
            assert!(place.has_tooltip());
            assert!(widgets(&place)
                .iter()
                .all(|widget| !widget.is::<gtk::Label>() || !widget.is_mapped()));
        }
        iterate_until(|| {
            view.resize(880, 640);
            view.allocated_width() >= 880 && !stacked()
        });

        // Each choice applies at once, and a narrow window keeps the live card.
        app.show(View::Settings);
        let radio = |name: &str| {
            all()
                .into_iter()
                .filter_map(|widget| widget.downcast::<gtk::RadioButton>().ok())
                .find(|radio| {
                    WidgetExt::accessible(radio)
                        .and_then(|accessible| accessible.name())
                        .is_some_and(|text| text == name)
                })
                .unwrap()
        };
        let shown = |key: &str| {
            all()
                .into_iter()
                .filter_map(|widget| widget.downcast::<gtk::Label>().ok())
                .any(|label| label.is_mapped() && label.text() == app.locale().t(key))
        };
        iterate_until(|| shown("follow_month") && shown("artwork_intensity"));
        radio(app.locale().t("classic")).clicked();
        assert_eq!(app.config.borrow().appearance.style, "classic");
        iterate_until(|| !shown("follow_month") && !shown("artwork_intensity"));
        radio(app.locale().t("autumn")).clicked();
        assert_eq!(app.config.borrow().appearance.style, "seasonal");
        assert_eq!(app.config.borrow().appearance.season, "autumn");
        radio(app.locale().t("lapis")).clicked();
        assert_eq!(app.config.borrow().appearance.accent_color, "#3D62C4");
        app.change(|cfg| cfg.appearance = crate::config::Appearance::default());
        assert!(radio(app.locale().t("auto")).is_active());
        assert!(radio(app.locale().t("season_color")).is_active());
        let filled = |width: i32| {
            let preview = all()
                .into_iter()
                .filter_map(|widget| widget.downcast::<gtk::DrawingArea>().ok())
                .find(|area| {
                    WidgetExt::accessible(area)
                        .and_then(|accessible| accessible.name())
                        .is_some_and(|text| text == app.locale().t("widget_preview"))
                })
                .unwrap();
            preview.allocated_width() >= width
                && (preview.allocated_height() * 320 - preview.allocated_width() * 236).abs() < 640
        };
        iterate_until(|| filled(LEAF_WIDTH));

        // Settings open in a shorter window, and no section has to scroll in it.
        app.change(|cfg| {
            cfg.appearance.font_mode = "custom".into();
            cfg.personal.notifications_enabled = true;
        });
        for language in ["fa", "en"] {
            app.change(|cfg| cfg.language = language.into());
            // GTK drops the whole stylesheet after one invalid value.
            assert!(app.provider.to_str().contains("calendar-theme"));
            for section in ["appearance", "dates", "events", "desktop"] {
                let stack = settings_stack();
                stack.set_visible_child_name(section);
                let adjustment = stack
                    .ancestor(gtk::ScrolledWindow::static_type())
                    .and_downcast::<gtk::ScrolledWindow>()
                    .unwrap()
                    .vadjustment();
                iterate_until(|| {
                    let page = stack.visible_child().unwrap();
                    page.is_mapped()
                        && page.allocated_height() > 100
                        && !stack.is_transition_running()
                });
                assert!(
                    adjustment.upper() <= adjustment.page_size(),
                    "{language} {section}: {} > {}",
                    adjustment.upper(),
                    adjustment.page_size()
                );
            }
        }
        app.change(|cfg| {
            cfg.language = "fa".into();
            cfg.appearance.font_mode = "vazirmatn".into();
            cfg.personal.notifications_enabled = false;
        });
        settings_stack().set_visible_child_name("appearance");
        let short = view.allocated_height();
        app.show(View::Calendar);
        iterate_until(|| view.allocated_height() >= short + 150);
        app.show(View::Settings);
        iterate_until(|| view.allocated_height() == short);
        iterate_until(|| {
            view.resize(400, 640);
            view.allocated_width() < 440 && filled(130)
        });
        iterate_until(|| {
            view.resize(880, 640);
            view.allocated_width() >= 880 && filled(LEAF_WIDTH)
        });

        // At every width the layout settles on one or two columns.
        for width in (600..=880).step_by(6) {
            iterate_until(|| {
                view.resize(width, 640);
                view.size().0 == width && filled(150)
            });
        }

        let tab = all()
            .into_iter()
            .filter(|widget| widget.is_mapped())
            .filter_map(|widget| widget.downcast::<gtk::Button>().ok())
            .find(|button| button.label().as_deref() == Some(app.locale().t("dates")))
            .unwrap();
        tab.clicked();
        assert!(tab.style_context().has_class("selected"));
        let language = radio("English");
        assert!(!language.is_active());
        language.clicked();
        assert!(!app.locale().rtl);
        assert!(app.locale().persian_digits);
        assert_eq!(app.shell.preferences_section.borrow().as_str(), "dates");
        assert_eq!(
            settings_stack().visible_child_name().as_deref(),
            Some("dates")
        );
        assert_eq!(Config::load(&Config::path()).unwrap().0.language, "en");
        check_window_buttons(&view, false);
        check_direction(&view.titlebar().unwrap(), gtk::TextDirection::Ltr);
        for pane in [
            View::Settings,
            View::Search,
            View::Personal,
            View::About,
            View::Occasions,
            View::Calendar,
        ] {
            app.show(pane);
            check_direction(
                &shell_stack.visible_child().unwrap(),
                gtk::TextDirection::Ltr,
            );
        }
        check_week_order(&shell_stack.visible_child().unwrap(), app.locale());
        app.change(|cfg| cfg.language = "fa".into());
        check_window_buttons(&view, true);

        let zone = chrono_tz::Asia::Tehran;
        let current = (Utc::now() - Duration::minutes(2)).with_timezone(&zone);
        let day = current.date_naive();
        let mut item = Item::new(day);
        item.title = "Synthetic notification".into();
        item.body = "<urgent> & private".into();
        item.notify = true;
        item.time = crate::personal::parse_time(&current.format("%H:%M").to_string()).unwrap();
        let id = app
            .personal
            .borrow_mut()
            .as_mut()
            .unwrap()
            .save(item)
            .unwrap();
        app.notifier.tick(&app);
        assert!(received.lock().unwrap().is_empty());
        app.change(|cfg| cfg.personal.notifications_enabled = true);
        iterate_until(|| {
            app.personal
                .borrow()
                .as_ref()
                .unwrap()
                .state(&id, day)
                .unwrap()
                .delivered
        });
        let params = received.lock().unwrap()[0].clone();
        assert_eq!(params.type_().as_str(), "(susssasa{sv}i)");
        assert!(params
            .child_value(4)
            .get::<String>()
            .unwrap()
            .contains("&lt;urgent&gt; &amp; private"));
        assert_eq!(
            params.child_value(5).get::<Vec<String>>().unwrap()[0],
            "default"
        );
        app.notifier.tick(&app);
        assert_eq!(received.lock().unwrap().len(), 1);
        bus.emit_signal(
            None,
            NOTIFICATION_PATH,
            NOTIFICATION_SERVICE,
            "ActionInvoked",
            Some(&(42u32, "default").to_variant()),
        )
        .unwrap();
        iterate_until(|| app.selected.get() == day && app.shell.active() == View::Calendar);
        for season in crate::config::SEASONS {
            let scene = app
                .artwork
                .get(season)
                .unwrap_or_else(|| panic!("could not load the bundled {season} landscape"));
            assert_eq!((scene.width(), scene.height()), (1080, 720));
        }
        app.notifier.close();
        app.timer.take().unwrap().remove();
        bus.unregister_object(registration).unwrap();
        gio::bus_unown_name(owner);
    }
}
