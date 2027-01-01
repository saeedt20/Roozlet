use super::{
    accessible, action, button, card, clear, density, dress, horizontal, px, scroll, shell::Spread,
    style, tabs, text, theme, vertical, wrapped,
};
use crate::{
    app::App,
    calendar::jalali,
    config::{self, Appearance, Config, CATEGORIES, SEASONS},
    events::Event,
    locale::{CalendarKind, Locale},
};
use gtk::{cairo, gdk, glib, pango, prelude::*};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

const SECTIONS: [&str; 4] = ["appearance", "dates", "events", "desktop"];

/// Accents named after familiar Persian colors. The first is the classic style's own.
pub const COLORS: [(&str, &str); 5] = [
    ("#5FE3AF", "mint"),
    ("#22B8C4", "turquoise"),
    ("#3D62C4", "lapis"),
    ("#F4B02A", "saffron"),
    ("#8C5BB0", "aubergine"),
];

type Field<T> = fn(&mut Config) -> &mut T;
type Update = Box<dyn Fn(&App)>;

pub struct Page {
    pub spread: Rc<Spread>,
    updates: Vec<Update>,
}

impl Page {
    /// Match the controls and drawings to the current settings.
    pub fn update(&self, app: &App) {
        for update in &self.updates {
            update(app);
        }
    }
}

pub fn render(app: &Rc<App>, pane: &gtk::Box) -> Page {
    clear(pane);
    let loc = app.locale();
    let prefs = Preferences {
        app,
        loc,
        labels: gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal),
        updates: RefCell::default(),
    };
    let stack = gtk::Stack::new();
    stack.set_vhomogeneous(false);
    stack.set_transition_type(theme::effect(
        &app.config.borrow(),
        gtk::StackTransitionType::SlideLeftRight,
    ));
    stack.set_transition_duration(220);
    let section = app.shell.preferences_section.borrow().clone();
    let target = stack.clone();
    let sections = tabs(app, &SECTIONS, &section, move |app, key| {
        app.shell.preferences_section.replace(key.into());
        target.set_visible_child_name(key);
    });
    for key in SECTIONS {
        let group = vertical(2);
        group.set_margin_end(px(10));
        match key {
            "appearance" => prefs.appearance(&group),
            "dates" => prefs.dates(&group),
            "events" => prefs.events(&group),
            _ => prefs.desktop(&group),
        }
        group.show();
        stack.add_named(&group, key);
    }
    stack.set_visible_child_name(&section);

    let controls = scroll(&stack);
    let main = vertical(8);
    main.pack_start(&sections, false, false, 0);
    main.pack_start(&controls, true, true, 0);
    let aside = vertical(16);
    prefs.card(&aside);
    let page = horizontal(16);
    page.pack_start(&main, true, true, 0);
    page.pack_start(&aside, false, false, 0);
    pane.pack_start(&page, true, true, 0);

    let (order, side) = (page.clone(), aside.clone());
    // The scrollbar takes space in one layout only, so it is not part of the content.
    let spread = Spread::new(page, stack, aside, move |wide| {
        // In a narrow window the card stays above the settings that change it.
        order.reorder_child(&side, i32::from(wide));
        side.set_orientation(if wide {
            gtk::Orientation::Vertical
        } else {
            gtk::Orientation::Horizontal
        });
        side.set_homogeneous(!wide);
        let policy = if wide {
            gtk::PolicyType::Automatic
        } else {
            gtk::PolicyType::Never
        };
        controls.set_policy(gtk::PolicyType::Never, policy);
    });
    Page {
        spread: Rc::new(spread),
        updates: prefs.updates.into_inner(),
    }
}

struct Preferences<'a> {
    app: &'a Rc<App>,
    loc: Locale,
    /// Keeps every control in one column, whatever its label.
    labels: gtk::SizeGroup,
    updates: RefCell<Vec<Update>>,
}

