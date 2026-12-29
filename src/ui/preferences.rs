use super::{
    accessible, action, button, card::draw_preview, clear, horizontal, style, tabs, theme,
    vertical, wrapped,
};
use crate::{
    app::App,
    config::{self, Appearance, Config, CATEGORIES, SEASONS},
    locale::Locale,
};
use gtk::{gdk, glib, prelude::*};
use serde_json::Value;
use std::{cell::Cell, path::Path, rc::Rc, time::Duration};

const SECTIONS: [&str; 4] = ["appearance", "dates", "events", "desktop"];

pub fn render(app: &Rc<App>, pane: &gtk::Box) {
    clear(pane);
    let loc = app.locale();
    let cfg = app.config.borrow().clone();
    let prefs = Preferences {
        app,
        loc,
        settings: serde_json::to_value(&cfg).expect("preferences serialize"),
    };
    let stack = gtk::Stack::new();
    stack.set_vhomogeneous(false);
    stack.set_hhomogeneous(false);
    stack.set_transition_type(theme::control_transition(&cfg));
    stack.set_transition_duration(140);
    let section = app.shell.preferences_section.borrow().clone();
    let target = stack.clone();
    let sections = tabs(app, &SECTIONS, &section, move |app, key| {
        app.shell.preferences_section.replace(key.into());
        target.set_visible_child_name(key);
    });
    pane.pack_start(&sections, false, false, 0);
    pane.pack_start(&stack, false, false, 0);

    let appearance = group(&stack, "appearance");
    let dates = group(&stack, "dates");
    let events = group(&stack, "events");
    let desktop = group(&stack, "desktop");
    stack.set_visible_child_name(&section);

    let preview = preview(app);
    appearance.pack_start(&preview, false, false, 0);
    app.shell.preview.replace(Some(preview));
    let look = rows(&appearance);
    prefs.combo(
        &look,
        "theme",
        "appearance",
        "theme",
        &[("dark", "dark"), ("light", "light")],
    );
    prefs.combo(
        &look,
        "style",
        "appearance",
        "style",
        &[("seasonal", "seasonal"), ("classic", "classic")],
    );
    let season_options = [
        ("auto", "auto"),
        (SEASONS[0], SEASONS[0]),
        (SEASONS[1], SEASONS[1]),
        (SEASONS[2], SEASONS[2]),
        (SEASONS[3], SEASONS[3]),
    ];
    let seasons = prefs.combo(&look, "season", "appearance", "season", &season_options);
    let tiles = season_tiles(app, &seasons);
    style(&tiles, "row");
    style(&tiles, "tiles");
    look.pack_start(&tiles, false, false, 0);
    prefs.combo(
        &look,
        "accent_source",
        "appearance",
        "accent_source",
        &[("seasonal", "seasonal"), ("custom", "custom_accent")],
    );
    let accent = gtk::ColorButton::with_rgba(
        &gdk::RGBA::parse(&cfg.appearance.accent_color).expect("validated accent"),
    );
    let weak = Rc::downgrade(app);
    accent.connect_color_set(move |button| {
        if let Some(app) = weak.upgrade() {
            let color = button.rgba();
            let hex = format!(
                "#{:02X}{:02X}{:02X}",
                (color.red() * 255.).round() as u8,
                (color.green() * 255.).round() as u8,
                (color.blue() * 255.).round() as u8
            );
            app.shell.invalidate_preferences();
            app.change(|cfg| {
                cfg.appearance.accent_color = hex;
                cfg.appearance.accent_source = "custom".into();
            });
        }
    });
    prefs.row(&look, "custom_accent", &accent, None);
    let artwork = rows(&appearance);
    prefs.toggle(&artwork, "show_artwork", "appearance", "show_artwork", None);
    prefs.number(&artwork, "artwork_intensity", "artwork_intensity", (0., 1.));
    prefs.toggle(
        &artwork,
        "follow_month",
        "appearance",
        "calendar_follow_viewed_month",
        Some("follow_help"),
    );
    prefs.toggle(
        &artwork,
        "motion_effects",
        "appearance",
        "motion_effects",
        Some("motion_help"),
    );
    let sizes = rows(&appearance);
    prefs.number(&sizes, "opacity", "background_opacity", (0.5, 1.));
    prefs.number(&sizes, "scale", "widget_scale", (0.8, 1.6));
    prefs.number(&sizes, "text_size", "text_scale", (0.85, 1.4));
    prefs.combo(
        &sizes,
        "font",
        "appearance",
        "font_mode",
        &[
            ("vazirmatn", "Vazirmatn"),
            ("system", "system"),
            ("custom", "custom"),
        ],
    );
    let font = gtk::FontButton::new();
    font.set_font(&cfg.appearance.custom_font_family);
    font.set_show_size(false);
    font.set_use_font(true);
    font.set_level(gtk::FontChooserLevel::FAMILY);
    let weak = Rc::downgrade(app);
    font.connect_font_set(move |font| {
        if let (Some(app), Some(family)) = (weak.upgrade(), font.font_family()) {
            app.shell.invalidate_preferences();
            app.change(|cfg| {
                cfg.appearance.custom_font_family = family.name().to_string();
                cfg.appearance.font_mode = "custom".into();
            });
        }
    });
    for child in font.children() {
        style(&child, "bordered");
    }
    prefs.row(&sizes, "custom", &font, Some("font_help"));
    if !app.fonts_loaded {
        appearance.pack_start(
            &wrapped(loc.t("font_load_error"), "holiday", loc),
            false,
            false,
            0,
        );
    }
    appearance.pack_start(
        &plain(
            loc.t("reset_appearance"),
            action(app, |app| {
                app.shell.invalidate_preferences();
                app.change(|cfg| cfg.appearance = Appearance::default());
            }),
        ),
        false,
        false,
        0,
    );

    let language = rows(&dates);
    prefs.combo(
        &language,
        "language",
        "",
        "language",
        &[("fa", "فارسی"), ("en", "English")],
    );
    prefs.combo(
        &language,
        "digits",
        "",
        "digits",
        &[("persian", "persian"), ("latin", "latin")],
    );
    prefs.combo(
        &language,
        "timezone",
        "",
        "timezone",
        &[("Asia/Tehran", "tehran"), ("system", "system")],
    );
    let help = wrapped(loc.t("zone_help"), "muted", loc);
    help.set_margin_bottom(9);
    language.pack_start(&help, false, false, 0);
    let columns = rows(&dates);
    for (key, field, help) in [
        (
            "numerical_dates",
            "prefer_numerical_dates",
            Some("numerical_help"),
        ),
        ("gregorian_cells", "show_gregorian_cell_numbers", None),
        ("hijri_column", "show_hijri_column", None),
        ("gregorian_column", "show_gregorian_column", None),
        ("countdown", "show_next_public_holiday", None),
    ] {
        prefs.toggle(&columns, key, "calendar", field, help);
    }
    let categories = rows(&events);
    for category in CATEGORIES {
        let switch = gtk::Switch::new();
        switch.set_active(
            cfg.events
                .visible_categories
                .iter()
                .any(|name| name == category),
        );
        let weak = Rc::downgrade(app);
        switch.connect_active_notify(move |switch| {
            if let Some(app) = weak.upgrade() {
                app.change(|cfg| {
                    cfg.events
                        .visible_categories
                        .retain(|value| value != category);
                    if switch.is_active() {
                        cfg.events.visible_categories.push(category.into());
                    }
                });
            }
        });
        prefs.row(&categories, category, &switch, None);
    }
    prefs.toggle(
        &rows(&events),
        "show_holidays",
        "events",
        "show_public_holidays",
        None,
    );
    for report in &app.repo.reports {
        let status = loc.t(if report.trusted {
            "coverage"
        } else {
            "incomplete"
        });
        let message = loc.number(format!(
            "{status} · {} · {}",
            report.year, report.data_version
        ));
        events.pack_start(&wrapped(&message, "muted", loc), false, false, 0);
    }
    for error in &app.repo.errors {
        events.pack_start(
            &wrapped(
                &format!("{} · {error}", loc.t("source_error")),
                "holiday",
                loc,
            ),
            false,
            false,
            0,
        );
    }

    let path = config::autostart_path();
    let startup = gtk::Switch::new();
    startup.set_active(config::autostart_enabled(&path));
    let weak = Rc::downgrade(app);
    startup.connect_state_set(move |switch, requested| {
        if let Err(error) = config::set_autostart(&path, requested, Path::new("/usr/bin/rooz")) {
            if let Some(app) = weak.upgrade() {
                app.error(&error.to_string());
            }
            switch.set_state(!requested);
            switch.set_active(!requested);
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    prefs.row(&rows(&desktop), "startup", &startup, Some("startup_help"));
    let placement = rows(&desktop);
    for (key, field) in [
        ("lock", "locked"),
        ("above", "always_on_top"),
        ("all_workspaces", "all_workspaces"),
    ] {
        prefs.toggle(&placement, key, "window", field, None);
    }
    desktop.pack_start(
        &plain(
            loc.t("reset_position"),
            action(app, |app| app.reset_position()),
        ),
        false,
        false,
        0,
    );
    let notifications = rows(&desktop);
    prefs.toggle(
        &notifications,
        "desktop_notifications",
        "personal",
        "notifications_enabled",
        Some("reminder_runtime"),
    );
    if let Some(parent) = app
        .shell
        .notification_status
        .parent()
        .and_downcast::<gtk::Container>()
    {
        parent.remove(&app.shell.notification_status);
    }
    app.shell.notification_status.set_xalign(0.);
    app.shell.notification_status.set_margin_bottom(9);
    notifications.pack_start(&app.shell.notification_status, false, false, 0);
    desktop.pack_start(
        &plain(
            loc.t("test_notification"),
            action(app, |app| {
                if app.config.borrow().personal.notifications_enabled {
                    app.notifier.test(app);
                } else {
                    app.error(app.locale().t("notifications_off"));
                }
            }),
        ),
        false,
        false,
        0,
    );
    if app.config_recovered {
        desktop.pack_start(
            &wrapped(loc.t("config_recovered"), "holiday", loc),
            false,
            false,
            0,
        );
    }
    pane.show_all();
}

fn group(stack: &gtk::Stack, key: &'static str) -> gtk::Box {
    let pane = vertical(12);
    pane.show();
    stack.add_named(&pane, key);
    pane
}

/// Related settings on one surface.
fn rows(group: &gtk::Box) -> gtk::Box {
    let rows = vertical(0);
    style(&rows, "surface");
    style(&rows, "rows");
    group.pack_start(&rows, false, false, 0);
    rows
}

fn plain(label: &str, clicked: impl Fn() + 'static) -> gtk::Button {
    let control = button(label, "", clicked);
    control.set_halign(gtk::Align::Start);
    style(&control, "bordered");
    control
}

struct Preferences<'a> {
    app: &'a Rc<App>,
    loc: Locale,
    settings: Value,
}

impl Preferences<'_> {
    fn row(
        &self,
        group: &gtk::Box,
        key: &str,
        control: &impl IsA<gtk::Widget>,
        help: Option<&str>,
    ) {
        let row = horizontal(12);
        style(&row, "row");
        let labels = vertical(2);
        labels.set_valign(gtk::Align::Center);
        labels.pack_start(&wrapped(self.loc.t(key), "", self.loc), false, false, 0);
        if let Some(help) = help {
            labels.pack_start(
                &wrapped(self.loc.t(help), "muted", self.loc),
                false,
                false,
                0,
            );
        }
        row.pack_start(&labels, true, true, 0);
        control.set_valign(gtk::Align::Center);
        row.pack_end(control, false, false, 0);
        accessible(control, self.loc.t(key));
        group.pack_start(&row, false, false, 0);
    }

    fn combo(
        &self,
        group: &gtk::Box,
        key: &str,
        section: &'static str,
        field: &'static str,
        options: &[(&str, &str)],
    ) -> gtk::ComboBoxText {
        let control = gtk::ComboBoxText::new();
        for (id, label) in options {
            let title = if ["Vazirmatn", "English", "فارسی"].contains(label) {
                *label
            } else {
                self.loc.t(label)
            };
            control.append(Some(id), title);
        }
        let current = if section.is_empty() {
            &self.settings[field]
        } else {
            &self.settings[section][field]
        };
        control.set_active_id(current.as_str());
        let weak = Rc::downgrade(self.app);
        control.connect_changed(move |control| {
            if let (Some(app), Some(value)) = (weak.upgrade(), control.active_id()) {
                change(&app, section, field, Value::from(value.as_str()));
            }
        });
        self.row(group, key, &control, None);
        control
    }

    fn toggle(
        &self,
        group: &gtk::Box,
        key: &str,
        section: &'static str,
        field: &'static str,
        help: Option<&str>,
    ) {
        let control = gtk::Switch::new();
        control.set_active(
            self.settings[section][field]
                .as_bool()
                .expect("boolean preference"),
        );
        let weak = Rc::downgrade(self.app);
        control.connect_active_notify(move |control| {
            if let Some(app) = weak.upgrade() {
                change(&app, section, field, Value::from(control.is_active()));
            }
        });
        self.row(group, key, &control, help);
    }

    fn number(&self, group: &gtk::Box, key: &str, field: &'static str, (min, max): (f64, f64)) {
        let control =
            gtk::Scale::with_range(gtk::Orientation::Horizontal, min * 100., max * 100., 5.);
        control.set_digits(0);
        control.set_value_pos(gtk::PositionType::Left);
        let loc = self.loc;
        control.connect_format_value(move |_, value| {
            let unit = if loc.persian_digits { "٪" } else { "%" };
            format!("{}{unit}", loc.number(value.round()))
        });
        control.set_value(
            self.settings["appearance"][field]
                .as_f64()
                .expect("numerical preference")
                * 100.,
        );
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
                    let value = Value::from(control.value().round() / 100.);
                    change(&app, "appearance", field, value);
                }
            });
        });
        self.row(group, key, &control, None);
    }
}

