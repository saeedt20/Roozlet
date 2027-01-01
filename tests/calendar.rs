use chrono::{Datelike, Duration, NaiveDate, TimeZone, Utc, Weekday};
use rooz::{
    calendar::{
        civil_day, gregorian, jalali, month_cells, month_length, month_page, resolve_wall,
        shift_month, MAX_YEAR, MIN_YEAR,
    },
    config::Config,
    events::Repository,
    locale::Locale,
    resources,
    search::{matches, normalize, parse_date, DateMode},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::HashSet, fs};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/official-1405-days.json")).unwrap()
}

fn load_repo() -> Repository {
    Repository::from_dirs(
        &resources::data().join("calendars"),
        tempfile::tempdir().unwrap().path(),
    )
}

#[test]
fn every_official_day_and_lunar_mapping_matches_the_independent_fixture() {
    let repo = load_repo();
    for record in fixture()["days"].as_array().unwrap() {
        let civil: NaiveDate = record["gregorian_date"].as_str().unwrap().parse().unwrap();
        let j = jalali(civil).unwrap();
        assert_eq!(j.to_string(), record["jalali_date"].as_str().unwrap());
        assert_eq!(gregorian(j.year, j.month, j.day), Some(civil));
        let (y, m, d) = repo.hijri(civil).unwrap();
        assert_eq!(
            format!("{y:04}-{m:02}-{d:02}"),
            record["hijri_date"].as_str().unwrap()
        );
    }
    let report = &repo.reports[0];
    assert_eq!(
        (report.days, report.events, report.holiday_dates),
        (365, 305, 26)
    );
    assert!(repo.errors.is_empty());
    assert!(repo.hijri(gregorian(1406, 1, 1).unwrap()).is_none());
}

#[test]
fn official_occasion_titles_are_spelled_and_spaced_correctly() {
    // The source PDF stores "لا" as "ال" and drops many spaces. A word with "ال" inside is
    // therefore a mistake (گالب for گلاب) until someone has read it and added it here.
    let reviewed = "ابوالفضل ابوالقاسم احوال ارتحال اردهال اشغال تعالی جمال جوادالائمه ذوالقدر \
        سال سالروز سالمندان ساله صالح صدرالمتألهین طالقانی عالی عبدالعظیم قالیشویان مالیات \
        نصیرالدین هلال پارالمپیک چهارمحال";
    let reviewed: HashSet<_> = reviewed.split_whitespace().collect();
    let repo = load_repo();
    for offset in 0..365 {
        let day = gregorian(1405, 1, 1).unwrap() + Duration::days(offset);
        for title in repo.events(day).iter().map(|event| &event.title.fa) {
            for word in title.split(|c: char| !c.is_alphabetic()) {
                let inside = word.chars().skip(1).collect::<String>().contains("ال");
                assert!(!inside || reviewed.contains(word), "{word} in {title}");
            }
            for mistake in [" ،", " :", "( ", " )", "  ", "هو ش", "هو ق", "ۀ"] {
                assert!(!title.contains(mistake), "{mistake:?} in {title}");
            }
            let letters: Vec<_> = title.chars().collect();
            for pair in letters.windows(2) {
                let joined = pair[0].is_alphabetic() && pair[1].is_ascii_digit()
                    || pair[0].is_ascii_digit() && pair[1].is_alphabetic();
                assert!(!joined, "{pair:?} in {title}");
            }
        }
    }
    let persian = Locale {
        rtl: true,
        persian_digits: true,
    };
    let title =
        |month, day| persian.event_title(&repo.events(gregorian(1405, month, day).unwrap())[0]);
    assert_eq!(title(10, 11), "آغاز سال ۲۰۲۷ میلادی");
    assert!(
        title(3, 2).contains("(۱۳۶۶ ه\u{200d}.ش و برابر با ۶ ذی\u{200c}الحجه ۱۴۰۷ ه\u{200d}.ق)")
    );
}

