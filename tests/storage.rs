use chrono::{Duration, TimeZone, Utc};
use rooz::{
    calendar::gregorian,
    config::Config,
    events::Repository,
    locale::Locale,
    personal::{parse_time, Item, Status, Store},
    search::{matches, DateMode},
};
use rusqlite::Connection;
use serde_json::json;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

#[test]
fn legacy_preferences_migrate_without_losing_appearance_or_mixed_locale() {
    let raw = json!({
        "schema_version":0,"language":"en","digits":"persian","timezone":"system",
        "appearance":{"theme":"light","accent_color":"#bAfEd0","widget_scale":4,"text_scale":0.2},
        "calendar":{"prefer_numerical_dates":true,"show_hijri_column":false},
        "events":{"visible_categories":["national",12,["international"],"absent"]},
        "window":{"position":[-900,50],"locked":true}
    });
    let cfg = Config::validate(raw).unwrap();
    assert_eq!(
        (
            cfg.language.as_str(),
            cfg.digits.as_str(),
            cfg.timezone.as_str()
        ),
        ("en", "persian", "system")
    );
    let a = &cfg.appearance;
    assert_eq!(
        (a.style.as_str(), a.accent_source.as_str(), a.theme.as_str()),
        ("classic", "custom", "light")
    );
    assert_eq!(a.accent_color, "#bAfEd0");
    assert_eq!((a.widget_scale, a.text_scale), (1.6, 0.85));
    assert!(a.motion_effects && cfg.calendar.prefer_numerical_dates);
    assert!(!cfg.calendar.show_hijri_column);
    assert!(!cfg.personal.notifications_enabled);
    assert_eq!(cfg.events.visible_categories, ["national"]);
    assert_eq!(cfg.window.position, Some([-900, 50]));
    assert!(cfg.window.locked);
}

#[test]
fn configuration_writes_atomically_and_preserves_bad_input_in_backup() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("rooz/config.json");
    let (mut cfg, recovered) = Config::load(&path).unwrap();
    assert!(!recovered);
    assert_eq!(cfg.appearance.style, "seasonal");
    assert!(!cfg.personal.notifications_enabled);
    cfg.personal.notifications_enabled = true;
    cfg.save(&path).unwrap();
    assert!(
        Config::load(&path)
            .unwrap()
            .0
            .personal
            .notifications_enabled
    );
    #[cfg(unix)]
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );

    let malformed = "{ invalid }";
    fs::write(&path, malformed).unwrap();
    let (cfg, recovered) = Config::load(&path).unwrap();
    assert!(recovered);
    assert!(!cfg.personal.notifications_enabled);
    assert!(!path.exists());
    let backup = fs::read_dir(path.parent().unwrap())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert!(backup
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("config.bad-"));
    assert_eq!(fs::read_to_string(backup).unwrap(), malformed);
    assert!(Config::validate(json!({"schema_version":2})).is_err());
}

#[cfg(unix)]
#[test]
fn autostart_uses_the_same_opt_in_path_and_switches_off_cleanly() {
    use rooz::config::{autostart_enabled, set_autostart};
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("autostart/rooz.desktop");
    let executable = tmp.path().join("rooz");
    assert!(set_autostart(&path, true, &executable).is_err());
    assert!(!path.exists());
    fs::write(&executable, "").unwrap();
    set_autostart(&path, true, &executable).unwrap();
    assert!(autostart_enabled(&path));
    assert!(fs::read_to_string(&path)
        .unwrap()
        .contains("Exec=/usr/bin/rooz --widget"));
    set_autostart(&path, false, &executable).unwrap();
    set_autostart(&path, false, &executable).unwrap();
    assert!(!path.exists());
}