fn change(app: &Rc<App>, section: &str, field: &str, value: Value) {
    let mut updated = serde_json::to_value(&*app.config.borrow()).expect("preferences serialize");
    if section.is_empty() {
        updated[field] = value;
    } else {
        updated[section][field] = value;
    }
    match Config::validate(updated) {
        Ok(cfg) => app.change(|config| *config = cfg),
        Err(error) => app.error(&error.to_string()),
    }
}

fn season_tiles(app: &Rc<App>, selector: &gtk::ComboBoxText) -> gtk::FlowBox {
    let flow = gtk::FlowBox::new();
    flow.set_selection_mode(gtk::SelectionMode::None);
    flow.set_min_children_per_line(2);
    flow.set_max_children_per_line(4);
    flow.set_column_spacing(4);
    flow.set_row_spacing(4);
    flow.set_homogeneous(true);
    let loc = app.locale();
    for season in SEASONS {
        let choice = gtk::Button::new();
        let body = vertical(4);
        if let Some(image) = app
            .artwork
            .get(season)
            .and_then(|image| image.scale_simple(89, 48, gtk::gdk_pixbuf::InterpType::Bilinear))
        {
            body.pack_start(&gtk::Image::from_pixbuf(Some(&image)), false, false, 0);
        }
        body.pack_start(&gtk::Label::new(Some(loc.t(season))), false, false, 0);
        choice.add(&body);
        accessible(&choice, loc.t(season));
        style(&choice, "bordered");
        let selector_weak = selector.downgrade();
        choice.connect_clicked(move |_| {
            if let Some(selector) = selector_weak.upgrade() {
                selector.set_active_id(Some(season));
            }
        });
        let sync = move |selector: &gtk::ComboBoxText, choice: &gtk::Button| {
            let context = choice.style_context();
            if selector.active_id().as_deref() == Some(season) {
                context.add_class("selected");
            } else {
                context.remove_class("selected");
            }
        };
        sync(selector, &choice);
        let choice_weak = choice.downgrade();
        selector.connect_changed(move |selector| {
            if let Some(choice) = choice_weak.upgrade() {
                sync(selector, &choice);
            }
        });
        flow.add(&choice);
    }
    flow
}

fn preview(app: &Rc<App>) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_size_request(-1, 190);
    accessible(&area, app.locale().t("widget_preview"));
    let weak = Rc::downgrade(app);
    area.connect_draw(move |area, cr| {
        if let Some(app) = weak.upgrade() {
            draw_preview(&app, cr, (area.allocated_width(), area.allocated_height()));
        }
        glib::Propagation::Proceed
    });
    area
}