#[test]
fn browsable_days_round_trip_contiguously_and_all_leap_flags_match_the_source() {
    let leap_data: Value =
        serde_json::from_str(include_str!("fixtures/official-leap-years-1350-1450.json")).unwrap();
    let mut last = gregorian(MIN_YEAR, 1, 1).unwrap().pred_opt().unwrap();
    assert!(jalali(last).is_none());
    for expected in leap_data["years"].as_array().unwrap() {
        let year = expected["jalali_year"].as_i64().unwrap() as i32;
        assert_eq!(
            month_length(year, 12) == Some(30),
            expected["is_leap"].as_bool().unwrap()
        );
        for month in 1..=12 {
            for day in 1..=month_length(year, month).unwrap() {
                let civil = gregorian(year, month, day).unwrap();
                assert_eq!(civil, last + Duration::days(1));
                let solar = jalali(civil).unwrap();
                assert_eq!((solar.year, solar.month, solar.day), (year, month, day));
                last = civil;
            }
        }
    }
    assert!(jalali(last.succ_opt().unwrap()).is_none());
    assert!(gregorian(1405, 12, 30).is_none());
    assert!(gregorian(1405, 0, 1).is_none());
    assert!(gregorian(1405, 1, 0).is_none());
    assert!(shift_month(MIN_YEAR, 1, -1).is_none());
    assert!(shift_month(MAX_YEAR, 12, 1).is_none());
    assert_eq!(shift_month(1405, 12, 1), Some((1406, 1)));
}

#[test]
fn month_grid_is_saturday_first_with_five_and_six_rows() {
    let mut starts = HashSet::new();
    let mut rows = HashSet::new();
    for year in 1395..1415 {
        for month in 1..=12 {
            let cells = month_cells(year, month);
            starts.insert(cells[0].column);
            rows.insert(cells.last().unwrap().row + 1);
            for cell in cells {
                assert_eq!(
                    cell.column,
                    ((cell.date.weekday().num_days_from_sunday() + 1) % 7) as i32
                );
                assert_eq!(jalali(cell.date).unwrap().day, cell.day);
            }
        }
    }
    assert_eq!(starts.len(), 7);
    assert_eq!(rows, HashSet::from([5, 6]));
}

#[test]
fn month_page_fills_six_weeks_with_the_days_around_a_month() {
    for year in [1350, 1403, 1405, 1450] {
        for month in 1..=12 {
            let page = month_page(year, month);
            // Days outside the supported years stay empty.
            let edge = (year, month) == (1350, 1) || (year, month) == (1450, 12);
            assert!(page.len() == 42 || edge && page.len() > 28);
            for cell in month_cells(year, month) {
                assert!(page.contains(&cell));
            }
            for pair in page.windows(2) {
                assert_eq!(pair[1].date - pair[0].date, chrono::Duration::days(1));
                let places = [pair[0], pair[1]].map(|cell| cell.row * 7 + cell.column);
                assert_eq!(places[1], places[0] + 1);
            }
        }
    }
}

#[test]
fn statutory_holidays_are_distinct_from_fridays_and_respect_intact_coverage() {
    let repo = load_repo();
    let expected = [
        "1405-01-01",
        "1405-01-02",
        "1405-01-03",
        "1405-01-04",
        "1405-01-12",
        "1405-01-13",
        "1405-01-25",
        "1405-03-06",
        "1405-03-14",
        "1405-03-15",
        "1405-04-03",
        "1405-04-04",
        "1405-05-13",
        "1405-05-21",
        "1405-05-22",
        "1405-05-30",
        "1405-06-08",
        "1405-08-22",
        "1405-10-02",
        "1405-10-16",
        "1405-11-04",
        "1405-11-22",
        "1405-12-09",
        "1405-12-19",
        "1405-12-20",
        "1405-12-29",
    ];
    let actual: HashSet<String> = repo
        .event_index
        .iter()
        .filter(|(day, _)| repo.holiday(**day))
        .map(|(day, _)| jalali(*day).unwrap().to_string())
        .collect();
    assert_eq!(actual, expected.into_iter().map(String::from).collect());
    for events in repo.event_index.values() {
        if let Some(public) = events.iter().position(|e| !e.is_public_holiday) {
            assert!(events[public..]
                .iter()
                .all(|event| !event.is_public_holiday));
        }
    }
    let first = gregorian(1405, 1, 1).unwrap();
    let ordinary_friday = (0..365)
        .map(|i| first + Duration::days(i))
        .find(|day| day.weekday() == Weekday::Fri && repo.known(*day) && !repo.holiday(*day))
        .unwrap();
    assert!(!repo.holiday(ordinary_friday));
    assert_eq!(repo.next_holiday(first), Some((first, 0)));
    assert!(repo.next_holiday(first.pred_opt().unwrap()).is_none());
    let mut cfg = Config::default();
    cfg.events.show_public_holidays = false;
    assert!(repo
        .visible(first, &cfg.events)
        .all(|event| !event.is_public_holiday));
}

