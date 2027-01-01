use super::{
    accessible, action, button, clear, dress, heading, horizontal, px, scroll, style, vertical,
    wrapped,
};
use crate::{
    app::App,
    calendar::jalali,
    locale::{CalendarKind, Locale},
    personal::{self, Item, Occurrence, KINDS, REPEATS},
    search::{self, DateMode},
    ui::shell::View,
};
use chrono::{Datelike, NaiveDate};
use gtk::prelude::*;
use std::{cell::Cell, rc::Rc};

const MODES: [&str; 4] = ["selected_day", "today", "upcoming", "all_entries"];
const REPEAT_KEYS: [&str; 4] = [
    "no_repeat",
    "repeat_daily",
    "repeat_weekly",
    "repeat_annual",
];

pub fn render(app: &Rc<App>, root: &gtk::Box) {
    clear(root);
    let loc = app.locale();
    heading(root, loc.t("personal"), loc);
    let controls = horizontal(6);
    let filter = gtk::ComboBoxText::new();
    let mode = app.shell.personal_mode.borrow().clone();
    for key in MODES {
        filter.append(Some(key), loc.t(key));
    }
    filter.set_active_id(Some(&mode));
    accessible(&filter, loc.t("personal_filter"));
    let weak = Rc::downgrade(app);
    filter.connect_changed(move |combo| {
        if let (Some(app), Some(mode)) = (weak.upgrade(), combo.active_id()) {
            app.shell.personal_mode.replace(mode.to_string());
            app.shell.refresh(&app);
        }
    });
    controls.pack_start(&filter, true, true, 0);
    let add = button(
        loc.t("new_entry"),
        "",
        action(app, |app| edit(app, app.selected.get(), None)),
    );
    add.set_sensitive(app.personal.borrow().is_some());
    style(&add, "bordered");
    controls.pack_end(&add, false, false, 0);
    root.pack_start(&controls, false, false, 0);
    if app.personal.borrow().is_none() {
        root.pack_start(
            &wrapped(loc.t("personal_unavailable"), "holiday", loc),
            false,
            false,
            0,
        );
        return;
    }

    let notice = horizontal(12);
    style(&notice, "surface");
    let control = if app.config.borrow().personal.notifications_enabled {
        button(
            loc.t("test_notification"),
            "",
            action(app, |app| app.notifier.test(app)),
        )
    } else {
        button(
            loc.t("enable_notifications"),
            "",
            action(app, |app| {
                app.shell.invalidate_preferences();
                app.change(|cfg| cfg.personal.notifications_enabled = true);
            }),
        )
    };
    style(&control, "bordered");
    control.set_valign(gtk::Align::Center);
    notice.pack_end(&control, false, false, 0);
    if let Some(parent) = app
        .shell
        .notification_status
        .parent()
        .and_downcast::<gtk::Container>()
    {
        parent.remove(&app.shell.notification_status);
        app.shell.invalidate_preferences();
    }
    app.shell.notification_status.set_xalign(0.);
    app.shell.notification_status.set_margin_bottom(0);
    notice.pack_start(&app.shell.notification_status, true, true, 0);
    app.shell.update_personal_status(app);

    let selected = app.selected.get();
    let today = app.today.get();
    let entries = {
        let personal = app.personal.borrow();
        let store = personal.as_ref().unwrap();
        match mode.as_str() {
            "selected_day" => store.on(selected),
            "today" => store.on(today),
            _ => store.entries(today, mode == "all_entries"),
        }
    };
    add_undo(app, root);
    match entries {
        Ok(entries) => {
            if entries.is_empty() {
                root.pack_start(
                    &wrapped(loc.t("personal_empty"), "muted", loc),
                    false,
                    false,
                    0,
                );
            }
            if entries.len() > 100 {
                root.pack_start(
                    &wrapped(loc.t("personal_limit"), "muted", loc),
                    false,
                    false,
                    0,
                );
            }
            for occurrence in entries.into_iter().take(100) {
                root.pack_start(&entry_row(app, occurrence, true), false, false, 0);
            }
        }
        Err(error) => app.personal_failed(&error),
    }
    root.pack_start(&notice, false, false, 0);
}

