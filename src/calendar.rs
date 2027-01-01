//! Solar Hijri civil dates within the verified leap-year range.

use chrono::{
    DateTime, Datelike, Duration, Local, LocalResult, NaiveDate, NaiveDateTime, TimeZone, Utc,
};
use chrono_tz::Asia::Tehran;
use serde::Deserialize;
use std::sync::LazyLock;

pub const MIN_YEAR: i32 = 1350;
pub const MAX_YEAR: i32 = 1450;

#[derive(Deserialize)]
struct LeapYear {
    jalali_year: i32,
    is_leap: bool,
}

#[derive(Deserialize)]
struct LeapYears {
    years: Vec<LeapYear>,
}

// Anchor: 1405-01-01 is March 21, 2026 in the final annual calendar.
// The Calendar Center's long-range table supplies leap flags, not Gregorian anchors.
static YEAR_STARTS: LazyLock<Vec<NaiveDate>> = LazyLock::new(|| {
    let facts: LeapYears = serde_json::from_str(include_str!(
        "../tests/fixtures/official-leap-years-1350-1450.json"
    ))
    .expect("embedded official leap-year records");
    let anchor = NaiveDate::from_ymd_opt(2026, 3, 21).unwrap();
    let mut start = anchor;
    for record in facts
        .years
        .iter()
        .take_while(|record| record.jalali_year < 1405)
    {
        start -= Duration::days(365 + i64::from(record.is_leap));
    }
    let mut starts = Vec::new();
    for (year, record) in (MIN_YEAR..=MAX_YEAR).zip(&facts.years) {
        assert_eq!(record.jalali_year, year);
        starts.push(start);
        start += Duration::days(365 + i64::from(record.is_leap));
    }
    assert_eq!(starts.len(), (MAX_YEAR - MIN_YEAR + 1) as usize);
    starts.push(start);
    starts
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SolarDate {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

impl std::fmt::Display for SolarDate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

pub fn month_length(year: i32, month: u32) -> Option<u32> {
    let index = year_index(year)?;
    match month {
        1..=6 => Some(31),
        7..=11 => Some(30),
        12 => Some(((YEAR_STARTS[index + 1] - YEAR_STARTS[index]).num_days() - 336) as u32),
        _ => None,
    }
}

fn year_index(year: i32) -> Option<usize> {
    (MIN_YEAR..=MAX_YEAR)
        .contains(&year)
        .then(|| (year - MIN_YEAR) as usize)
}

pub fn gregorian(year: i32, month: u32, day: u32) -> Option<NaiveDate> {
    let index = year_index(year)?;
    if day == 0 || day > month_length(year, month)? {
        return None;
    }
    let preceding = (month - 1).min(6) * 31 + month.saturating_sub(7) * 30;
    Some(YEAR_STARTS[index] + Duration::days(i64::from(preceding + day - 1)))
}

pub fn jalali(day: NaiveDate) -> Option<SolarDate> {
    let upper = YEAR_STARTS.partition_point(|start| *start <= day);
    if upper == 0 || upper == YEAR_STARTS.len() {
        return None;
    }
    let year = MIN_YEAR + upper as i32 - 1;
    let offset = (day - YEAR_STARTS[upper - 1]).num_days() as u32;
    let (month, day) = if offset < 186 {
        (offset / 31 + 1, offset % 31 + 1)
    } else {
        ((offset - 186) / 30 + 7, (offset - 186) % 30 + 1)
    };
    Some(SolarDate { year, month, day })
}

pub fn clamp_day(day: NaiveDate) -> NaiveDate {
    day.clamp(
        YEAR_STARTS[0],
        YEAR_STARTS[YEAR_STARTS.len() - 1].pred_opt().unwrap(),
    )
}

pub fn shift_month(year: i32, month: u32, delta: i32) -> Option<(i32, u32)> {
    year_index(year)?;
    if !(1..=12).contains(&month) {
        return None;
    }
    let index = (year * 12 + month as i32 - 1).checked_add(delta)?;
    let year = index.div_euclid(12);
    year_index(year)?;
    Some((year, index.rem_euclid(12) as u32 + 1))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub date: NaiveDate,
    pub day: u32,
    pub row: i32,
    /// Logical Saturday-first column. The view mirrors it for RTL.
    pub column: i32,
}

pub fn month_cells(year: i32, month: u32) -> Vec<Cell> {
    let Some(first) = gregorian(year, month, 1) else {
        return Vec::new();
    };
    let offset = (first.weekday().num_days_from_monday() + 2) % 7;
    (0..month_length(year, month).unwrap())
        .map(|i| Cell {
            date: first + Duration::days(i64::from(i)),
            day: i + 1,
            row: ((offset + i) / 7) as i32,
            column: ((offset + i) % 7) as i32,
        })
        .collect()
}

/// Six whole weeks around a month, so every month fills the same grid.
pub fn month_page(year: i32, month: u32) -> Vec<Cell> {
    let Some(first) = month_cells(year, month).first().copied() else {
        return Vec::new();
    };
    let start = first.date - Duration::days(i64::from(first.column));
    (0..42)
        .filter_map(|i| {
            let date = start + Duration::days(i64::from(i));
            Some(Cell {
                date,
                day: jalali(date)?.day,
                row: i / 7,
                column: i % 7,
            })
        })
        .collect()
}

pub fn civil_day(zone: &str, instant: DateTime<Utc>) -> NaiveDate {
    if zone == "system" {
        instant.with_timezone(&Local).date_naive()
    } else {
        instant.with_timezone(&Tehran).date_naive()
    }
}

pub fn wall_instant(zone: &str, time: NaiveDateTime) -> Option<DateTime<Utc>> {
    if zone == "system" {
        resolve_wall(&Local, time)
    } else {
        resolve_wall(&Tehran, time)
    }
}

pub fn resolve_wall<T: TimeZone>(zone: &T, time: NaiveDateTime) -> Option<DateTime<Utc>> {
    match zone.from_local_datetime(&time) {
        LocalResult::Single(date) => Some(date.to_utc()),
        LocalResult::Ambiguous(first, second) => Some(first.min(second).to_utc()),
        LocalResult::None => {
            // The pre-transition offset maps a skipped wall time forward through the gap.
            for minutes in 1..=24 * 60 {
                let earlier = time.checked_sub_signed(Duration::minutes(minutes))?;
                if let Some(date) = zone.from_local_datetime(&earlier).latest() {
                    return date.to_utc().checked_add_signed(Duration::minutes(minutes));
                }
            }
            None
        }
    }
}
