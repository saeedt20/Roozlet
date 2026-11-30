//! Validate annual packages before exposing date mappings, events or coverage.

use crate::{
    calendar::{gregorian, jalali, month_length, MAX_YEAR, MIN_YEAR},
    config::{self, CATEGORIES},
    resources,
};
use anyhow::{ensure, Context, Result};
use chrono::{Duration, NaiveDate};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Status {
    Verified,
    Partial,
    Unavailable,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Coverage {
    date_mapping: Status,
    official_occasions: Status,
    public_holidays: Status,
}

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub year: i32,
    pub days: usize,
    pub events: usize,
    pub holiday_dates: usize,
    coverage: Coverage,
    pub data_version: String,
    pub trusted: bool,
}

#[derive(Deserialize)]
struct Package {
    schema_version: u32,
    solar_year: i32,
    data_version: String,
    coverage: Coverage,
    sources: Vec<Source>,
    days: Vec<Mapping>,
    events: Vec<Event>,
}

#[derive(Deserialize)]
struct Source {
    id: String,
    url: String,
}

#[derive(Deserialize)]
struct Mapping {
    #[serde(deserialize_with = "canonical_day")]
    gregorian_date: NaiveDate,
    jalali_date: String,
    hijri_date: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Event {
    id: String,
    #[serde(deserialize_with = "canonical_day")]
    pub gregorian_date: NaiveDate,
    pub title: Title,
    pub categories: Vec<String>,
    pub is_public_holiday: bool,
    source_id: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Title {
    pub fa: String,
    #[serde(deserialize_with = "nullable_title")]
    pub en: Option<String>,
}

fn nullable_title<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Option<String>, D::Error> {
    Option::<String>::deserialize(de)
}

fn canonical_day<'de, D: serde::Deserializer<'de>>(de: D) -> Result<NaiveDate, D::Error> {
    let text = String::deserialize(de)?;
    let date = text
        .parse::<NaiveDate>()
        .map_err(serde::de::Error::custom)?;
    if text != date.to_string() {
        return Err(serde::de::Error::custom("Noncanonical Gregorian date"));
    }
    Ok(date)
}

fn lunar_parts(text: &str) -> Option<(i32, u32, u32)> {
    let (year, month, day) = (text.get(..4)?, text.get(5..7)?, text.get(8..)?);
    if text.len() != 10
        || text.as_bytes()[4] != b'-'
        || text.as_bytes()[7] != b'-'
        || ![year, month, day]
            .iter()
            .all(|part| part.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let (year, month, day) = (year.parse().ok()?, month.parse().ok()?, day.parse().ok()?);
    ((1300..=1600).contains(&year) && (1..=12).contains(&month) && (1..=30).contains(&day))
        .then_some((year, month, day))
}

impl Package {
    fn parse(data: &[u8], trusted: bool) -> Result<(Self, Report)> {
        let package: Self = serde_json::from_slice(data)?;
        let year = package.solar_year;
        ensure!(package.schema_version == 1, "Unsupported data schema");
        ensure!((MIN_YEAR..=MAX_YEAR).contains(&year), "Invalid year");
        ensure!(!package.data_version.is_empty(), "Missing data version");

        let mut sources = HashSet::new();
        for source in &package.sources {
            ensure!(
                !source.id.is_empty()
                    && (source.url.starts_with("http://") || source.url.starts_with("https://")),
                "Invalid source metadata"
            );
            ensure!(sources.insert(source.id.as_str()), "Duplicate source ID");
        }
        ensure!(!sources.is_empty(), "Missing source metadata");

        let mut dates = HashSet::new();
        for mapping in &package.days {
            let solar = jalali(mapping.gregorian_date).context("Date outside supported range")?;
            ensure!(
                solar.year == year && solar.to_string() == mapping.jalali_date,
                "Date mapping mismatch"
            );
            ensure!(
                dates.insert(mapping.gregorian_date),
                "Duplicate date mapping"
            );
            if let Some(hijri) = mapping
                .hijri_date
                .as_deref()
                .filter(|value| !value.is_empty())
            {
                ensure!(lunar_parts(hijri).is_some(), "Invalid Hijri mapping");
            }
        }
        if package.coverage.date_mapping == Status::Verified {
            let days = 336 + month_length(year, 12).unwrap() as usize;
            ensure!(dates.len() == days, "Missing verified dates");
        }

        let mut ids = HashSet::new();
        let mut occurrences = HashSet::new();
        let mut holidays = HashSet::new();
        for event in &package.events {
            ensure!(
                !event.id.is_empty() && ids.insert(event.id.as_str()),
                "Invalid or duplicate event ID"
            );
            ensure!(
                dates.contains(&event.gregorian_date),
                "Event outside mapped year"
            );
            ensure!(
                sources.contains(event.source_id.as_str()),
                "Unknown event source"
            );
            ensure!(
                !event.title.fa.trim().is_empty()
                    && !event.title.fa.contains('\0')
                    && event
                        .title
                        .en
                        .as_ref()
                        .is_none_or(|title| !title.contains('\0')),
                "Missing Persian title"
            );
            ensure!(
                occurrences.insert((event.gregorian_date, event.title.fa.as_str())),
                "Duplicate occasion"
            );
            let categories: HashSet<_> = event.categories.iter().map(String::as_str).collect();
            ensure!(
                !categories.is_empty()
                    && categories.len() == event.categories.len()
                    && categories.iter().all(|value| CATEGORIES.contains(value)),
                "Invalid categories"
            );
            if event.is_public_holiday {
                holidays.insert(event.gregorian_date);
            }
        }
        let report = Report {
            year,
            days: dates.len(),
            events: ids.len(),
            holiday_dates: holidays.len(),
            coverage: package.coverage.clone(),
            data_version: package.data_version.clone(),
            trusted,
        };
        Ok((package, report))
    }
}

#[derive(Deserialize)]
struct Manifest {
    schema_version: u32,
    packages: Vec<ManifestEntry>,
}

#[derive(Deserialize)]
struct ManifestEntry {
    file: String,
    sha256: String,
    year: i32,
    data_version: String,
}

#[derive(Default)]
pub struct Repository {
    pub reports: Vec<Report>,
    pub errors: Vec<String>,
    pub event_index: BTreeMap<NaiveDate, Vec<Event>>,
    mappings: BTreeMap<NaiveDate, Option<(i32, u32, u32)>>,
}

impl Repository {
    pub fn load() -> Self {
        Self::from_dirs(
            &resources::data().join("calendars"),
            &config::data_home().join("rooz/calendars"),
        )
    }

    pub fn from_dirs(bundled: &Path, user: &Path) -> Self {
        let mut repo = Self::default();
        if let Err(error) = repo.load_bundled(bundled) {
            repo.errors.push(format!("Bundled manifest: {error}"));
        }

        let mut paths: Vec<PathBuf> = match fs::read_dir(user) {
            Ok(entries) => entries
                .filter_map(|result| match result {
                    Ok(entry) => Some(entry.path()),
                    Err(error) => {
                        repo.errors.push(format!("User calendars: {error}"));
                        None
                    }
                })
                .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
                .collect(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => {
                repo.errors.push(format!("User calendars: {error}"));
                Vec::new()
            }
        };
        paths.sort();
        for path in paths {
            match fs::read(&path)
                .map_err(Into::into)
                .and_then(|data| Package::parse(&data, false))
            {
                Ok((package, report)) if !repo.has_year(report.year) => {
                    repo.insert(package, report)
                }
                Ok(_) => (),
                Err(error) => repo.errors.push(format!(
                    "{}: {error}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                )),
            }
        }
        repo
    }

    fn load_bundled(&mut self, directory: &Path) -> Result<()> {
        let manifest: Manifest =
            serde_json::from_slice(&fs::read(directory.join("manifest.json"))?)?;
        ensure!(
            manifest.schema_version == 1 && !manifest.packages.is_empty(),
            "Unsupported or empty manifest"
        );
        for entry in manifest.packages {
            match self.read_bundled(directory, &entry) {
                Ok((package, report)) => self.insert(package, report),
                Err(error) => self.errors.push(format!("{}: {error}", entry.file)),
            }
        }
        Ok(())
    }

    fn read_bundled(&self, directory: &Path, entry: &ManifestEntry) -> Result<(Package, Report)> {
        let filename = Path::new(&entry.file);
        ensure!(
            filename
                .file_name()
                .is_some_and(|name| name == filename.as_os_str()),
            "Invalid package filename"
        );
        let bytes = fs::read(directory.join(filename))?;
        ensure!(
            format!("{:x}", Sha256::digest(&bytes)) == entry.sha256,
            "Bundled data checksum mismatch"
        );
        let (package, report) = Package::parse(&bytes, true)?;
        ensure!(
            report.year == entry.year && report.data_version == entry.data_version,
            "Manifest and dataset differ"
        );
        ensure!(!self.has_year(report.year), "Duplicate bundled year");
        Ok((package, report))
    }

    fn has_year(&self, year: i32) -> bool {
        self.reports.iter().any(|report| report.year == year)
    }

    fn insert(&mut self, package: Package, report: Report) {
        self.reports.push(report);
        for mapping in package.days {
            self.mappings.insert(
                mapping.gregorian_date,
                mapping.hijri_date.as_deref().and_then(lunar_parts),
            );
        }
        for event in package.events {
            self.event_index
                .entry(event.gregorian_date)
                .or_default()
                .push(event);
        }
        for events in self.event_index.values_mut() {
            events.sort_by_key(|event| !event.is_public_holiday);
        }
    }

    fn coverage(&self, day: NaiveDate) -> Option<&Coverage> {
        let solar = jalali(day)?;
        if !self.mappings.contains_key(&day) {
            return None;
        }
        self.reports
            .iter()
            .find(|r| r.year == solar.year && r.trusted)
            .map(|r| &r.coverage)
    }

    pub fn known(&self, day: NaiveDate) -> bool {
        self.coverage(day)
            .is_some_and(|coverage| coverage.official_occasions == Status::Verified)
    }

    pub fn hijri(&self, day: NaiveDate) -> Option<(i32, u32, u32)> {
        if self.coverage(day)?.date_mapping == Status::Verified {
            self.mappings.get(&day).copied().flatten()
        } else {
            None
        }
    }

    pub fn events(&self, day: NaiveDate) -> &[Event] {
        self.event_index
            .get(&day)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    pub fn visible<'a>(
        &'a self,
        day: NaiveDate,
        cfg: &'a config::Events,
    ) -> impl Iterator<Item = &'a Event> {
        self.events(day).iter().filter(|event| {
            (cfg.show_public_holidays || !event.is_public_holiday)
                && event
                    .categories
                    .iter()
                    .any(|c| cfg.visible_categories.contains(c))
        })
    }

    pub fn holiday(&self, day: NaiveDate) -> bool {
        self.events(day).iter().any(|event| event.is_public_holiday)
    }

    pub fn next_holiday(&self, day: NaiveDate) -> Option<(NaiveDate, i64)> {
        for offset in 0..370 {
            let candidate = day.checked_add_signed(Duration::days(offset))?;
            if self.coverage(candidate)?.public_holidays != Status::Verified {
                return None;
            }
            if self.holiday(candidate) {
                return Some((candidate, offset));
            }
        }
        None
    }

    pub fn verified_month(&self, year: i32, month: u32) -> bool {
        gregorian(year, month, 1).is_some_and(|day| self.known(day))
    }
}