pub fn render_day(app: &Rc<App>, root: &gtk::Box, date: NaiveDate) {
    let loc = app.locale();
    let panel = vertical(8);
    let controls = horizontal(7);
    let title = wrapped(loc.t("personal"), "day-detail-title", loc);
    controls.pack_start(&title, true, true, 0);
    let control = button(
        loc.t("new_entry"),
        "",
        // The day before can still be fading out here.
        action(app, |app| edit(app, app.selected.get(), None)),
    );
    style(&control, "bordered");
    control.set_sensitive(app.personal.borrow().is_some());
    controls.pack_end(&control, false, false, 0);
    panel.pack_start(&controls, false, false, 0);
    add_undo(app, &panel);
    let items = app
        .personal
        .borrow()
        .as_ref()
        .map(|store| store.on(date))
        .transpose();
    match items {
        Ok(Some(items)) => {
            let count = items.len();
            if count == 0 {
                panel.pack_start(
                    &wrapped(loc.t("day_entries_empty"), "muted", loc),
                    false,
                    false,
                    0,
                );
            }
            for occurrence in items.into_iter().take(5) {
                panel.pack_start(&entry_row(app, occurrence, false), false, false, 0);
            }
            if count > 5 {
                panel.pack_start(
                    &button(
                        loc.t("show_personal"),
                        "",
                        action(app, |app| {
                            app.shell.personal_mode.replace("selected_day".into());
                            app.show(View::Personal);
                        }),
                    ),
                    false,
                    false,
                    0,
                );
            }
        }
        Ok(None) => panel.pack_start(
            &wrapped(loc.t("personal_unavailable"), "holiday", loc),
            false,
            false,
            0,
        ),
        Err(error) => {
            app.personal_failed(&error);
            panel.pack_start(
                &wrapped(loc.t("personal_unavailable"), "holiday", loc),
                false,
                false,
                0,
            );
        }
    }
    root.pack_start(&panel, false, false, 0);
}

fn add_undo(app: &Rc<App>, root: &gtk::Box) {
    if let Some(id) = app.last_deleted.borrow().clone() {
        let loc = app.locale();
        let notice = horizontal(6);
        notice.pack_start(
            &wrapped(loc.t("entry_deleted"), "muted", loc),
            true,
            true,
            0,
        );
        notice.pack_end(
            &button(
                loc.t("undo"),
                "",
                action(app, move |app| {
                    let result = app
                        .personal
                        .borrow()
                        .as_ref()
                        .unwrap()
                        .set_deleted(&id, false);
                    match result {
                        Ok(()) => {
                            app.last_deleted.replace(None);
                            app.personal_changed();
                        }
                        Err(error) => app.error(&error.to_string()),
                    }
                }),
            ),
            false,
            false,
            0,
        );
        root.pack_start(&notice, false, false, 0);
    }
}

fn entry_row(app: &Rc<App>, occurrence: Occurrence, show_date: bool) -> gtk::Box {
    let loc = app.locale();
    let row = vertical(5);
    style(&row, if show_date { "surface" } else { "entry" });
    let item = &occurrence.item;
    let day = occurrence.day;
    row.pack_start(
        &wrapped(&item.title, "day-detail-title", loc),
        false,
        false,
        0,
    );
    let repeat = REPEATS
        .iter()
        .position(|name| *name == item.repeat)
        .unwrap();
    let mut description = format!("{} · {}", loc.t(&item.kind), loc.t(REPEAT_KEYS[repeat]));
    if show_date {
        let date = loc.dates(
            day,
            &app.repo,
            app.config.borrow().calendar.prefer_numerical_dates,
        )[0]
        .clone();
        description.push_str(&format!(" · {date}"));
    }
    if matches!(item.kind.as_str(), "appointment" | "task") || item.notify {
        description.push_str(&format!(" · {}", loc.number(item.time_text())));
    }
    row.pack_start(&wrapped(&description, "muted", loc), false, false, 0);
    if !item.body.is_empty() {
        let mut excerpt: String = item
            .body
            .chars()
            .take(if show_date { 260 } else { 160 })
            .collect();
        if excerpt.len() < item.body.len() {
            excerpt.push('…');
        }
        row.pack_start(&wrapped(&excerpt, "", loc), false, false, 0);
    }
    let controls = horizontal(4);
    let id = item.id.clone();
    let check = gtk::CheckButton::with_label(loc.t("done"));
    check.set_active(occurrence.status.done);
    let weak = Rc::downgrade(app);
    let resetting = Cell::new(false);
    check.connect_toggled(move |check| {
        if resetting.get() {
            return;
        }
        if let Some(app) = weak.upgrade() {
            let requested = check.is_active();
            let result = app
                .personal
                .borrow_mut()
                .as_mut()
                .unwrap()
                .set_done(&id, day, requested);
            match result {
                Ok(()) => app.personal_changed(),
                Err(error) => {
                    resetting.set(true);
                    check.set_active(!requested);
                    resetting.set(false);
                    app.error(&error.to_string());
                }
            }
        }
    });
    controls.pack_start(&check, false, false, 0);
    let id = item.id.clone();
    controls.pack_end(
        &button(
            loc.t("delete"),
            "",
            action(app, move |app| {
                let result = app
                    .personal
                    .borrow()
                    .as_ref()
                    .unwrap()
                    .set_deleted(&id, true);
                match result {
                    Ok(()) => {
                        app.last_deleted.replace(Some(id.clone()));
                        app.personal_changed();
                    }
                    Err(error) => app.error(&error.to_string()),
                }
            }),
        ),
        false,
        false,
        0,
    );
    let id = item.id.clone();
    controls.pack_end(
        &button(
            loc.t("edit"),
            "",
            action(app, move |app| edit(app, day, Some(&id))),
        ),
        false,
        false,
        0,
    );
    row.pack_start(&controls, false, false, 0);
    row
}

