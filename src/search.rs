use crate::{
    calendar::{gregorian, jalali, MAX_YEAR, MIN_YEAR},
    events::Repository,
    locale::{ascii_digit, CalendarKind, Locale},
    personal::Item,
};
use anyhow::{bail, Context, Result};
use chrono::NaiveDate;
use regex_lite::Regex;
use std::sync::LazyLock;
use unicode_casefold::UnicodeCaseFold;
use unicode_normalization::{char::canonical_combining_class, UnicodeNormalization};

pub const LIMIT: usize = 100;

pub fn normalize(text: &str) -> String {
    let normalized: String = text
        .nfkc()
        .filter(|c| *c != 'ـ')
        .case_fold()
        .filter(|c| canonical_combining_class(*c) == 0)
        .map(|c| match c {
            'ي' | 'ى' => 'ی',
            'ك' => 'ک',
            '\u{200c}' | '\u{200d}' => ' ',
            _ => ascii_digit(c),
        })
        .collect();
    normalized.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateMode {
    Auto,
    Shamsi,
    Gregorian,
}

static NUMERICAL: LazyLock<Regex> = LazyLock::new(|| {
    // normalize() collapses all whitespace to ASCII spaces before matching.
    Regex::new(r"^([0-9]{4}) *[/.-] *([0-9]{1,2}) *[/.-] *([0-9]{1,2})$").unwrap()
});
static NAMED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([0-9]{1,2}) (.+) ([0-9]{4})$").unwrap());

pub fn parse_date(query: &str, mode: DateMode) -> Result<Option<NaiveDate>> {
    let text = normalize(query);
    let (year, month, day, kind) = if let Some(m) = NUMERICAL.captures(&text) {
        let year: i32 = m[1].parse()?;
        let kind = match mode {
            DateMode::Auto if (MIN_YEAR..=MAX_YEAR).contains(&year) => DateMode::Shamsi,
            DateMode::Auto => DateMode::Gregorian,
            _ => mode,
        };
        (year, m[2].parse()?, m[3].parse()?, kind)
    } else if let Some(m) = NAMED.captures(&text) {
        let (month, kind) = named_month(&m[2], mode).context("Unknown month")?;
        (m[3].parse()?, month, m[1].parse()?, kind)
    } else {
        if text.contains(['/', '.', '-'])
            && text
                .chars()
                .all(|c| c.is_ascii_digit() || "/ .-".contains(c))
        {
            bail!("Use year/month/day");
        }
        return Ok(None);
    };
    let date = if kind == DateMode::Shamsi {
        gregorian(year, month, day)
    } else {
        NaiveDate::from_ymd_opt(year, month, day)
    }
    .context("Invalid date")?;
    jalali(date).context("Date outside the supported range")?;
    Ok(Some(date))
}

fn named_month(name: &str, mode: DateMode) -> Option<(u32, DateMode)> {
    for (calendar, kind) in [
        (CalendarKind::Shamsi, DateMode::Shamsi),
        (CalendarKind::Gregorian, DateMode::Gregorian),
    ] {
        if mode != DateMode::Auto && mode != kind {
            continue;
        }
        for rtl in [false, true] {
            let locale = Locale {
                rtl,
                persian_digits: false,
            };
            if let Some(index) = locale
                .months(calendar)
                .iter()
                .position(|month| normalize(month) == name)
            {
                return Some((index as u32 + 1, kind));
            }
        }
    }
    None
}

#[derive(Debug)]
pub struct Match {
    pub day: NaiveDate,
    pub kind: &'static str,
    pub title: String,
    pub item_id: Option<String>,
}

pub fn matches(
    query: &str,
    mode: DateMode,
    repo: &Repository,
    personal: impl FnOnce() -> Vec<Item>,
    loc: Locale,
    today: NaiveDate,
) -> Result<(Vec<Match>, usize)> {
    let query = normalize(query);
    if query.is_empty() {
        return Ok((Vec::new(), 0));
    }
    if let Some(day) = parse_date(&query, mode)? {
        return Ok((
            vec![Match {
                day,
                kind: "date",
                title: loc.t("go_to_date").into(),
                item_id: None,
            }],
            1,
        ));
    }
    let words: Vec<_> = query.split_whitespace().collect();
    let contains_words = |text: &str| {
        let normalized = normalize(text);
        words.iter().all(|word| normalized.contains(word))
    };
    let mut results = Vec::new();
    for (day, events) in &repo.event_index {
        for event in events {
            let title = format!(
                "{} {}",
                event.title.fa,
                event.title.en.as_deref().unwrap_or_default()
            );
            if contains_words(&title) {
                results.push(Match {
                    day: *day,
                    kind: "occasion_result",
                    title: loc.event_title(event),
                    item_id: None,
                });
            }
        }
    }
    for item in personal() {
        if contains_words(&format!("{} {}", item.title, item.body)) {
            if let Some(day) = item.search_day(today) {
                results.push(Match {
                    day,
                    kind: "personal_result",
                    title: item.title,
                    item_id: Some(item.id),
                });
            }
        }
    }
    results.sort_by(|a, b| (a.day, a.kind, &a.title).cmp(&(b.day, b.kind, &b.title)));
    let total = results.len();
    results.truncate(LIMIT);
    Ok((results, total))
}