#[test]
fn corrupted_user_packages_do_not_hide_bundled_data_and_custom_claims_stay_untrusted() {
    let user = tempfile::tempdir().unwrap();
    let start = gregorian(1406, 1, 1).unwrap().to_string();
    let package = json!({
        "schema_version": 1, "solar_year": 1406, "data_version": "custom",
        "coverage": {"date_mapping": "partial", "official_occasions": "verified", "public_holidays": "verified"},
        "sources": [{"id":"custom","url":"https://example.org/source"}],
        "days": [{"gregorian_date":start,"jalali_date":"1406-01-01","hijri_date":"1448-10-01"}],
        "events": [{"id":"custom-event","gregorian_date":start,"title":{"fa":"آزمایش","en":"Example"},
            "is_public_holiday":true,"source_id":"custom","categories":["cultural"]}]
    });
    fs::write(user.path().join("1406.json"), package.to_string()).unwrap();
    let mut malformed = package.clone();
    malformed["events"][0]["title"] = json!({"en": []});
    fs::write(user.path().join("invalid.json"), malformed.to_string()).unwrap();
    let mut missing_translation = package.clone();
    missing_translation["events"][0]["title"]
        .as_object_mut()
        .unwrap()
        .remove("en");
    fs::write(
        user.path().join("invalid-translation.json"),
        missing_translation.to_string(),
    )
    .unwrap();
    let mut invalid_lunar_day = package.clone();
    invalid_lunar_day["days"][0]["hijri_date"] = json!("1448-10-99");
    fs::write(
        user.path().join("invalid-lunar-day.json"),
        invalid_lunar_day.to_string(),
    )
    .unwrap();
    let repo = Repository::from_dirs(&resources::data().join("calendars"), user.path());
    assert_eq!(repo.reports.len(), 2);
    assert_eq!(repo.errors.len(), 3);
    assert!(repo.reports[0].trusted);
    assert!(!repo.reports[1].trusted);
    let date = gregorian(1406, 1, 1).unwrap();
    assert_eq!(repo.events(date).len(), 1);
    assert!(!repo.known(date));
    assert!(repo.hijri(date).is_none());
    assert!(repo.next_holiday(date).is_none());
}

#[test]
fn bundled_calendar_checksum_is_enforced_and_artwork_matches_manifest() {
    let packaged = resources::data();
    let temporary = tempfile::tempdir().unwrap();
    fs::copy(
        packaged.join("calendars/manifest.json"),
        temporary.path().join("manifest.json"),
    )
    .unwrap();
    fs::write(temporary.path().join("1405.json"), "{}").unwrap();
    let repo = Repository::from_dirs(temporary.path(), &temporary.path().join("user"));
    assert!(repo.reports.is_empty());
    assert!(repo.errors[0].contains("checksum"));
    let scenes = packaged.join("themes/seasons");
    let manifest: Value =
        serde_json::from_slice(&fs::read(scenes.join("manifest.json")).unwrap()).unwrap();
    for scene in manifest["seasons"].as_object().unwrap().values() {
        let bytes = fs::read(scenes.join(scene["file"].as_str().unwrap())).unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(bytes)),
            scene["sha256"].as_str().unwrap()
        );
    }
}