#[test]
fn schema_one_database_made_by_the_legacy_app_opens_and_keeps_occurrence_history() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("rooz");
    fs::create_dir(&dir).unwrap();
    let file = dir.join("personal.sqlite3");
    let old = Connection::open(&file).unwrap();
    old.execute_batch("
        CREATE TABLE items (
            id TEXT PRIMARY KEY, title TEXT NOT NULL, body TEXT NOT NULL,
            day TEXT NOT NULL, kind TEXT NOT NULL, repeat TEXT NOT NULL,
            notify INTEGER NOT NULL, time TEXT NOT NULL, deleted INTEGER NOT NULL DEFAULT 0);
        CREATE TABLE occurrences (
            item_id TEXT NOT NULL REFERENCES items(id) ON DELETE CASCADE,
            day TEXT NOT NULL, done INTEGER NOT NULL DEFAULT 0, delivered INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY(item_id, day));
        PRAGMA user_version=1;
        INSERT INTO items VALUES('existing-id','یادداشت','<b>literal</b>','2026-10-10','task','daily',1,'12:15',0);
        INSERT INTO occurrences VALUES('existing-id','2026-10-10',1,1);
        INSERT INTO items VALUES('deleted-id','Removed','','2026-10-11','note','none',0,'09:00',1);
    ").unwrap();
    drop(old);
    let mut store = Store::open(&file).unwrap();
    #[cfg(unix)]
    assert_eq!(
        fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
        0o700
    );
    #[cfg(unix)]
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );

    let entry = store.items().unwrap().remove(0);
    assert_eq!(
        (&*entry.id, &*entry.title, &*entry.body),
        ("existing-id", "یادداشت", "<b>literal</b>")
    );
    assert_eq!(
        store.state(&entry.id, entry.day).unwrap(),
        Status {
            done: true,
            delivered: true
        }
    );
    assert_eq!(
        store.on(entry.day.succ_opt().unwrap()).unwrap()[0].status,
        Status::default()
    );

    let mut text_edit = entry.clone();
    text_edit.title = "Edited".into();
    assert_eq!(store.save(text_edit.clone()).unwrap(), entry.id);
    assert!(store.state(&entry.id, entry.day).unwrap().delivered);
    text_edit.time = parse_time("13:45").unwrap();
    store.save(text_edit).unwrap();
    assert_eq!(
        store.state(&entry.id, entry.day).unwrap(),
        Status::default()
    );

    store.set_deleted(&entry.id, true).unwrap();
    assert!(store.items().unwrap().is_empty());
    store.set_deleted(&entry.id, false).unwrap();
    store.set_done(&entry.id, entry.day, true).unwrap();
    drop(store);
    let store = Store::open(&file).unwrap();
    assert_eq!(store.items().unwrap().len(), 1);
    assert!(store.state(&entry.id, entry.day).unwrap().done);
}

#[test]
fn corrupt_and_future_database_content_is_preserved() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("future.sqlite3");
    let future = Connection::open(&file).unwrap();
    future
        .execute_batch("PRAGMA user_version=50; CREATE TABLE untouched (id TEXT);")
        .unwrap();
    drop(future);
    let before = fs::read(&file).unwrap();
    assert!(Store::open(&file).is_err());
    assert_eq!(fs::read(&file).unwrap(), before);
    fs::write(&file, b"corrupt sqlite").unwrap();
    assert!(Store::open(&file).is_err());
    assert_eq!(fs::read(&file).unwrap(), b"corrupt sqlite");
}

#[test]
fn note_validation_rejects_bad_dates_and_body_and_updates_are_transactional() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("personal.sqlite3");
    let mut store = Store::open(&file).unwrap();
    let day = gregorian(1405, 7, 18).unwrap();
    let mut item = Item::new(day);
    assert!(store.save(item.clone()).is_err());
    item.title = "Private note".into();
    item.id = store.save(item.clone()).unwrap();
    let mut oversized = item.clone();
    oversized.body = "x".repeat(10_001);
    assert!(store.save(oversized).is_err());
    assert!(parse_time("2:30").is_none() && parse_time("24:00").is_none());
    assert!(store
        .set_done(&item.id, day.succ_opt().unwrap(), true)
        .is_err());
    assert_eq!(store.get(&item.id).unwrap(), Some(item.clone()));

    let second = Connection::open(&file).unwrap();
    second
        .execute_batch(
            "
        CREATE TRIGGER fail_save BEFORE UPDATE ON items
        BEGIN SELECT RAISE(ABORT, 'synthetic failure'); END;
    ",
        )
        .unwrap();
    store.set_done(&item.id, day, true).unwrap();
    let mut moved = item.clone();
    moved.day = day.succ_opt().unwrap();
    assert!(store.save(moved).is_err());
    assert!(store.state(&item.id, day).unwrap().done);
    assert_eq!(store.get(&item.id).unwrap(), Some(item));
}

