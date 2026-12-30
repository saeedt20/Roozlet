//! Private notes, legacy SQLite schema, and occurrence-aware reminder scheduling.

use crate::{
    calendar::{civil_day, gregorian, jalali, month_length, wall_instant, MAX_YEAR},
    config,
};
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, Duration, NaiveDate, NaiveTime, Utc};
use rusqlite::{params, Connection, OptionalExtension, Row, TransactionBehavior};
#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::{
    collections::HashMap,
    fs::{self, OpenOptions},
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub const KINDS: [&str; 4] = ["note", "birthday", "appointment", "task"];
pub const REPEATS: [&str; 4] = ["none", "daily", "weekly", "annual"];
const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS items (
        id TEXT PRIMARY KEY, title TEXT NOT NULL, body TEXT NOT NULL,
        day TEXT NOT NULL, kind TEXT NOT NULL, repeat TEXT NOT NULL,
        notify INTEGER NOT NULL, time TEXT NOT NULL, deleted INTEGER NOT NULL DEFAULT 0);
    CREATE TABLE IF NOT EXISTS occurrences (
        item_id TEXT NOT NULL REFERENCES items(id) ON DELETE CASCADE,
        day TEXT NOT NULL, done INTEGER NOT NULL DEFAULT 0, delivered INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY(item_id, day));
    CREATE INDEX IF NOT EXISTS occurrences_day ON occurrences(day);
    PRAGMA user_version = 1;
";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub body: String,
    pub day: NaiveDate,
    pub kind: String,
    pub repeat: String,
    pub notify: bool,
    pub time: NaiveTime,
}

impl Item {
    pub fn new(day: NaiveDate) -> Self {
        Self {
            id: String::new(),
            title: String::new(),
            body: String::new(),
            day,
            kind: "note".into(),
            repeat: "none".into(),
            notify: false,
            time: default_time(),
        }
    }

    fn validate(&mut self) -> Result<()> {
        ensure!(
            !self.title.trim().is_empty()
                && self.title.chars().count() <= 200
                && self.body.chars().count() <= 10_000
                && !self.title.contains('\0')
                && !self.body.contains('\0'),
            "Invalid title or note text"
        );
        self.title = self.title.trim().into();
        ensure!(jalali(self.day).is_some(), "Unsupported date");
        ensure!(
            KINDS.contains(&self.kind.as_str()) && REPEATS.contains(&self.repeat.as_str()),
            "Invalid type or recurrence"
        );
        ensure!(
            self.time == self.time_text().parse::<NaiveTime>()?,
            "Invalid reminder time"
        );
        Ok(())
    }

    pub fn time_text(&self) -> String {
        self.time.format("%H:%M").to_string()
    }

    pub fn same_schedule(&self, other: &Self) -> bool {
        self.day == other.day && self.time == other.time && self.repeat == other.repeat
    }

    pub fn occurs_on(&self, day: NaiveDate) -> bool {
        if day < self.day {
            return false;
        }
        match self.repeat.as_str() {
            "daily" => true,
            "weekly" => (day - self.day).num_days() % 7 == 0,
            "annual" => jalali(day).and_then(|solar| self.anniversary(solar.year)) == Some(day),
            _ => self.day == day,
        }
    }

    fn anniversary(&self, year: i32) -> Option<NaiveDate> {
        let anchor = jalali(self.day)?;
        if year < anchor.year {
            return None;
        }
        gregorian(
            year,
            anchor.month,
            anchor.day.min(month_length(year, anchor.month)?),
        )
    }

    pub fn first_on_or_after(&self, start: NaiveDate) -> Option<NaiveDate> {
        let first = start.max(self.day);
        let day = match self.repeat.as_str() {
            "daily" => first,
            "weekly" => first + Duration::days((self.day - first).num_days().rem_euclid(7)),
            "annual" => {
                let year = jalali(first)?.year;
                let day = self.anniversary(year)?;
                if day < first {
                    self.anniversary(year + 1)?
                } else {
                    day
                }
            }
            _ if self.day >= first => self.day,
            _ => return None,
        };
        jalali(day)?;
        Some(day)
    }

    pub fn search_day(&self, today: NaiveDate) -> Option<NaiveDate> {
        match self.repeat.as_str() {
            "annual" => self
                .first_on_or_after(today)
                .or_else(|| self.anniversary(MAX_YEAR)),
            "none" => Some(self.day),
            _ => self.first_on_or_after(today),
        }
    }
}

pub fn default_time() -> NaiveTime {
    NaiveTime::from_hms_opt(9, 0, 0).unwrap()
}