pub fn edit(app: &Rc<App>, day: NaiveDate, id: Option<&str>) {
    let loc = app.locale();
    let item = if let Some(store) = app.personal.borrow().as_ref() {
        match id.map(|id| store.get(id)).transpose() {
            Ok(Some(Some(item))) => item,
            Ok(Some(None)) => return,
            Ok(None) => Item::new(day),
            Err(error) => {
                app.personal_failed(&error);
                return;
            }
        }
    } else {
        app.error(loc.t("personal_unavailable"));
        return;
    };
    let dialog = gtk::Dialog::with_buttons(
        Some(loc.t(if id.is_some() {
            "edit_entry"
        } else {
            "new_entry"
        })),
        Some(&app.shell.window),
        gtk::DialogFlags::MODAL | gtk::DialogFlags::DESTROY_WITH_PARENT,
        &[
            (loc.t("cancel"), gtk::ResponseType::Cancel),
            (loc.t("save"), gtk::ResponseType::Accept),
        ],
    );
    dress(&dialog);
    dialog.set_default_size(px(510), px(570));
    dialog.set_default_response(gtk::ResponseType::Accept);
    let discard = dialog.add_button(loc.t("discard"), gtk::ResponseType::Reject);
    // It appears only after Cancel would lose changes.
    discard.hide();
    discard.set_no_show_all(true);
    if let Some(save) = dialog.widget_for_response(gtk::ResponseType::Accept) {
        style(&save, "suggested-action");
    }

    let root = vertical(9);
    root.set_border_width(px(14) as u32);
    let title = gtk::Entry::new();
    title.set_max_length(200);
    title.set_text(&item.title);
    title.set_activates_default(true);
    field(&root, loc.t("entry_title"), &title, loc);
    let kind = combo(&KINDS, &KINDS, &item.kind, loc);
    field(&root, loc.t("entry_kind"), &kind, loc);
    let date = gtk::Entry::new();
    date.set_text(&date_text(loc, item.day, DateMode::Shamsi));
    field(&root, loc.t("entry_date"), &date, loc);
    let calendar = combo(
        &["shamsi", "gregorian"],
        &["shamsi", "gregorian"],
        "shamsi",
        loc,
    );
    field(&root, loc.t("date_calendar"), &calendar, loc);
    let repeat = combo(&REPEATS, &REPEAT_KEYS, &item.repeat, loc);
    field(&root, loc.t("repeat_schedule"), &repeat, loc);
    root.pack_start(
        &wrapped(loc.t("repeat_help"), "muted", loc),
        false,
        false,
        0,
    );
    let time = gtk::Entry::new();
    time.set_max_length(5);
    time.set_text(&loc.number(item.time_text()));
    field(&root, loc.t("reminder_time"), &time, loc);
    let time_zone = if app.config.borrow().timezone == "system" {
        "system_time"
    } else {
        "tehran_time"
    };
    root.pack_start(&wrapped(loc.t(time_zone), "muted", loc), false, false, 0);
    let notify = gtk::CheckButton::with_label(loc.t("notify_entry"));
    notify.set_active(item.notify);
    root.pack_start(&notify, false, false, 0);
    if !app.config.borrow().personal.notifications_enabled {
        let weak = Rc::downgrade(app);
        let enable = button(
            loc.t("enable_notifications"),
            loc.t("reminder_runtime_short"),
            || (),
        );
        enable.connect_clicked(move |enable| {
            if let Some(app) = weak.upgrade() {
                app.shell.invalidate_preferences();
                app.change(|cfg| cfg.personal.notifications_enabled = true);
                if app.config.borrow().personal.notifications_enabled {
                    enable.hide();
                }
            }
        });
        style(&enable, "bordered");
        enable.set_halign(gtk::Align::Start);
        root.pack_start(&enable, false, false, 0);
    }
    let body = gtk::TextView::new();
    body.set_wrap_mode(gtk::WrapMode::WordChar);
    let buffer = body.buffer().expect("text buffer");
    buffer.set_text(&item.body);
    let body_scroll = scroll(&body);
    body_scroll.set_min_content_height(90);
    field(&root, loc.t("entry_body"), &body_scroll, loc);
    accessible(&body, loc.t("entry_body"));
    let status = wrapped("", "holiday", loc);
    root.pack_start(&status, false, false, 0);
    let widget = scroll(&root);
    dialog.content_area().pack_start(&widget, true, true, 0);
    let date_mode = Rc::new(Cell::new(DateMode::Shamsi));
    let converted = date_mode.clone();
    let entry = date.clone();
    calendar.connect_changed(move |calendar| {
        let next = if calendar.active_id().as_deref() == Some("gregorian") {
            DateMode::Gregorian
        } else {
            DateMode::Shamsi
        };
        if let Ok(Some(day)) = search::parse_date(&entry.text(), converted.get()) {
            entry.set_text(&date_text(loc, day, next));
        }
        converted.set(next);
    });
    if id.is_none() {
        let field = repeat.clone();
        kind.connect_changed(move |combo| {
            if combo.active_id().as_deref() == Some("birthday")
                && field.active_id().as_deref() == Some("none")
            {
                field.set_active_id(Some("annual"));
            }
        });
    }

    let weak = Rc::downgrade(app);
    // Escape and the X button arrive as a response. Without this, GTK then closes the dialog anyway.
    dialog.connect_delete_event(|_, _| gtk::glib::Propagation::Stop);
    dialog.connect_response(move |dialog, response| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let dates = search::parse_date(&date.text(), date_mode.get())
            .ok()
            .flatten();
        let clock = personal::parse_time(&search::normalize(&time.text()));
        let values = Item {
            id: item.id.clone(),
            title: title.text().to_string(),
            body: buffer
                .text(&buffer.start_iter(), &buffer.end_iter(), true)
                .unwrap_or_default()
                .to_string(),
            day: dates.unwrap_or(item.day),
            kind: kind.active_id().unwrap_or_default().to_string(),
            repeat: repeat.active_id().unwrap_or_default().to_string(),
            notify: notify.is_active(),
            time: clock.unwrap_or(item.time),
        };
        if response == gtk::ResponseType::Accept {
            if dates.is_none() {
                status.set_text(loc.t("invalid_date"));
                date.grab_focus();
                return;
            }
            if clock.is_none() {
                status.set_text(loc.t("invalid_time"));
                time.grab_focus();
                return;
            }
            if values.title.trim().is_empty() || values.body.chars().count() > 10_000 {
                status.set_text(loc.t("entry_limits"));
                return;
            }
            let result = app.personal.borrow_mut().as_mut().unwrap().save(values);
            if let Err(error) = result {
                eprintln!("Roozlet: {error}");
                status.set_text(loc.t("personal_save_error"));
                return;
            }
            // GTK owns the top-level until destruction, and no widget is accessed afterward.
            unsafe {
                dialog.destroy();
            }
            app.personal_changed();
        } else if response != gtk::ResponseType::Reject
            && (values != item || dates.is_none() || clock.is_none())
        {
            status.set_text(loc.t("unsaved_entry"));
            discard.show();
        } else {
            // The response is finished and the draft controls can now be released.
            unsafe {
                dialog.destroy();
            }
        }
    });
    dialog.show_all();
}

fn field(root: &gtk::Box, name: &str, control: &impl IsA<gtk::Widget>, loc: Locale) {
    root.pack_start(&wrapped(name, "day-detail-title", loc), false, false, 0);
    accessible(control, name);
    root.pack_start(control, false, false, 0);
}

fn combo(ids: &[&str], keys: &[&str], selected: &str, loc: Locale) -> gtk::ComboBoxText {
    let control = gtk::ComboBoxText::new();
    for (id, key) in ids.iter().zip(keys) {
        control.append(Some(id), loc.t(key));
    }
    control.set_active_id(Some(selected));
    control
}

fn date_text(loc: Locale, day: NaiveDate, mode: DateMode) -> String {
    if mode == DateMode::Gregorian {
        loc.date(
            CalendarKind::Gregorian,
            (day.year(), day.month(), day.day()),
            true,
        )
    } else {
        let j = jalali(day).expect("supported date");
        loc.date(CalendarKind::Shamsi, (j.year, j.month, j.day), true)
    }
}