#[test]
fn daily_weekly_and_shamsi_annual_recurrence_use_independent_occurrences() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = Store::open(&tmp.path().join("personal.sqlite3")).unwrap();
    let anchor = gregorian(1403, 12, 30).unwrap();
    let annual_nonleap = gregorian(1404, 12, 29).unwrap();
    let mut item = Item::new(anchor);
    item.title = "Birthday".into();
    item.kind = "birthday".into();
    item.repeat = "annual".into();
    let id = store.save(item.clone()).unwrap();
    assert!(store.on(anchor.pred_opt().unwrap()).unwrap().is_empty());
    assert!(item.occurs_on(annual_nonleap));
    store.set_done(&id, annual_nonleap, true).unwrap();
    assert!(store.on(annual_nonleap).unwrap()[0].status.done);
    let future = store.entries(annual_nonleap, false).unwrap()[0].day;
    assert_eq!(future, gregorian(1405, 12, 29).unwrap());
    assert_eq!(store.entries(annual_nonleap, true).unwrap()[0].day, anchor);

    for (repeat, interval) in [("daily", 1), ("weekly", 7)] {
        let mut entry = Item::new(anchor);
        entry.title = repeat.into();
        entry.repeat = repeat.into();
        let id = store.save(entry.clone()).unwrap();
        store.set_done(&id, anchor, true).unwrap();
        let next = anchor + Duration::days(interval);
        assert!(entry.occurs_on(next));
        assert_eq!(store.state(&id, next).unwrap(), Status::default());
        assert!(store
            .entries(anchor, false)
            .unwrap()
            .iter()
            .any(|entry| entry.item.id == id && entry.day == next));
    }

    let mut future_annual = item;
    future_annual.day = gregorian(1408, 2, 1).unwrap();
    let id = store.save(future_annual.clone()).unwrap();
    assert!(store
        .entries(anchor, false)
        .unwrap()
        .iter()
        .any(|entry| entry.item.id == id && entry.day == future_annual.day));
}

#[test]
fn reminder_due_window_is_bounded_and_delivery_uses_current_schedule() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = Store::open(&tmp.path().join("personal.sqlite3")).unwrap();
    let day = gregorian(1405, 7, 18).unwrap();
    let mut item = Item::new(day);
    item.title = "Reminder".into();
    item.notify = true;
    item.repeat = "daily".into();
    item.id = store.save(item.clone()).unwrap();
    let instant = Utc.with_ymd_and_hms(2026, 10, 10, 5, 30, 0).unwrap();
    assert!(store
        .due(instant - Duration::seconds(1), "Asia/Tehran")
        .unwrap()
        .is_empty());
    let first = store.due(instant, "Asia/Tehran").unwrap().remove(0);
    assert_eq!(first.day, day);
    assert!(store.eligible(&first).unwrap());
    assert_eq!(
        store
            .due(instant + Duration::hours(24), "Asia/Tehran")
            .unwrap()
            .len(),
        2
    );

    item.time = parse_time("10:00").unwrap();
    store.save(item.clone()).unwrap();
    assert!(!store.eligible(&first).unwrap());
    store.mark_delivered(&first).unwrap();
    assert!(!store.state(&item.id, day).unwrap().delivered);

    let now = instant + Duration::hours(1);
    let latest = store.due(now, "Asia/Tehran").unwrap().remove(0);
    store.mark_delivered(&latest).unwrap();
    assert!(store.due(now, "Asia/Tehran").unwrap().is_empty());
    assert_eq!(
        store.due(now + Duration::hours(25), "Asia/Tehran").unwrap()[0].day,
        day.succ_opt().unwrap()
    );
}

#[test]
fn private_search_uses_body_unicode_undo_and_visible_result_limit() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = Store::open(&tmp.path().join("notes.sqlite3")).unwrap();
    let day = gregorian(1405, 7, 18).unwrap();
    let mut item = Item::new(day);
    item.title = "Note".into();
    item.body = "متنِ كِتاب خیالی".into();
    let mut ids = vec![];
    for _ in 0..101 {
        ids.push(store.save(item.clone()).unwrap());
    }
    let repo = Repository::default();
    let loc = Locale {
        rtl: true,
        persian_digits: false,
    };
    let (results, total) = matches(
        "کتاب خیالی",
        DateMode::Auto,
        &repo,
        || store.items().unwrap(),
        loc,
        day,
    )
    .unwrap();
    assert_eq!((results.len(), total), (100, 101));
    store.set_deleted(&ids[0], true).unwrap();
    let (results, total) = matches(
        "کتاب",
        DateMode::Auto,
        &repo,
        || store.items().unwrap(),
        loc,
        day,
    )
    .unwrap();
    assert_eq!(total, 100);
    assert!(results
        .iter()
        .all(|result| result.item_id.as_deref() != Some(&ids[0])));
    store.set_deleted(&ids[0], false).unwrap();
    assert_eq!(
        matches(
            "کتاب",
            DateMode::Auto,
            &repo,
            || store.items().unwrap(),
            loc,
            day
        )
        .unwrap()
        .1,
        101
    );
}