pub fn parse_time(value: &str) -> Option<NaiveTime> {
    let time: NaiveTime = value.parse().ok()?;
    (time.format("%H:%M").to_string() == value).then_some(time)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub done: bool,
    pub delivered: bool,
}

#[derive(Clone, Debug)]
pub struct Occurrence {
    pub item: Item,
    pub day: NaiveDate,
    pub status: Status,
}

pub struct Store(Connection);

impl Store {
    pub fn path() -> PathBuf {
        config::data_home().join("rooz/personal.sqlite3")
    }

    pub fn open(path: &Path) -> Result<Self> {
        let parent = path
            .parent()
            .context("Personal database needs a parent directory")?;
        fs::create_dir_all(parent)?;
        // On Windows the user's profile folder already keeps other users out.
        #[cfg(unix)]
        fs::set_permissions(parent, fs::Permissions::from_mode(0o700))?;
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        options.mode(0o600);
        match options.open(path) {
            Ok(_) => (),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(error) => return Err(error.into()),
        }
        #[cfg(unix)]
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        let mut connection = Connection::open(path)?;
        connection.busy_timeout(std::time::Duration::from_secs(3))?;
        connection.pragma_update(None, "foreign_keys", true)?;
        let version: i32 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
        ensure!(matches!(version, 0 | 1), "Unsupported personal-data schema");
        if version == 0 {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(SCHEMA)?;
            read_items(&tx, true)?;
            tx.commit()?;
        } else {
            read_items(&connection, true)?;
            connection.prepare("SELECT item_id, day, done, delivered FROM occurrences")?;
            connection
                .execute_batch("CREATE INDEX IF NOT EXISTS occurrences_day ON occurrences(day);")?;
        }
        Ok(Self(connection))
    }

    pub fn items(&self) -> Result<Vec<Item>> {
        read_items(&self.0, false)
    }

    pub fn get(&self, id: &str) -> Result<Option<Item>> {
        get(&self.0, id)
    }

    pub fn save(&mut self, mut item: Item) -> Result<String> {
        item.validate()?;
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if item.id.is_empty() {
            let count: u32 =
                tx.query_row("SELECT count(*) FROM items WHERE deleted=0", [], |row| {
                    row.get(0)
                })?;
            ensure!(count < 10_000, "Personal item limit reached");
            item.id = Uuid::new_v4().simple().to_string();
        } else {
            let old = get(&tx, &item.id)?.context("The original item is no longer available")?;
            if !item.same_schedule(&old) {
                tx.execute("DELETE FROM occurrences WHERE item_id=?", [&item.id])?;
            }
        }
        tx.execute(
            "INSERT INTO items(id,title,body,day,kind,repeat,notify,time)
                VALUES(?,?,?,?,?,?,?,?)
                ON CONFLICT(id) DO UPDATE SET title=excluded.title,body=excluded.body,day=excluded.day,
                kind=excluded.kind,repeat=excluded.repeat,notify=excluded.notify,time=excluded.time",
            params![item.id, item.title, item.body, item.day, item.kind, item.repeat, item.notify, item.time_text()],
        )?;
        tx.commit()?;
        Ok(item.id)
    }

    pub fn set_deleted(&self, id: &str, deleted: bool) -> Result<()> {
        ensure!(
            self.0.execute(
                "UPDATE items SET deleted=? WHERE id=?",
                params![deleted, id]
            )? == 1,
            "The original item is no longer available"
        );
        Ok(())
    }

    pub fn state(&self, id: &str, day: NaiveDate) -> Result<Status> {
        state(&self.0, id, day)
    }