impl Preferences<'_> {
    fn appearance(&self, root: &gtk::Box) {
        let loc = self.loc;
        let themes = [("dark", loc.t("dark")), ("light", loc.t("light"))];
        let first = self.segments(root, "theme", &themes, |cfg| &mut cfg.appearance.theme);
        let reset = button(
            loc.t("reset"),
            loc.t("reset_appearance"),
            action(self.app, |app| {
                app.shell.invalidate_preferences();
                app.change(|cfg| cfg.appearance = Appearance::default());
            }),
        );
        reset.set_valign(gtk::Align::Center);
        style(&reset, "quiet");
        first.pack_end(&reset, false, false, 0);
        self.landscapes(root);
        let follow = self.toggle(root, "follow_month", None, |cfg| {
            &mut cfg.appearance.calendar_follow_viewed_month
        });
        self.only_if(&follow, |app| {
            let appearance = &app.config.borrow().appearance;
            appearance.style == "seasonal" && appearance.season == "auto"
        });
        // Zero hides the landscape.
        let strength = self.scale(
            (0., 1.),
            |cfg| {
                let appearance = &cfg.appearance;
                if appearance.show_artwork {
                    appearance.artwork_intensity
                } else {
                    0.
                }
            },
            |cfg, value| {
                cfg.appearance.show_artwork = value > 0.;
                if value > 0. {
                    cfg.appearance.artwork_intensity = value;
                }
            },
        );
        let strength = self.field(root, "artwork_intensity", &strength);
        self.only_if(&strength, |app| {
            app.config.borrow().appearance.style == "seasonal"
        });
        self.colors(root);

        divide(root);
        let fonts = [
            ("vazirmatn", loc.t("vazirmatn")),
            ("system", loc.t("system_font")),
            ("custom", loc.t("other_font")),
        ];
        self.segments(root, "font", &fonts, |cfg| &mut cfg.appearance.font_mode);
        self.font_name(root);
        let size = self.scale(
            (0.85, 1.4),
            |cfg| cfg.appearance.text_scale,
            |cfg, value| cfg.appearance.text_scale = value,
        );
        self.field(root, "text_size", &size);
        self.note(root, "font_help", |app| {
            app.config.borrow().appearance.text_scale > 1.
        });
        if !self.app.fonts_loaded {
            self.problem(root, loc.t("font_load_error"));
        }
    }

    fn dates(&self, root: &gtk::Box) {
        let loc = self.loc;
        let languages = [("fa", "فارسی"), ("en", "English")];
        self.segments(root, "language", &languages, |cfg| &mut cfg.language);
        let digits = [("persian", "۱۲۳"), ("latin", "123")];
        self.segments(root, "digits", &digits, |cfg| &mut cfg.digits);
        let [written, numerical] =
            [false, true].map(|short| loc.dates(self.app.today.get(), &self.app.repo, short));
        self.choose(
            root,
            "date_style",
            &[("written", &written[0]), ("numerical", &numerical[0])],
            |cfg| {
                if cfg.calendar.prefer_numerical_dates {
                    "numerical".into()
                } else {
                    "written".into()
                }
            },
            |cfg, value| cfg.calendar.prefer_numerical_dates = value == "numerical",
        );
        let zones = [
            ("Asia/Tehran", loc.t("tehran_time")),
            ("system", loc.t("system_time")),
        ];
        self.segments(root, "timezone", &zones, |cfg| &mut cfg.timezone);
        self.note(root, "zone_help", |_| true);

        divide(root);
        self.checks(
            root,
            "on_card",
            &[
                ("hijri", |cfg| &mut cfg.calendar.show_hijri_column),
                ("gregorian", |cfg| &mut cfg.calendar.show_gregorian_column),
                ("next_holiday", |cfg| {
                    &mut cfg.calendar.show_next_public_holiday
                }),
            ],
        );
        self.checks(
            root,
            "in_month",
            &[("gregorian_cells", |cfg| {
                &mut cfg.calendar.show_gregorian_cell_numbers
            })],
        );
    }

    fn events(&self, root: &gtk::Box) {
        let loc = self.loc;
        for category in CATEGORIES {
            let next = self.next(|event| event.categories.iter().any(|name| name == category));
            self.switch(
                root,
                category,
                next,
                move |cfg| cfg.events.visible_categories.iter().any(|c| c == category),
                move |cfg, shown| {
                    let categories = &mut cfg.events.visible_categories;
                    categories.retain(|name| name != category);
                    if shown {
                        categories.push(category.into());
                    }
                },
            );
        }
        let next = self.next(|event| event.is_public_holiday);
        self.toggle(root, "show_holidays", next, |cfg| {
            &mut cfg.events.show_public_holidays
        });
        divide(root);
        for report in &self.app.repo.reports {
            let message = if report.trusted {
                loc.t("coverage").into()
            } else {
                loc.number(format!("{} ({})", loc.t("incomplete"), report.year))
            };
            let label = wrapped(&message, "muted", loc);
            let version = format!("{} {}", loc.t("version"), report.data_version);
            label.set_tooltip_text(Some(&loc.number(version)));
            root.pack_start(&label, false, false, 0);
        }
        for error in &self.app.repo.errors {
            self.problem(root, &format!("{} {error}", loc.t("source_error")));
        }
    }

    fn desktop(&self, root: &gtk::Box) {
        let loc = self.loc;
        let place = horizontal(16);
        let screen = self.drawing(card::draw_screen, |app| app.card.screen_ratio(app));
        screen.set_width_request(px(160));
        accessible(&screen, loc.t("card_place"));
        card::connect_screen(self.app, &screen);
        let held = screen.clone();
        self.on_change(move |app| card::update_screen_cursor(app, &held));
        place.pack_start(&screen, false, false, 0);
        let position = vertical(2);
        position.set_valign(gtk::Align::Center);
        self.note(&position, "card_place", |app| {
            !app.config.borrow().window.locked
        });
        self.toggle(&position, "lock", None, |cfg| &mut cfg.window.locked);
        let reset = plain(
            loc.t("reset_position"),
            action(self.app, |app| app.reset_position()),
        );
        position.pack_start(&reset, false, false, 0);
        place.pack_start(&position, true, true, 0);
        root.pack_start(&place, false, false, 0);
        self.toggle(root, "above", None, |cfg| &mut cfg.window.always_on_top);
        if cfg!(unix) {
            self.toggle(root, "all_workspaces", None, |cfg| {
                &mut cfg.window.all_workspaces
            });
        }

        divide(root);
        let startup = gtk::Switch::new();
        startup.set_active(config::startup());
        let weak = Rc::downgrade(self.app);
        startup.connect_state_set(move |switch, requested| {
            if let Err(error) = config::set_startup(requested) {
                if let Some(app) = weak.upgrade() {
                    app.error(&error.to_string());
                }
                switch.set_state(!requested);
                switch.set_active(!requested);
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        let help = (!config::installed()).then(|| wrapped(loc.t("startup_help"), "muted", loc));
        self.row(root, "startup", &startup, help);
        self.toggle(root, "motion_effects", None, |cfg| {
            &mut cfg.appearance.motion_effects
        });
        self.toggle(
            root,
            "desktop_notifications",
            Some(wrapped(loc.t("reminder_runtime"), "muted", loc)),
            |cfg| &mut cfg.personal.notifications_enabled,
        );
        let status = &self.app.shell.notification_status;
        if let Some(parent) = status.parent().and_downcast::<gtk::Container>() {
            parent.remove(status);
        }
        status.set_xalign(0.);
        status.set_margin_bottom(0);
        let delivery = vertical(0);
        delivery.pack_start(status, false, false, 0);
        root.pack_start(&delivery, false, false, 0);
        self.only_if(&delivery, |app| {
            app.personal_error.get()
                || app.config.borrow().personal.notifications_enabled
                    && app.notification_available.get().is_some()
        });
        let test = plain(
            loc.t("test_notification"),
            action(self.app, |app| app.notifier.test(app)),
        );
        root.pack_start(&test, false, false, 0);
        self.only_if(&test, |app| {
            app.config.borrow().personal.notifications_enabled
        });
        if self.app.config_recovered {
            self.problem(root, loc.t("config_recovered"));
        }
    }

    /// The card as it looks now, and the settings that only change the card.
    fn card(&self, aside: &gtk::Box) {
        let preview = self.drawing(card::draw_preview, card::ratio);
        accessible(&preview, self.loc.t("widget_preview"));
        // Both parts fill their half when a narrow window puts them side by side.
        aside.pack_start(&preview, false, true, 0);
        let sliders = vertical(4);
        let size = self.scale(
            (0.8, 1.6),
            |cfg| cfg.appearance.widget_scale,
            |cfg, value| cfg.appearance.widget_scale = value,
        );
        let opacity = self.scale(
            (0.5, 1.),
            |cfg| cfg.appearance.background_opacity,
            |cfg, value| cfg.appearance.background_opacity = value,
        );
        for (key, control) in [("scale", size), ("opacity", opacity)] {
            let label = wrapped(self.loc.t(key), "", self.loc);
            sliders.pack_start(&label, false, false, 0);
            accessible(&control, self.loc.t(key));
            sliders.pack_start(&control, false, false, 0);
        }
        aside.pack_start(&sliders, false, true, 0);
    }

    /// The four seasons as pictures. The first follows the date and the last has no picture.
    fn landscapes(&self, root: &gtk::Box) {
        let grid = gtk::Grid::new();
        grid.set_column_homogeneous(true);
        grid.set_margin_top(px(4));
        style(&grid, "tiles");
        let [spring, summer, autumn, winter] = SEASONS;
        let values = ["auto", spring, summer, autumn, winter, "classic"];
        let radios = self.radios(
            &values.map(|value| (value, self.loc.t(value))),
            |cfg| {
                let appearance = &cfg.appearance;
                if appearance.style == "seasonal" {
                    appearance.season.clone()
                } else {
                    "classic".into()
                }
            },
            |cfg, value| {
                if value == "classic" {
                    cfg.appearance.style = value.into();
                } else {
                    cfg.appearance.style = "seasonal".into();
                    cfg.appearance.season = value.into();
                }
            },
        );
        for (index, (radio, value)) in (0..).zip(radios.iter().zip(values)) {
            let picture = gtk::Overlay::new();
            let art = gtk::DrawingArea::new();
            art.set_size_request(px(72), px(44));
            let weak = Rc::downgrade(self.app);
            art.connect_draw(move |art, cr| {
                if let Some(app) = weak.upgrade() {
                    let size = (art.allocated_width(), art.allocated_height());
                    landscape(&app, cr, value, size);
                }
                glib::Propagation::Proceed
            });
            picture.add(&art);
            let name = text(self.loc.t(value), "", self.loc);
            name.set_ellipsize(pango::EllipsizeMode::End);
            name.set_valign(gtk::Align::End);
            name.set_margin_start(px(9));
            name.set_margin_bottom(px(3));
            if value != "classic" {
                style(&name, "over-scene");
            }
            picture.add_overlay(&name);
            picture.set_overlay_pass_through(&name, true);
            radio.add(&picture);
            grid.attach(radio, index % 3, index / 3, 1, 1);
        }
        root.pack_start(&grid, false, false, 0);
    }

    fn colors(&self, root: &gtk::Box) {
        let row = horizontal(1);
        style(&row, "swatches");
        let mut options = vec![("seasonal", self.loc.t("season_color"))];
        options.extend(COLORS.map(|(color, name)| (color, self.loc.t(name))));
        options.push(("custom", self.loc.t("your_color")));
        let radios = self.radios(
            &options,
            |cfg| {
                let appearance = &cfg.appearance;
                if appearance.style == "seasonal" && appearance.accent_source == "seasonal" {
                    return "seasonal".into();
                }
                COLORS
                    .iter()
                    .find(|(color, _)| color.eq_ignore_ascii_case(&appearance.accent_color))
                    .map_or("custom", |(color, _)| color)
                    .into()
            },
            |cfg, value| match value {
                "seasonal" => cfg.appearance.accent_source = value.into(),
                _ => {
                    cfg.appearance.accent_source = "custom".into();
                    if value != "custom" {
                        cfg.appearance.accent_color = value.into();
                    }
                }
            },
        );
        for (radio, (value, name)) in radios.iter().zip(options) {
            radio.set_tooltip_text(Some(name));
            let paint = gtk::DrawingArea::new();
            paint.set_size_request(px(20), px(20));
            let weak = Rc::downgrade(self.app);
            paint.connect_draw(move |_, cr| {
                if let Some(app) = weak.upgrade() {
                    swatch(&app, cr, value);
                }
                glib::Propagation::Proceed
            });
            radio.add(&paint);
            row.pack_start(radio, false, false, 0);
        }
        self.only_if(&radios[0], |app| {
            app.config.borrow().appearance.style == "seasonal"
        });
        self.only_if(radios.last().unwrap(), |app| {
            let chosen = &app.config.borrow().appearance.accent_color;
            !COLORS
                .iter()
                .any(|(color, _)| color.eq_ignore_ascii_case(chosen))
        });
        let more = button("", self.loc.t("pick_color"), action(self.app, pick_color));
        more.add(&theme::icon("list-add-symbolic"));
        row.pack_start(&more, false, false, 0);
        self.field(root, "accent", &row);
    }

    fn font_name(&self, root: &gtk::Box) {
        let font = gtk::FontButton::new();
        font.set_font(&self.app.config.borrow().appearance.custom_font_family);
        font.set_show_size(false);
        font.set_use_font(true);
        font.set_level(gtk::FontChooserLevel::FAMILY);
        font.set_halign(gtk::Align::Start);
        style(&font, "bordered");
        let weak = Rc::downgrade(self.app);
        font.connect_font_set(move |font| {
            if let (Some(app), Some(family)) = (weak.upgrade(), font.font_family()) {
                app.change(|cfg| cfg.appearance.custom_font_family = family.name().to_string());
            }
        });
        // GTK makes this button's dialog itself, after the click.
        #[cfg(windows)]
        font.connect_clicked(|_| {
            glib::idle_add_local_once(|| {
                for window in gtk::Window::list_toplevels() {
                    if let Ok(window) = window.downcast::<gtk::Window>() {
                        crate::windows::dress_window(&window);
                    }
                }
            });
        });
        let row = self.field(root, "font_name", &font);
        self.only_if(&row, |app| {
            app.config.borrow().appearance.font_mode == "custom"
        });
    }

    /// The first matching occasion from today, so each filter shows what it hides.
    fn next(&self, matches: impl Fn(&Event) -> bool) -> Option<gtk::Label> {
        let loc = self.loc;
        let days = self.app.repo.event_index.range(self.app.today.get()..);
        let (day, event) = days
            .flat_map(|(day, events)| events.iter().map(move |event| (*day, event)))
            .find(|(_, event)| matches(event))?;
        let solar = jalali(day)?;
        let month = &loc.months(CalendarKind::Shamsi)[solar.month as usize - 1];
        let title = loc.event_title(event);
        let label = text(
            &format!("{} {month}: {title}", loc.number(solar.day)),
            "muted",
            loc,
        );
        label.set_ellipsize(pango::EllipsizeMode::End);
        label.set_tooltip_text(Some(&title));
        Some(label)
    }

    fn on_change(&self, update: impl Fn(&App) + 'static) {
        self.updates.borrow_mut().push(Box::new(update));
    }

    /// Show a widget only while its setting has an effect.
    fn only_if(&self, widget: &impl IsA<gtk::Widget>, applies: fn(&App) -> bool) {
        widget.show_all();
        widget.set_no_show_all(true);
        let widget = widget.clone();
        self.on_change(move |app| widget.set_visible(applies(app)));
    }

    /// A picture that fills its column and redraws after each change.
    fn drawing(
        &self,
        draw: fn(&App, &cairo::Context, (i32, i32)),
        ratio: fn(&App) -> f64,
    ) -> gtk::DrawingArea {
        let area = gtk::DrawingArea::new();
        area.set_valign(gtk::Align::Start);
        let weak = Rc::downgrade(self.app);
        area.connect_draw(move |area, cr| {
            if let Some(app) = weak.upgrade() {
                draw(&app, cr, (area.allocated_width(), area.allocated_height()));
            }
            glib::Propagation::Proceed
        });
        let weak = Rc::downgrade(self.app);
        area.connect_size_allocate(move |area, size| {
            let Some(app) = weak.upgrade() else {
                return;
            };
            let height = (f64::from(size.width()) * ratio(&app)).round() as i32;
            if height != area.height_request() {
                // GTK ignores a new size while it is allocating the old one.
                let area = area.clone();
                glib::idle_add_local_once(move || area.set_height_request(height));
            }
        });
        let changed = area.clone();
        self.on_change(move |_| {
            changed.queue_resize();
            changed.queue_draw();
        });
        area
    }

    fn note(&self, root: &gtk::Box, key: &str, applies: fn(&App) -> bool) {
        let note = wrapped(self.loc.t(key), "muted", self.loc);
        root.pack_start(&note, false, false, 0);
        self.only_if(&note, applies);
    }

    fn problem(&self, root: &gtk::Box, message: &str) {
        let label = wrapped(message, "holiday", self.loc);
        root.pack_start(&label, false, false, 0);
    }

    /// A label, and a control that starts where the controls above and below it start.
    fn field(&self, root: &gtk::Box, key: &str, control: &impl IsA<gtk::Widget>) -> gtk::Box {
        let row = horizontal(16);
        style(&row, "row");
        let label = wrapped(self.loc.t(key), "", self.loc);
        self.labels.add_widget(&label);
        row.pack_start(&label, false, false, 0);
        control.set_valign(gtk::Align::Center);
        accessible(control, self.loc.t(key));
        row.pack_start(control, true, true, 0);
        root.pack_start(&row, false, false, 0);
        row
    }

    /// A sentence with a switch at the end of its line.
    fn row(
        &self,
        root: &gtk::Box,
        key: &str,
        control: &gtk::Switch,
        detail: Option<gtk::Label>,
    ) -> gtk::Box {
        let row = horizontal(16);
        style(&row, "row");
        let labels = vertical(0);
        labels.set_valign(gtk::Align::Center);
        labels.pack_start(&wrapped(self.loc.t(key), "", self.loc), false, false, 0);
        if let Some(detail) = detail {
            labels.pack_start(&detail, false, false, 0);
            style(&row, "detailed");
        }
        row.pack_start(&labels, true, true, 0);
        control.set_valign(gtk::Align::Center);
        accessible(control, self.loc.t(key));
        row.pack_end(control, false, false, 0);
        root.pack_start(&row, false, false, 0);
        row
    }

    fn switch(
        &self,
        root: &gtk::Box,
        key: &str,
        detail: Option<gtk::Label>,
        get: impl Fn(&Config) -> bool + Copy + 'static,
        set: impl Fn(&mut Config, bool) + 'static,
    ) -> gtk::Box {
        let control = gtk::Switch::new();
        control.set_active(get(&self.app.config.borrow()));
        let weak = Rc::downgrade(self.app);
        control.connect_active_notify(move |control| {
            if let Some(app) = weak.upgrade() {
                let active = control.is_active();
                if get(&app.config.borrow()) != active {
                    app.change(|cfg| set(cfg, active));
                }
            }
        });
        let shown = control.clone();
        self.on_change(move |app| shown.set_active(get(&app.config.borrow())));
        self.row(root, key, &control, detail)
    }

    fn toggle(
        &self,
        root: &gtk::Box,
        key: &str,
        detail: Option<gtk::Label>,
        field: Field<bool>,
    ) -> gtk::Box {
        self.switch(
            root,
            key,
            detail,
            move |cfg| *field(&mut cfg.clone()),
            move |cfg, active| *field(cfg) = active,
        )
    }

    /// Related on/off choices on one line.
    fn checks(&self, root: &gtk::Box, key: &str, options: &[(&str, Field<bool>)]) {
        let row = horizontal(14);
        for &(name, field) in options {
            let check = gtk::CheckButton::new();
            let label = text(self.loc.t(name), "", self.loc);
            label.set_ellipsize(pango::EllipsizeMode::End);
            check.add(&label);
            accessible(&check, self.loc.t(name));
            let get = move |cfg: &Config| *field(&mut cfg.clone());
            check.set_active(get(&self.app.config.borrow()));
            let weak = Rc::downgrade(self.app);
            check.connect_toggled(move |check| {
                if let Some(app) = weak.upgrade() {
                    let active = check.is_active();
                    if get(&app.config.borrow()) != active {
                        app.change(|cfg| *field(cfg) = active);
                    }
                }
            });
            let shown = check.clone();
            self.on_change(move |app| shown.set_active(get(&app.config.borrow())));
            row.pack_start(&check, false, false, 0);
        }
        self.field(root, key, &row);
    }

    /// Buttons of which exactly one is on.
    fn radios(
        &self,
        options: &[(&'static str, &str)],
        get: impl Fn(&Config) -> String + Copy + 'static,
        set: impl Fn(&mut Config, &str) + Copy + 'static,
    ) -> Vec<gtk::RadioButton> {
        let current = get(&self.app.config.borrow());
        let mut radios: Vec<gtk::RadioButton> = Vec::new();
        for (_, name) in options {
            let radio = radios
                .first()
                .map_or_else(gtk::RadioButton::new, gtk::RadioButton::from_widget);
            radio.set_mode(false);
            accessible(&radio, name);
            radios.push(radio);
        }
        for (radio, (value, _)) in radios.iter().zip(options) {
            radio.set_active(*value == current);
        }
        for (radio, &(value, _)) in radios.iter().zip(options) {
            let weak = Rc::downgrade(self.app);
            radio.connect_toggled(move |radio| {
                if let Some(app) = weak.upgrade() {
                    if radio.is_active() && get(&app.config.borrow()) != value {
                        app.change(|cfg| set(cfg, value));
                    }
                }
            });
            let shown = radio.clone();
            self.on_change(move |app| {
                if get(&app.config.borrow()) == value {
                    shown.set_active(true);
                }
            });
        }
        radios
    }

    fn choose(
        &self,
        root: &gtk::Box,
        key: &str,
        options: &[(&'static str, &str)],
        get: impl Fn(&Config) -> String + Copy + 'static,
        set: impl Fn(&mut Config, &str) + Copy + 'static,
    ) -> gtk::Box {
        let row = horizontal(0);
        row.set_halign(gtk::Align::Start);
        style(&row, "choice");
        let radios = self.radios(options, get, set);
        for (radio, (_, name)) in radios.iter().zip(options) {
            let label = text(name, "", self.loc);
            label.set_ellipsize(pango::EllipsizeMode::End);
            radio.add(&label);
            row.pack_start(radio, false, false, 0);
        }
        self.field(root, key, &row)
    }

    fn segments(
        &self,
        root: &gtk::Box,
        key: &str,
        options: &[(&'static str, &str)],
        field: Field<String>,
    ) -> gtk::Box {
        self.choose(
            root,
            key,
            options,
            move |cfg| field(&mut cfg.clone()).clone(),
            move |cfg, value| *field(cfg) = value.into(),
        )
    }

    /// A slider in percent.
    fn scale(
        &self,
        (min, max): (f64, f64),
        get: fn(&Config) -> f64,
        set: fn(&mut Config, f64),
    ) -> gtk::Scale {
        let control =
            gtk::Scale::with_range(gtk::Orientation::Horizontal, min * 100., max * 100., 5.);
        control.set_digits(0);
        control.set_value_pos(gtk::PositionType::Right);
        let loc = self.loc;
        control.connect_format_value(move |_, value| {
            let unit = if loc.persian_digits { "٪" } else { "%" };
            format!("{}{unit}", loc.number(value.round()))
        });
        control.set_value(get(&self.app.config.borrow()) * 100.);
        let weak = Rc::downgrade(self.app);
        let pending = Rc::new(Cell::new(false));
        control.connect_value_changed(move |control| {
            // Dragging changes the value many times a second. Save it at most ten times.
            if pending.replace(true) {
                return;
            }
            let (weak, pending, control) = (weak.clone(), pending.clone(), control.downgrade());
            glib::timeout_add_local_once(Duration::from_millis(100), move || {
                pending.set(false);
                if let (Some(app), Some(control)) = (weak.upgrade(), control.upgrade()) {
                    let value = control.value().round() / 100.;
                    app.change(|cfg| set(cfg, value));
                }
            });
        });
        control
    }
}

fn divide(root: &gtk::Box) {
    let line = gtk::Separator::new(gtk::Orientation::Horizontal);
    line.set_margin_top(px(5));
    line.set_margin_bottom(px(5));
    root.pack_start(&line, false, false, 0);
}

fn plain(label: &str, clicked: impl Fn() + 'static) -> gtk::Button {
    let control = button(label, "", clicked);
    control.set_halign(gtk::Align::Start);
    style(&control, "bordered");
    control
}

fn landscape(app: &App, cr: &cairo::Context, value: &str, (w, h): (i32, i32)) {
    let (w, h) = (f64::from(w), f64::from(h));
    theme::rounded(cr, 0., 0., w, h, 9.);
    cr.clip();
    if value == "classic" {
        let mut cfg = app.config.borrow().clone();
        cfg.appearance.style = "classic".into();
        let palette = theme::palette(&cfg, app.today.get(), None);
        theme::source(cr, palette.line, 1.);
        let _ = cr.paint();
        let day = jalali(app.today.get()).map_or(1, |date| date.day);
        theme::source(cr, &palette.accent_text, 1.);
        // The name starts at the other end.
        let side = if app.locale().rtl { -1. } else { 1. };
        cr.move_to(side * w * 0.28, h / 2. - 20.);
        theme::cairo_text(
            cr,
            &app.locale().number(day),
            &theme::font(&cfg),
            25.,
            pango::Weight::Semibold,
            pango::Alignment::Center,
            w,
        );
        return;
    }
    // The four scenes share one composition, so side by side they make a single view.
    let seasons = SEASONS
        .iter()
        .filter(|name| value == "auto" || **name == value);
    let width = w / seasons.clone().count() as f64;
    for (index, season) in (0..).zip(seasons) {
        let x = if app.locale().rtl {
            w - width * f64::from(index + 1)
        } else {
            width * f64::from(index)
        };
        let _ = cr.save();
        cr.rectangle(x, 0., width, h);
        cr.clip();
        app.artwork.paint(cr, season, w, h, 1.);
        let _ = cr.restore();
    }
    // Only the name needs a dark backing.
    let shade = cairo::LinearGradient::new(0., 0., 0., h);
    let (r, g, b) = theme::rgb("#101A28");
    for (stop, alpha) in [(0.1, 0.), (0.55, 0.62), (1., 0.86)] {
        shade.add_color_stop_rgba(stop, r, g, b, alpha);
    }
    let _ = cr.set_source(&shade);
    let _ = cr.paint();
}

fn swatch(app: &App, cr: &cairo::Context, value: &str) {
    let mut cfg = app.config.borrow().clone();
    cfg.appearance.accent_source = if value == "seasonal" {
        value.into()
    } else {
        "custom".into()
    };
    if value.starts_with('#') {
        cfg.appearance.accent_color = value.into();
    }
    let palette = theme::palette(&cfg, app.today.get(), None);
    cr.scale(density(), density());
    theme::source(cr, &palette.accent, 1.);
    cr.arc(10., 10., 10., 0., std::f64::consts::TAU);
    let _ = cr.fill();
    if value == "seasonal" {
        card::season_mark(cr, palette.season, 10., 10., 6., palette.selected_fg);
    }
}

fn pick_color(app: &Rc<App>) {
    let loc = app.locale();
    let dialog = gtk::ColorChooserDialog::new(Some(loc.t("pick_color")), Some(&app.shell.window));
    dress(&dialog);
    dialog.set_modal(true);
    dialog.set_use_alpha(false);
    if let Ok(color) = gdk::RGBA::parse(&app.config.borrow().appearance.accent_color) {
        dialog.set_rgba(&color);
    }
    let weak = Rc::downgrade(app);
    dialog.connect_response(move |dialog, response| {
        if let Some(app) = weak.upgrade().filter(|_| response == gtk::ResponseType::Ok) {
            let color = dialog.rgba();
            let [r, g, b] = [color.red(), color.green(), color.blue()]
                .map(|channel| (channel * 255.).round() as u8);
            app.change(|cfg| {
                cfg.appearance.accent_color = format!("#{r:02X}{g:02X}{b:02X}");
                cfg.appearance.accent_source = "custom".into();
            });
        }
        // GTK owns the top-level until destruction, and no widget is accessed afterward.
        unsafe {
            dialog.destroy();
        }
    });
    dialog.show_all();
}
