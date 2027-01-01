use crate::{
    calendar::jalali,
    config::Config,
    events::{Event, Repository},
};
use chrono::{Datelike, NaiveDate, Weekday};
use serde::Deserialize;
use std::{collections::HashMap, sync::LazyLock};

#[derive(Deserialize)]
struct Catalog {
    pairs: HashMap<String, [String; 2]>,
    jmonths: Names,
    gmonths: Names,
    hmonths: Names,
    weekdays: Names,
    short_week: Names,
}

#[derive(Deserialize)]
struct Names {
    fa: Vec<String>,
    en: Vec<String>,
}

impl Names {
    fn get(&self, rtl: bool) -> &[String] {
        if rtl {
            &self.fa
        } else {
            &self.en
        }
    }
}

static CATALOG: LazyLock<Catalog> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../data/strings.json")).expect("embedded translations")
});

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Locale {
    pub rtl: bool,
    pub persian_digits: bool,
}

impl From<&Config> for Locale {
    fn from(cfg: &Config) -> Self {
        Self {
            rtl: cfg.language == "fa",
            persian_digits: cfg.digits == "persian",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalendarKind {
    Shamsi,
    Gregorian,
    Hijri,
}

pub fn ascii_digit(c: char) -> char {
    match c {
        '۰'..='۹' => char::from_u32(u32::from(c) - u32::from('۰') + u32::from('0')).unwrap(),
        '٠'..='٩' => char::from_u32(u32::from(c) - u32::from('٠') + u32::from('0')).unwrap(),
        _ => c,
    }
}

impl Locale {
    pub fn t(self, key: &str) -> &'static str {
        CATALOG
            .pairs
            .get(key)
            .unwrap_or_else(|| panic!("Unknown translation key: {key}"))[usize::from(self.rtl)]
        .as_str()
    }

    pub fn number(self, value: impl ToString) -> String {
        value
            .to_string()
            .chars()
            .map(|c| {
                let c = ascii_digit(c);
                if self.persian_digits && c.is_ascii_digit() {
                    char::from_u32(u32::from(c) - u32::from('0') + u32::from('۰')).unwrap()
                } else {
                    c
                }
            })
            .collect()
    }

    pub fn months(self, kind: CalendarKind) -> &'static [String] {
        match kind {
            CalendarKind::Shamsi => CATALOG.jmonths.get(self.rtl),
            CalendarKind::Gregorian => CATALOG.gmonths.get(self.rtl),
            CalendarKind::Hijri => CATALOG.hmonths.get(self.rtl),
        }
    }

    pub fn weekday(self, weekday: Weekday, short: bool) -> &'static str {
        let names = if short {
            &CATALOG.short_week
        } else {
            &CATALOG.weekdays
        };
        &names.get(self.rtl)[weekday.num_days_from_monday() as usize]
    }

    pub fn event_title(self, event: &Event) -> String {
        if self.rtl {
            self.number(&event.title.fa)
        } else if let Some(title) = event.title.en.as_deref().filter(|title| !title.is_empty()) {
            self.number(title)
        } else {
            format!("{} · {}", self.number(&event.title.fa), self.t("fallback"))
        }
    }

    pub fn more(self, count: usize) -> String {
        let phrase = match (self.rtl, count) {
            (true, _) => "مناسبت دیگر",
            (false, 1) => "more event",
            _ => "more events",
        };
        format!("{} {phrase}", self.number(count))
    }

    pub fn remaining(self, count: i64) -> String {
        let phrase = match (self.rtl, count) {
            (true, _) => "روز تا تعطیلی رسمی",
            (false, 1) => "day to public holiday",
            _ => "days to public holiday",
        };
        format!("{} {phrase}", self.number(count))
    }

    pub fn date(
        self,
        kind: CalendarKind,
        (year, month, day): (i32, u32, u32),
        numerical: bool,
    ) -> String {
        if numerical {
            self.number(format!("{year}/{month}/{day}"))
        } else {
            self.number(format!(
                "{day} {} {year}",
                self.months(kind)[month as usize - 1]
            ))
        }
    }

    pub fn dates(self, day: NaiveDate, repo: &Repository, numerical: bool) -> [String; 3] {
        let solar = jalali(day);
        [
            solar
                .map(|j| self.date(CalendarKind::Shamsi, (j.year, j.month, j.day), numerical))
                .unwrap_or_else(|| self.t("invalid_date").into()),
            self.date(
                CalendarKind::Gregorian,
                (day.year(), day.month(), day.day()),
                numerical,
            ),
            repo.hijri(day)
                .map(|h| self.date(CalendarKind::Hijri, h, numerical))
                .unwrap_or_else(|| self.t("hijri_unavailable").into()),
        ]
    }
}