    pub fn set_done(&mut self, id: &str, day: NaiveDate, value: bool) -> Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure!(
            get(&tx, id)?.is_some_and(|item| item.occurs_on(day)) && jalali(day).is_some(),
            "Invalid occurrence"
        );
        tx.execute(
            "INSERT INTO occurrences(item_id,day,done) VALUES(?,?,?)
            ON CONFLICT(item_id,day) DO UPDATE SET done=excluded.done",
            params![id, day, value],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn eligible(&self, occurrence: &Occurrence) -> Result<bool> {
        let previous = &occurrence.item;
        let Some(item) = self.get(&previous.id)? else {
            return Ok(false);
        };
        Ok(item.notify
            && item.same_schedule(previous)
            && item.occurs_on(occurrence.day)
            && self.state(&item.id, occurrence.day)? == Status::default())
    }

    pub fn mark_delivered(&mut self, occurrence: &Occurrence) -> Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let old = &occurrence.item;
        if get(&tx, &old.id)?.is_some_and(|current| current.notify && current.same_schedule(old)) {
            tx.execute(
                "INSERT INTO occurrences(item_id,day,delivered) VALUES(?,?,1)
                ON CONFLICT(item_id,day) DO UPDATE SET delivered=1",
                params![old.id, occurrence.day],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn on(&self, day: NaiveDate) -> Result<Vec<Occurrence>> {
        let mut stmt = self
            .0
            .prepare("SELECT item_id,done,delivered FROM occurrences WHERE day=?")?;
        let rows = stmt.query_map([day], |row| {
            Ok((row.get::<_, String>(0)?, read_status(row, 1)?))
        })?;
        let states = rows.collect::<Result<HashMap<_, _>, _>>()?;
        let result = self
            .items()?
            .into_iter()
            .filter(|item| item.occurs_on(day))
            .map(|item| {
                let status = states.get(&item.id).copied().unwrap_or_default();
                Occurrence { item, day, status }
            })
            .collect();
        Ok(result)
    }

    pub fn entries(&self, today: NaiveDate, all: bool) -> Result<Vec<Occurrence>> {
        let mut result = Vec::new();
        for item in self.items()? {
            let mut candidate = if all {
                Some(item.day)
            } else {
                item.first_on_or_after(today)
            };
            while let Some(day) = candidate {
                let status = self.state(&item.id, day)?;
                if all || !status.done {
                    result.push(Occurrence { item, day, status });
                    break;
                }
                candidate = day.succ_opt().and_then(|next| item.first_on_or_after(next));
            }
        }
        result.sort_by(|a, b| {
            (a.day, a.item.time, &a.item.title).cmp(&(b.day, b.item.time, &b.item.title))
        });
        Ok(result)
    }

    pub fn due(&self, now: DateTime<Utc>, zone: &str) -> Result<Vec<Occurrence>> {
        let cutoff = now - Duration::hours(24);
        let first = civil_day(zone, cutoff);
        let last = civil_day(zone, now);
        let mut result = Vec::new();
        for offset in 0..=(last - first).num_days() {
            let day = first + Duration::days(offset);
            if jalali(day).is_none() {
                continue;
            }
            result.extend(self.on(day)?.into_iter().filter(|entry| {
                entry.item.notify
                    && entry.status == Status::default()
                    && wall_instant(zone, day.and_time(entry.item.time))
                        .is_some_and(|instant| (cutoff..=now).contains(&instant))
            }));
        }
        result.sort_by_key(|entry| (entry.day, entry.item.time));
        Ok(result)
    }
}

fn read_items(connection: &Connection, all: bool) -> Result<Vec<Item>> {
    let mut stmt = connection.prepare(
        "SELECT id,title,body,day,kind,repeat,notify,time FROM items WHERE ? OR deleted=0 ORDER BY day,id"
    )?;
    let items = stmt
        .query_map([all], read_item)?
        .map(validate_row)
        .collect();
    items
}

fn get(connection: &Connection, id: &str) -> Result<Option<Item>> {
    let row = connection
        .query_row(
            "SELECT id,title,body,day,kind,repeat,notify,time FROM items WHERE id=? AND deleted=0",
            [id],
            read_item,
        )
        .optional()?;
    row.map(|item| validate_row(Ok(item))).transpose()
}

fn read_item(row: &Row<'_>) -> rusqlite::Result<(Item, i32, String)> {
    let item = Item {
        id: row.get(0)?,
        title: row.get(1)?,
        body: row.get(2)?,
        day: row.get(3)?,
        kind: row.get(4)?,
        repeat: row.get(5)?,
        notify: false,
        time: default_time(),
    };
    Ok((item, row.get(6)?, row.get(7)?))
}

fn validate_row(row: rusqlite::Result<(Item, i32, String)>) -> Result<Item> {
    let (mut item, notify, time) = row?;
    ensure!(matches!(notify, 0 | 1), "Invalid notification choice");
    item.notify = notify == 1;
    item.time = parse_time(&time).context("Invalid reminder time")?;
    item.validate()?;
    Ok(item)
}

fn read_status(row: &Row<'_>, column: usize) -> rusqlite::Result<Status> {
    Ok(Status {
        done: row.get(column)?,
        delivered: row.get(column + 1)?,
    })
}

fn state(connection: &Connection, id: &str, day: NaiveDate) -> Result<Status> {
    Ok(connection
        .query_row(
            "SELECT done,delivered FROM occurrences WHERE item_id=? AND day=?",
            params![id, day],
            |row| read_status(row, 0),
        )
        .optional()?
        .unwrap_or_default())
}