#[test]
fn tehran_clock_and_dst_ambiguity_match_earliest_fold_and_forward_gap() {
    let earlier = Utc.with_ymd_and_hms(2026, 10, 10, 20, 29, 0).unwrap();
    assert_eq!(civil_day("Asia/Tehran", earlier).to_string(), "2026-10-10");
    assert_eq!(
        civil_day("Asia/Tehran", earlier + Duration::minutes(1)).to_string(),
        "2026-10-11"
    );
    let local = |date: &str| date.parse().unwrap();
    let zone = chrono_tz::America::New_York;
    assert_eq!(
        resolve_wall(&zone, local("2024-03-10T02:30:00"))
            .unwrap()
            .to_rfc3339(),
        "2024-03-10T07:30:00+00:00"
    );
    assert_eq!(
        resolve_wall(&zone, local("2024-11-03T01:30:00"))
            .unwrap()
            .to_rfc3339(),
        "2024-11-03T05:30:00+00:00"
    );
    let tehran = chrono_tz::Asia::Tehran;
    assert_eq!(
        resolve_wall(&tehran, local("2020-07-01T09:00:00"))
            .unwrap()
            .to_rfc3339(),
        "2020-07-01T04:30:00+00:00"
    );
}

#[test]
fn text_and_numerical_dates_honor_independent_language_and_digits() {
    let repo = load_repo();
    let day = gregorian(1405, 7, 18).unwrap();
    let latin_persian = Locale {
        rtl: true,
        persian_digits: false,
    };
    let persian_english = Locale {
        rtl: false,
        persian_digits: true,
    };
    assert_eq!(
        latin_persian.dates(day, &repo, true)[..2],
        ["1405/7/18", "2026/10/10"]
    );
    assert_eq!(persian_english.dates(day, &repo, false)[0], "۱۸ Mehr ۱۴۰۵");
    assert_eq!(persian_english.weekday(Weekday::Sat, true), "Sat");
    assert_eq!(persian_english.weekday(Weekday::Fri, true), "Fri");
    assert_eq!(latin_persian.weekday(Weekday::Sat, true), "شنبه");
    assert_eq!(latin_persian.weekday(Weekday::Fri, true), "جمعه");
    let missing = persian_english.dates(gregorian(1406, 1, 1).unwrap(), &repo, true);
    assert_eq!(missing[2], persian_english.t("hijri_unavailable"));
}

#[test]
fn search_accepts_three_digit_styles_and_bilingual_month_names_without_guessing_bad_dates() {
    let day = gregorian(1405, 7, 20).unwrap();
    for query in [
        "1405/7/20",
        "۱۴۰۵/۷/۲۰",
        "١٤٠٥.٧.٢٠",
        "۱۴۰۵\t/\u{00a0}۷ - ۲۰",
        "20 Mehr 1405",
        "۲۰ مهر ۱۴۰۵",
        "2026-10-12",
        "12 October 2026",
    ] {
        assert_eq!(
            parse_date(query, DateMode::Auto).unwrap(),
            Some(day),
            "{query}"
        );
    }
    for query in [
        "1405/12/30",
        "2026-02-30",
        "1405/7/300",
        "20 Unreal 1405",
        "1920-01-01",
    ] {
        assert!(parse_date(query, DateMode::Auto).is_err(), "{query}");
    }
    assert!(parse_date("1405/7/20", DateMode::Gregorian).is_err());
    assert!(parse_date("20 Mehr 1405", DateMode::Gregorian).is_err());
    assert_eq!(normalize(" كِتاب‌  ياس ۱۲۳ Straße "), "کتاب یاس 123 strasse");
    let repo = load_repo();
    let loc = Locale {
        rtl: false,
        persian_digits: false,
    };
    for query in ["نوروز", "nowruz"] {
        assert!(!matches(query, DateMode::Auto, &repo, Vec::new, loc, day)
            .unwrap()
            .0
            .is_empty());
    }
    assert!(matches("", DateMode::Auto, &repo, Vec::new, loc, day)
        .unwrap()
        .0
        .is_empty());
}
