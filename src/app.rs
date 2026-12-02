use crate::{
    calendar::{civil_day, clamp_day, jalali},
    config::Config,
    events::Repository,
    locale::Locale,
    notifications::Notifier,
    personal::Store,
    ui::{
        card::Card,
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

const COMMANDS: [&str; 9] = [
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
                "Roozlet — Persian calendar for Xfce\n\nUsage: rooz [{}]",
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
    if gtk::init().is_err() {
        eprintln!(
            "Roozlet needs a graphical display. Use --check-data or --version without a desktop."
        );
        return 1;
    }
    theme::register_gtk_names();
    let application = gtk::Application::new(
        Some("org.roozcalendar.Rooz"),
        gio::ApplicationFlags::HANDLES_COMMAND_LINE,
    );
    let current: Rc<RefCell<Option<Rc<App>>>> = Rc::new(RefCell::new(None));
    let state = current.clone();
    application.connect_command_line(move |application, cmd| {
        let args = cmd.arguments();
        let command = args.get(1).and_then(|arg| arg.to_str()).unwrap_or_default();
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
        } else if self.repo.known(day) {
            "none"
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
        self.selected.set(clamp_day(day));
        self.show(View::Calendar);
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
        let locale_changed = next.language != old_language || next.digits != old_digits;
        let day = civil_day(&next.timezone, Utc::now());
        let day_changed = self.today.replace(day) != day;
        self.config.replace(next);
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
            gtk::ButtonsType::Close,
            message,
        );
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
    use crate::{calendar::gregorian, personal::Item};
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

    #[test]
    #[ignore = "requires an isolated graphical display, XDG profile and D-Bus session"]
    fn gtk_smoke() {
        assert_eq!(std::env::var("ROOZ_GUI_TESTS").as_deref(), Ok("1"));
        gtk::init().unwrap();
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

        let official_day = gregorian(1405, 7, 20).unwrap();
        app.select(official_day, false);
        assert_eq!(app.shell.active(), View::Calendar);
        iterate_until(|| app.card.window.allocated_width() == 320);
        assert_eq!(app.card.window.allocated_height(), 236);
        assert!(app.fonts_loaded);
        assert!(all()
            .into_iter()
            .any(|widget| widget.style_context().has_class("day")));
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
        editor.response(gtk::ResponseType::Accept);
        assert!(editor.is_visible());
        let title = widgets(editor.upcast_ref())
            .into_iter()
            .filter_map(|widget| widget.downcast::<gtk::Entry>().ok())
            .find(|entry| entry.max_length() == 200)
            .unwrap();
        title.set_text("Synthetic Roozlet note");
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
            .filter_map(|widget| widget.downcast::<gtk::Label>().ok())
            .any(|label| label.text().contains('◇')));

        app.show(View::Settings);
        let sections = all()
            .into_iter()
            .find_map(|widget| {
                widget
                    .downcast::<gtk::ComboBoxText>()
                    .ok()
                    .filter(|combo| combo.active_id().as_deref() == Some("appearance"))
            })
            .unwrap();
        sections.set_active_id(Some("dates"));
        let language = all()
            .into_iter()
            .find_map(|widget| {
                widget
                    .downcast::<gtk::ComboBoxText>()
                    .ok()
                    .filter(|combo| combo.active_id().as_deref() == Some("fa"))
            })
            .unwrap();
        language.set_active_id(Some("en"));
        assert!(!app.locale().rtl);
        assert!(app.locale().persian_digits);
        assert_eq!(app.shell.preferences_section.borrow().as_str(), "dates");
        assert_eq!(
            settings_stack().visible_child_name().as_deref(),
            Some("dates")
        );
        assert_eq!(Config::load(&Config::path()).unwrap().0.language, "en");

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
        app.notifier.close();
        app.timer.take().unwrap().remove();
        bus.unregister_object(registration).unwrap();
        gio::bus_unown_name(owner);
    }
}
