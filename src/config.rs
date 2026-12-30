//! Existing schema-1 preferences, their folders, and starting at login.

use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Config {
    pub schema_version: u32,
    pub language: String,
    pub digits: String,
    pub timezone: String,
    pub appearance: Appearance,
    pub calendar: Calendar,
    pub events: Events,
    pub personal: Personal,
    pub window: Window,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Appearance {
    pub theme: String,
    pub style: String,
    pub season: String,
    pub accent_source: String,
    pub show_artwork: bool,
    pub artwork_intensity: f64,
    pub calendar_follow_viewed_month: bool,
    pub motion_effects: bool,
    pub accent_color: String,
    pub background_opacity: f64,
    pub widget_scale: f64,
    pub font_mode: String,
    pub custom_font_family: String,
    pub text_scale: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Calendar {
    pub prefer_numerical_dates: bool,
    pub show_gregorian_cell_numbers: bool,
    pub show_hijri_column: bool,
    pub show_gregorian_column: bool,
    pub show_next_public_holiday: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Events {
    pub visible_categories: Vec<String>,
    pub show_public_holidays: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Personal {
    pub notifications_enabled: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Window {
    pub monitor: String,
    pub position: Option<[i32; 2]>,
    pub locked: bool,
    pub always_on_top: bool,
    pub all_workspaces: bool,
    pub margin: i32,
}

pub const CATEGORIES: [&str; 4] = ["national", "cultural", "religious", "international"];
pub const SEASONS: [&str; 4] = ["spring", "summer", "autumn", "winter"];

impl Appearance {
    pub fn scenic(&self) -> bool {
        self.style == "seasonal" && self.show_artwork && self.artwork_intensity > 0.
    }
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            style: "seasonal".into(),
            season: "auto".into(),
            accent_source: "seasonal".into(),
            show_artwork: true,
            artwork_intensity: 0.65,
            calendar_follow_viewed_month: false,
            motion_effects: true,
            accent_color: "#5FE3AF".into(),
            background_opacity: 0.9,
            widget_scale: 1.0,
            font_mode: "vazirmatn".into(),
            custom_font_family: "Sans".into(),
            text_scale: 1.0,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            schema_version: 1,
            language: "fa".into(),
            digits: "persian".into(),
            timezone: "Asia/Tehran".into(),
            appearance: Appearance::default(),
            calendar: Calendar {
                prefer_numerical_dates: false,
                show_gregorian_cell_numbers: true,
                show_hijri_column: true,
                show_gregorian_column: true,
                show_next_public_holiday: true,
            },
            events: Events {
                visible_categories: CATEGORIES.map(String::from).to_vec(),
                show_public_holidays: true,
            },
            personal: Personal {
                notifications_enabled: false,
            },
            window: Window {
                monitor: "primary".into(),
                position: None,
                locked: false,
                always_on_top: false,
                all_workspaces: true,
                margin: 24,
            },
        }
    }
}

fn folder(variable: &str) -> Option<PathBuf> {
    env::var_os(variable)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

fn xdg(variable: &str, default: &str) -> PathBuf {
    let default = if cfg!(windows) {
        "AppData/Roaming"
    } else {
        default
    };
    folder(variable)
        .or_else(|| folder("APPDATA").filter(|_| cfg!(windows)))
        .unwrap_or_else(|| gtk::glib::home_dir().join(default))
}

pub fn config_home() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config")
}

pub fn data_home() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share")
}

impl Config {
    pub fn path() -> PathBuf {
        config_home().join("rooz/config.json")
    }

    pub fn load(path: &Path) -> Result<(Self, bool)> {
        let source = match fs::read(path) {
            Ok(source) => source,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok((Self::default(), false))
            }
            Err(error) => return Err(error.into()),
        };
        match serde_json::from_slice(&source)
            .map_err(Into::into)
            .and_then(Self::validate)
        {
            Ok(value) => Ok((value, false)),
            Err(_) => {
                let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
                fs::rename(
                    path,
                    path.with_file_name(format!("config.bad-{stamp}.json")),
                )
                .context("Could not back up the preferences")?;
                Ok((Self::default(), true))
            }
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let text = serde_json::to_string_pretty(self)? + "\n";
        atomic_write(path, text.as_bytes())
    }

    pub fn validate(raw: Value) -> Result<Self> {
        ensure!(raw.is_object(), "Configuration must be an object");
        if let Some(version) = raw.get("schema_version") {
            ensure!(
                matches!(version.as_u64(), Some(0 | 1)),
                "Unsupported configuration schema"
            );
        }

        let mut defaults = serde_json::to_value(Self::default())?;
        for (key, choices) in [
            ("language", &["fa", "en"][..]),
            ("digits", &["persian", "latin"][..]),
            ("timezone", &["Asia/Tehran", "system"][..]),
        ] {
            if let Some(value) = raw[key].as_str().filter(|v| choices.contains(v)) {
                defaults[key] = Value::from(value);
            }
        }
        for section in ["appearance", "calendar", "events", "personal", "window"] {
            for (key, value) in defaults[section].as_object_mut().unwrap() {
                let incoming = &raw[section][key.as_str()];
                if value.is_boolean() && incoming.is_boolean() {
                    *value = incoming.clone();
                } else if let Some(string) = incoming.as_str().filter(|_| value.is_string()) {
                    *value = Value::from(
                        string
                            .chars()
                            .filter(|c| *c != '\0')
                            .take(200)
                            .collect::<String>(),
                    );
                }
            }
        }
        let mut cfg: Self = serde_json::from_value(defaults)?;
        let appearance = &mut cfg.appearance;
        let source = &raw["appearance"];
        if raw.get("appearance").is_some() && source.get("style").is_none() {
            appearance.style = "classic".into();
            appearance.accent_source = "custom".into();
        }

        let original = Appearance::default();
        for (value, options, fallback) in [
            (
                &mut appearance.theme,
                &["dark", "light"][..],
                original.theme,
            ),
            (
                &mut appearance.style,
                &["classic", "seasonal"][..],
                original.style,
            ),
            (
                &mut appearance.season,
                &["auto", "spring", "summer", "autumn", "winter"][..],
                original.season,
            ),
            (
                &mut appearance.accent_source,
                &["seasonal", "custom"][..],
                original.accent_source,
            ),
            (
                &mut appearance.font_mode,
                &["vazirmatn", "system", "custom"][..],
                original.font_mode,
            ),
        ] {
            if !options.contains(&value.as_str()) {
                *value = fallback;
            }
        }
        if !valid_accent(&appearance.accent_color) {
            appearance.accent_color = original.accent_color;
        }
        for (field, value, lo, hi) in [
            (
                "background_opacity",
                &mut appearance.background_opacity,
                0.5,
                1.0,
            ),
            ("widget_scale", &mut appearance.widget_scale, 0.8, 1.6),
            ("text_scale", &mut appearance.text_scale, 0.85, 1.4),
            (
                "artwork_intensity",
                &mut appearance.artwork_intensity,
                0.0,
                1.0,
            ),
        ] {
            if let Some(number) = source[field].as_f64() {
                *value = number.clamp(lo, hi);
            }
        }
        cfg.window.position = serde_json::from_value::<[i32; 2]>(raw["window"]["position"].clone())
            .ok()
            .filter(|position| position.iter().all(|n| (-99_999..=99_999).contains(n)));
        if let Some(categories) = raw["events"]["visible_categories"].as_array() {
            cfg.events.visible_categories = categories
                .iter()
                .filter_map(Value::as_str)
                .filter(|value| CATEGORIES.contains(value))
                .map(String::from)
                .collect();
        }
        Ok(cfg)
    }
}

pub fn valid_accent(color: &str) -> bool {
    color.len() == 7
        && color.starts_with('#')
        && color.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
}

pub fn atomic_write(path: &Path, content: &[u8]) -> Result<()> {
    let parent = path.parent().context("File needs a parent directory")?;
    fs::create_dir_all(parent)?;
    let mut file = tempfile::Builder::new()
        .prefix(".rooz-")
        .tempfile_in(parent)?;
    file.write_all(content)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

pub fn autostart_path() -> PathBuf {
    config_home().join("autostart/rooz.desktop")
}

pub fn autostart_enabled(path: &Path) -> bool {
    fs::read_to_string(path).is_ok_and(|entry| {
        entry
            .lines()
            .any(|line| line == "Exec=/usr/bin/rooz --widget")
            && !entry.contains("Hidden=true")
            && !entry.contains("X-GNOME-Autostart-enabled=false")
    })
}

pub fn set_autostart(path: &Path, enabled: bool, installed: &Path) -> Result<()> {
    if enabled {
        ensure!(
            installed.is_file(),
            "Install Roozlet before enabling login startup."
        );
        atomic_write(
            path,
            concat!(
                "[Desktop Entry]\nType=Application\nName=Roozlet\nName[fa]=روزلت\n",
                "Exec=/usr/bin/rooz --widget\nTryExec=/usr/bin/rooz\nTerminal=false\n",
                "X-GNOME-Autostart-enabled=true\n"
            )
            .as_bytes(),
        )
    } else {
        match fs::remove_file(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            result => Ok(result?),
        }
    }
}

#[cfg(unix)]
const INSTALLED: &str = "/usr/bin/rooz";

/// Whether this copy can start at login.
pub fn installed() -> bool {
    #[cfg(unix)]
    return Path::new(INSTALLED).is_file();
    #[cfg(windows)]
    true
}

pub fn startup() -> bool {
    #[cfg(unix)]
    return autostart_enabled(&autostart_path());
    #[cfg(windows)]
    env::current_exe().is_ok_and(|program| crate::windows::startup_enabled(&program))
}

pub fn set_startup(enabled: bool) -> Result<()> {
    #[cfg(unix)]
    return set_autostart(&autostart_path(), enabled, Path::new(INSTALLED));
    #[cfg(windows)]
    crate::windows::set_startup(&env::current_exe()?, enabled)
}
