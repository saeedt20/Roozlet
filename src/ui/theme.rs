use super::{density, px};
use crate::{
    calendar::{clamp_day, jalali},
    config::{Config, SEASONS},
    resources,
};
use chrono::NaiveDate;
use gtk::{cairo, gdk, gdk_pixbuf::Pixbuf, glib, pango, prelude::*};
use std::{
    borrow::Cow,
    cell::RefCell,
    collections::HashMap,
    ffi::{c_char, c_int, c_void, CString},
};

#[link(name = "fontconfig")]
extern "C" {
    fn FcConfigGetCurrent() -> *mut c_void;
    fn FcConfigAppFontAddFile(config: *mut c_void, file: *const c_char) -> c_int;
}

pub fn register_fonts() -> bool {
    let dir = resources::data().join("fonts/vazirmatn");
    let mut complete = true;
    for weight in ["Regular", "Medium", "SemiBold"] {
        let filename = dir.join(format!("Vazirmatn-{weight}.ttf"));
        let loaded = CString::new(filename.as_os_str().as_encoded_bytes()).is_ok_and(|name| {
            // Fontconfig keeps the registration in this process. The filename is NUL-terminated.
            unsafe {
                let config = FcConfigGetCurrent();
                !config.is_null() && FcConfigAppFontAddFile(config, name.as_ptr()) != 0
            }
        });
        complete &= loaded;
    }
    pangocairo::FontMap::default().changed();
    complete
}

pub fn font(cfg: &Config) -> String {
    let appearance = &cfg.appearance;
    let requested = match appearance.font_mode.as_str() {
        "vazirmatn" => "Vazirmatn",
        "custom" => appearance.custom_font_family.as_str(),
        _ => "Sans",
    };
    if requested == "Sans"
        || pangocairo::FontMap::default()
            .list_families()
            .iter()
            .any(|family| family.name().eq_ignore_ascii_case(requested))
    {
        requested.into()
    } else {
        "Sans".into()
    }
}

pub fn motion(cfg: &Config) -> bool {
    cfg.appearance.motion_effects
        && gtk::Settings::default().is_some_and(|settings| settings.is_gtk_enable_animations())
}

pub struct Palette {
    pub bg: &'static str,
    pub fg: &'static str,
    pub muted: &'static str,
    pub panel: &'static str,
    pub line: &'static str,
    pub holiday: &'static str,
    pub accent: String,
    pub accent_text: String,
    pub selected_fg: &'static str,
    pub season: &'static str,
}

pub fn rgb(color: &str) -> (f64, f64, f64) {
    let channel =
        |start| f64::from(u8::from_str_radix(&color[start..start + 2], 16).unwrap()) / 255.0;
    (channel(1), channel(3), channel(5))
}

fn luminance((r, g, b): (f64, f64, f64)) -> f64 {
    let linear = |x: f64| {
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

pub fn season(cfg: &Config, today: NaiveDate, viewed: Option<u32>) -> &'static str {
    let a = &cfg.appearance;
    if let Some(chosen) = SEASONS.iter().find(|season| **season == a.season) {
        return chosen;
    }
    let month = viewed
        .filter(|_| a.style == "seasonal" && a.calendar_follow_viewed_month)
        .unwrap_or_else(|| jalali(clamp_day(today)).unwrap().month);
    SEASONS[(month as usize - 1) / 3]
}

/// How strongly the accent colors the background of a selected item.
const TINT: f64 = 0.16;

fn tinted(surface: &str, accent: &str) -> (f64, f64, f64) {
    let (surface, accent) = (rgb(surface), rgb(accent));
    let blend = |surface: f64, accent: f64| surface + (accent - surface) * TINT;
    (
        blend(surface.0, accent.0),
        blend(surface.1, accent.1),
        blend(surface.2, accent.2),
    )
}

fn contrast(a: f64, b: f64) -> f64 {
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

pub fn palette(cfg: &Config, today: NaiveDate, viewed: Option<u32>) -> Palette {
    let a = &cfg.appearance;
    let season = season(cfg, today, viewed);
    let dark = a.theme == "dark";
    let seasonal = a.style == "seasonal";
    let (fg, muted, holiday) = if dark {
        ("#F1F4F7", "#B4BECA", "#FF9B92")
    } else {
        ("#1F2730", "#55606C", "#A23330")
    };
    // Each season tints the background, raised surface and lines, in that order.
    let index = SEASONS.iter().position(|name| *name == season).unwrap();
    let [bg, panel, line, seasonal_accent] = match (dark, seasonal) {
        (true, true) => [
            ["#1D1922", "#27222E", "#3B3445", "#E99ABB"],
            ["#171E1D", "#1F2827", "#303C3A", "#E6C45C"],
            ["#1F1A19", "#2A2322", "#403634", "#F2A15B"],
            ["#151C28", "#1D2635", "#2E3B4E", "#82C8F4"],
        ][index],
        (false, true) => [
            ["#F8F3F5", "#FFFFFF", "#E6DADF", "#A63B69"],
            ["#F4F5EE", "#FFFFFF", "#DDDFD2", "#805E0C"],
            ["#F8F3ED", "#FFFFFF", "#E6DBD0", "#A34D15"],
            ["#F1F5F9", "#FFFFFF", "#D8E0E8", "#216995"],
        ][index],
        (true, false) => ["#14252E", "#1B2F39", "#314550", "#5FE3AF"],
        (false, false) => ["#F4F6F5", "#FFFFFF", "#CDD8D7", "#5FE3AF"],
    };
    let accent = if seasonal && a.accent_source == "seasonal" {
        seasonal_accent.into()
    } else {
        a.accent_color.clone()
    };
    let (mut r, mut g, mut b) = rgb(&accent);
    let selected_fg = if luminance((r, g, b)) > 0.179 {
        "#000000"
    } else {
        "#FFFFFF"
    };
    // Accent text also sits on a light tint of the accent, over the surface closest to it.
    let background = luminance(tinted(if dark { panel } else { bg }, &accent));
    let mut accent_text = accent.clone();
    for _ in 0..40 {
        accent_text = format!(
            "#{:02X}{:02X}{:02X}",
            (r * 255.).round() as u8,
            (g * 255.).round() as u8,
            (b * 255.).round() as u8
        );
        let foreground = luminance(rgb(&accent_text));
        if contrast(background, foreground) >= 4.5 {
            break;
        }
        let adjust = |n| {
            if background > 0.5 {
                n * 0.85
            } else {
                n + (1. - n) * 0.15
            }
        };
        (r, g, b) = (adjust(r), adjust(g), adjust(b));
    }
    Palette {
        bg,
        fg,
        muted,
        panel,
        line,
        holiday,
        accent,
        accent_text,
        selected_fg,
        season,
    }
}

/// How round the day leaf is. Windows uses 8 for cards and 4 for controls.
pub const LEAF_CORNER: f64 = if cfg!(windows) { 8. } else { 16. };

pub fn apply(provider: &gtk::CssProvider, cfg: &Config, today: NaiveDate, viewed: Option<u32>) {
    let family = font(cfg).replace(['"', '\\', '\n', '\r'], "");
    let base = palette(cfg, today, None);
    let calendar = palette(cfg, today, viewed);
    let css = rules(".rooz", &base, &family, cfg)
        + &rules(".rooz.calendar-theme", &calendar, &family, cfg)
        + &if cfg!(windows) {
            windows_rules(".rooz", &base, cfg)
                + &windows_rules(".rooz.calendar-theme", &calendar, cfg)
        } else {
            String::new()
        }
        + &format!(
            r#"
window.rooz-card {{ background: transparent; }}
.rooz .card-control {{ padding: 0; min-height: 0; min-width: 0; }}
tooltip, tooltip.background {{ background: {panel}; border: 1px solid {line}; border-radius: 9px; }}
tooltip label {{ color: {fg}; font-family: "{family}"; text-shadow: none; }}
"#,
            panel = calendar.panel,
            line = calendar.line,
            fg = calendar.fg,
        );
    if let Err(error) = provider.load_from_data(scaled(&css, density()).as_bytes()) {
        eprintln!("Roozlet: {error}");
    }
    #[cfg(windows)]
    crate::windows::dress(crate::windows::Frame {
        dark: cfg.appearance.theme == "dark",
        colors: [calendar.bg, calendar.fg, calendar.line].map(Into::into),
    });
}

fn scaled(css: &str, density: f64) -> Cow<'_, str> {
    if density == 1. {
        return css.into();
    }
    let lengths = regex_lite::Regex::new(r"\b(\d+(?:\.\d+)?)px").expect("valid pattern");
    lengths.replace_all(css, |length: &regex_lite::Captures| {
        format!("{}px", length[1].parse::<f64>().unwrap() * density)
    })
}

fn rules(selector: &str, palette: &Palette, font: &str, cfg: &Config) -> String {
    let Palette {
        bg,
        fg,
        muted,
        panel,
        line,
        holiday,
        accent,
        accent_text,
        selected_fg,
        ..
    } = palette;
    let size = 13.0 * cfg.appearance.text_scale;
    let duration = if motion(cfg) { "140ms" } else { "0ms" };
    format!(
        r#"
{selector} {{ background: {bg}; color: {fg}; font-family: "{font}"; font-size: {size}px; }}
{selector} label {{ color: {fg}; text-shadow: none; }}
{selector} image {{ -gtk-icon-shadow: none; }}
{selector} .muted {{ color: {muted}; font-size: {small}px; }}
{selector} .heading {{ font-size: {heading}px; font-weight: 600; }}
{selector} decoration {{ background: {bg}; border: 1px solid {line}; margin: 0; box-shadow: none; }}
{selector} headerbar {{ background: {bg}; color: {fg}; border: none; box-shadow: none; }}
{selector} .sidebar {{ background: {bg}; border: none; padding: 8px; }}
{selector} .sidebar button {{ padding: 8px 10px; }}
{selector} .surface {{ background: {panel}; border: 1px solid {line}; border-radius: 12px; padding: 12px; }}

{selector} button {{ background-image: none; background-color: transparent; border: 1px solid transparent; box-shadow: none; text-shadow: none; border-radius: 9px; color: {fg}; padding: 5px 9px; transition: background-color {duration}; outline: 2px solid {accent_text}; outline-offset: -3px; -gtk-outline-radius: 8px; }}
{selector} button:hover {{ background-color: alpha({accent}, .14); }}
{selector} button:disabled, {selector} button:disabled label {{ color: alpha({muted}, .60); }}
{selector} button.selected {{ background-color: {accent}; color: {selected_fg}; outline-color: {selected_fg}; }}
{selector} button.selected label {{ color: {selected_fg}; }}
{selector} .sidebar button.selected {{ background-color: alpha({accent}, {TINT}); color: {accent_text}; outline-color: {accent_text}; }}
{selector} .sidebar button.selected label {{ color: {accent_text}; font-weight: 600; }}
{selector} .tabs button {{ background-color: transparent; border: none; border-bottom: 2px solid transparent; border-radius: 0; padding: 7px 1px; outline-offset: 2px; -gtk-outline-radius: 7px; }}
{selector} .tabs button label {{ color: {muted}; }}
{selector} .tabs button:hover label {{ color: {fg}; }}
{selector} .tabs button.selected {{ border-bottom-color: {accent_text}; outline-color: {accent_text}; }}
{selector} .tabs button.selected label {{ color: {accent_text}; }}

{selector} .row {{ min-height: 32px; }}
{selector} .row.detailed {{ padding: 2px 0; }}
{selector} button.quiet label {{ color: {muted}; }}
{selector} .choice {{ background: alpha({muted}, .11); border-radius: 10px; padding: 2px; }}
{selector} .choice button {{ padding: 2px 12px; border-radius: 8px; }}
{selector} .choice button label {{ color: {muted}; }}
{selector} .choice button:checked {{ background-color: alpha({accent}, .30); }}
{selector} .choice button:checked label {{ color: {fg}; }}
{selector} .tiles button {{ background-color: transparent; border: 2px solid transparent; border-radius: 13px; padding: 2px; outline-color: {fg}; outline-offset: -2px; -gtk-outline-radius: 13px; }}
{selector} .tiles button:hover {{ border-color: {line}; }}
{selector} .tiles button:checked {{ border-color: {accent_text}; }}
{selector} .tiles .over-scene {{ color: #FFFFFF; }}
{selector} .swatches button {{ border: 2px solid transparent; border-radius: 99px; padding: 2px; min-width: 20px; min-height: 20px; -gtk-outline-radius: 99px; }}
{selector} .swatches button:checked {{ background-color: transparent; border-color: {fg}; }}

{selector} .month-title {{ padding: 2px 8px; }}
{selector} .month-title label {{ font-size: {month}px; font-weight: 600; }}
{selector} .step {{ padding: 5px 7px; }}
{selector} .weekday {{ color: {muted}; font-size: {small}px; }}
{selector} .day {{ min-width: 28px; min-height: 40px; padding: 2px; border-radius: 11px; }}
{selector} .day .day-number {{ font-size: {day}px; font-weight: 600; }}
{selector} .day .marker {{ font-size: {small}px; color: {muted}; }}
{selector} .marks {{ min-height: 6px; margin-top: 2px; }}
{selector} .mark {{ min-width: 5px; min-height: 5px; border-radius: 99px; background: {accent_text}; }}
{selector} .mark.note {{ min-width: 3px; min-height: 3px; background: none; border: 1px solid {accent_text}; box-shadow: inset 0 0 0 1px alpha({accent_text}, .45); }}
{selector} .mark.off {{ min-width: 7px; min-height: 7px; border-radius: 3px; background: alpha({holiday}, .30); border: 1px solid {holiday}; }}
{selector} .day.public-holiday {{ background-color: alpha({holiday}, .11); }}
{selector} .day.public-holiday:hover {{ background-color: alpha({holiday}, .20); }}
{selector} .today {{ border: 2px solid {accent_text}; }}
{selector} .holiday, {selector} .friday, {selector} .day .holiday {{ color: {holiday}; }}
{selector} .outside label, {selector} .outside .marker {{ color: alpha({muted}, .55); font-weight: 400; }}
{selector} .outside .holiday, {selector} .outside .friday {{ color: alpha({holiday}, .55); }}
{selector} .outside.public-holiday {{ background-color: transparent; }}
{selector} .outside .mark {{ background: alpha({muted}, .45); }}
{selector} .day.selected, {selector} .day.selected:hover {{ background-color: {accent}; border-color: {accent}; }}
{selector} .day.selected label {{ color: {selected_fg}; }}
{selector} .day.selected .mark {{ background: {selected_fg}; }}
{selector} .day.selected .mark.note {{ background: none; border-color: {selected_fg}; box-shadow: none; }}
{selector} .accent {{ color: {accent_text}; }}

{selector} .leaf {{ border: 1px solid {line}; border-radius: {corner}px; }}
{selector} .leaf-body, {selector} .leaf scrollbar {{ background: {panel}; border-radius: 0 0 {body_corner}px {body_corner}px; }}
{selector} .leaf-body {{ padding: 14px; }}
{selector} .leaf-day {{ margin: -4px 0 -18px; font-size: {numeral}px; font-weight: 600; color: {accent_text}; }}
{selector} .leaf-date {{ font-size: {title}px; font-weight: 600; }}
{selector} .scenic label {{ color: #FFFFFF; }}
{selector} button.over-scene {{ color: #FFFFFF; background-color: alpha(#101A28, .45); outline-color: #FFFFFF; }}
{selector} button.over-scene:hover {{ background-color: alpha(#101A28, .75); }}
{selector} .entry {{ background: alpha({muted}, .08); border-radius: 10px; padding: 9px; }}
{selector} .surface .entry-date {{ font-size: {day}px; font-weight: 600; }}

{selector} entry, {selector} spinbutton, {selector} combobox button, {selector} button.bordered {{ background-image: none; background-color: alpha({muted},.08); color: {fg}; border-color: {line}; box-shadow: none; }}
{selector} entry {{ border-radius: 9px; min-height: 30px; }}
{selector} entry:focus, {selector} spinbutton:focus {{ border-color: {accent_text}; }}
{selector} button.bordered:hover, {selector} combobox button:hover {{ background-color: alpha({accent}, .14); }}
{selector} scale {{ min-width: 100px; padding: 0; }}
{selector} scale trough {{ background: {line}; border: none; border-radius: 9px; min-height: 5px; }}
{selector} scale highlight {{ background: {accent}; border: none; border-radius: 9px; }}
{selector} scale slider {{ background: {accent}; border: none; box-shadow: none; }}
{selector} scale value {{ color: {muted}; min-width: 34px; margin: 0 8px; font-feature-settings: initial; }}
{selector} switch {{ background-color: {line}; background-image: none; border: none; border-radius: 99px; box-shadow: none; min-width: 42px; min-height: 22px; font-size: 1px; color: transparent; outline: 2px solid {accent_text}; outline-offset: 2px; -gtk-outline-radius: 99px; }}
{selector} switch:checked {{ background-color: {accent}; }}
{selector} switch slider {{ background-color: {fg}; background-image: none; border: 3px solid {line}; border-radius: 99px; box-shadow: none; min-width: 16px; min-height: 16px; margin: 0; }}
{selector} switch:checked slider {{ background-color: {selected_fg}; border-color: {accent}; }}
{selector} .dialog-action-area button, {selector} .dialog-action-box button {{ background-color: alpha({muted}, .08); border-color: {line}; margin: 8px 4px; }}
{selector} .dialog-action-area button.suggested-action, {selector} .dialog-action-box button.suggested-action {{ background-color: {accent}; border-color: {accent}; color: {selected_fg}; }}
{selector} button.suggested-action label {{ color: {selected_fg}; }}
{selector} check {{ background-color: alpha({muted}, .10); background-image: none; border: 1px solid {muted}; border-radius: 5px; box-shadow: none; min-width: 16px; min-height: 16px; -gtk-icon-source: none; }}
{selector} checkbutton check:dir(ltr) {{ margin: 0 7px 0 0; }}
{selector} checkbutton check:dir(rtl) {{ margin: 0 0 0 7px; }}
{selector} check:checked {{ background-color: {accent}; border-color: {accent}; color: {selected_fg}; -gtk-icon-source: -gtk-icontheme("object-select-symbolic"); }}
{selector} textview, {selector} textview text {{ background: {panel}; color: {fg}; }}
{selector} separator {{ background: {line}; min-height: 1px; }}
{selector} scrollbar, {selector} scrollbar trough {{ background: transparent; border: none; box-shadow: none; }}
{selector} scrollbar slider {{ background: alpha({muted}, .32); background-clip: padding-box; border: 3px solid transparent; border-radius: 9px; min-width: 4px; min-height: 36px; }}
{selector} scrollbar slider:hover {{ background-color: alpha({muted}, .60); }}
{selector} popover, popover{selector} {{ background: {panel}; border: 1px solid {line}; border-radius: 12px; }}
{selector} menu, menu{selector} {{ background: {panel}; color: {fg}; }}
{selector} menuitem:hover {{ background: alpha({accent},.15); }}
{selector} .day-detail-title {{ font-weight: 600; }}
"#,
        small = size * 0.87,
        corner = LEAF_CORNER,
        body_corner = LEAF_CORNER - 1.,
        title = size * 1.15,
        heading = size * 1.5,
        month = size * 1.75,
        day = size * 1.45,
        numeral = size * 5.2
    )
}

/// The shapes of Windows 11 controls, in the colors of the season.
fn windows_rules(selector: &str, palette: &Palette, cfg: &Config) -> String {
    let Palette {
        bg,
        fg,
        muted,
        panel,
        line,
        accent,
        accent_text,
        selected_fg,
        ..
    } = palette;
    let duration = if motion(cfg) { "120ms" } else { "0ms" };
    let pill = format!("background-image: image({accent_text}); background-repeat: no-repeat");
    format!(
        r#"
{selector} button {{ border-radius: 4px; -gtk-outline-radius: 3px; }}
{selector} .surface, {selector} .entry {{ border-radius: 8px; }}
{selector} .day {{ border-radius: 6px; -gtk-outline-radius: 5px; }}
{selector} button.bordered, {selector} combobox button, {selector} .dialog-action-area button, {selector} .dialog-action-box button {{ background-color: alpha({fg}, .06); border: 1px solid alpha({fg}, .09); border-bottom-color: alpha({fg}, .16); }}
{selector} button.bordered:hover, {selector} combobox button:hover, {selector} .dialog-action-area button:hover, {selector} .dialog-action-box button:hover {{ background-color: alpha({fg}, .10); }}
{selector} button.bordered:active, {selector} combobox button:active {{ background-color: alpha({fg}, .035); }}
{selector} .dialog-action-area button.suggested-action, {selector} .dialog-action-box button.suggested-action {{ background-color: {accent}; border-color: {accent}; }}
{selector} .dialog-action-area button.suggested-action:hover, {selector} .dialog-action-box button.suggested-action:hover {{ background-color: alpha({accent}, .88); }}

{selector} .sidebar button:hover {{ background-color: alpha({fg}, .05); }}
{selector} .sidebar button.selected {{ {pill}; background-size: 3px 16px; background-position: 0 50%; background-color: alpha({fg}, .07); color: {fg}; outline-color: {accent_text}; }}
{selector} .sidebar button.selected:dir(rtl) {{ background-position: 100% 50%; }}
{selector} .sidebar button.selected label {{ color: {fg}; }}
{selector} .tabs button, {selector} .tabs button:hover {{ background-color: transparent; }}
{selector} .tabs button.selected {{ {pill}; background-size: 20px 3px; background-position: 50% 100%; border-color: transparent; }}
{selector} .tabs button.selected label {{ color: {fg}; font-weight: 600; }}
{selector} .choice {{ background: alpha({fg}, .05); border-radius: 4px; padding: 0; }}
{selector} .choice button {{ border-radius: 4px; padding: 4px 13px; }}
{selector} .choice button:hover {{ background-color: alpha({fg}, .05); }}
{selector} .choice button:checked {{ {pill}; background-size: 16px 3px; background-position: 50% 100%; background-color: alpha({fg}, .08); border: 1px solid alpha({fg}, .09); }}
{selector} .tiles button {{ border-radius: 8px; -gtk-outline-radius: 8px; }}

{selector} switch {{ background-color: alpha({fg}, .05); border: 1px solid {muted}; min-width: 40px; min-height: 18px; transition: background-color {duration}; }}
{selector} switch:hover {{ background-color: alpha({fg}, .10); }}
{selector} switch slider {{ background-color: {muted}; border: none; min-width: 12px; min-height: 12px; margin: 3px 4px; transition: min-width {duration}, min-height {duration}, margin {duration}; }}
{selector} switch:hover slider {{ min-width: 14px; min-height: 14px; margin: 2px 3px; }}
{selector} switch:checked {{ background-color: {accent}; border-color: {accent}; }}
{selector} switch:checked:hover {{ background-color: alpha({accent}, .88); }}
{selector} switch:checked slider {{ background-color: {selected_fg}; }}
{selector} switch:disabled {{ border-color: alpha({muted}, .4); }}
{selector} scale trough {{ background: alpha({muted}, .55); min-height: 4px; }}
{selector} scale slider {{ background: {accent}; border: 5px solid {panel}; border-radius: 99px; box-shadow: 0 0 0 1px {line}; min-width: 10px; min-height: 10px; margin: -8px; transition: border-width {duration}, min-width {duration}, min-height {duration}; }}
{selector} scale slider:hover {{ border-width: 4px; min-width: 12px; min-height: 12px; }}
{selector} check {{ border-radius: 4px; }}

{selector} entry, {selector} spinbutton {{ border-radius: 4px; background-color: alpha({fg}, .05); border: 1px solid alpha({fg}, .09); border-bottom-color: {muted}; }}
{selector} entry:focus, {selector} spinbutton:focus {{ background-color: {bg}; border-color: alpha({fg}, .09); border-bottom-color: {accent_text}; box-shadow: inset 0 -1px {accent_text}; }}
{selector} textview, {selector} textview text {{ border-radius: 4px; }}
{selector} popover, popover{selector}, {selector} menu, menu{selector} {{ border: 1px solid {line}; border-radius: 8px; }}
{selector} menu, menu{selector} {{ padding: 4px; }}
{selector} menuitem {{ border-radius: 4px; padding: 6px 10px; }}
{selector} menuitem:hover {{ background: alpha({fg}, .07); }}
"#
    )
}

/// Stronger artwork needs a stronger veil to keep the text over it readable.
pub fn veil(alpha: f64, strength: f64) -> f64 {
    alpha + (1. - alpha) * (strength - 0.65).max(0.)
}

#[derive(Default)]
pub struct Artwork(RefCell<HashMap<&'static str, Option<Pixbuf>>>);

impl Artwork {
    pub fn get(&self, season: &'static str) -> Option<Pixbuf> {
        self.0
            .borrow_mut()
            .entry(season)
            .or_insert_with(|| {
                let path = resources::data()
                    .join("themes/seasons")
                    .join(season)
                    .join("landscape.jpg");
                Pixbuf::from_file_at_scale(path, 1100, 720, true).ok()
            })
            .clone()
    }

    /// Dark backing keeps the white text in the top `head` readable over a bright landscape
    /// at any intensity. The landscape gets clearer below the text.
    pub fn scene(
        &self,
        cr: &cairo::Context,
        season: &'static str,
        (width, height): (f64, f64),
        head: f64,
        strength: f64,
    ) {
        source(cr, "#101A28", 1.);
        let _ = cr.paint();
        self.paint(cr, season, width, height, strength);
        let shade = cairo::LinearGradient::new(0., 0., 0., head * 1.6);
        let (r, g, b) = rgb("#101A28");
        for (stop, alpha) in [(0., 0.34), (0.6, 0.46), (1., 0.10)] {
            shade.add_color_stop_rgba(stop, r, g, b, veil(alpha, strength));
        }
        let _ = cr.set_source(&shade);
        let _ = cr.paint();
    }

    pub fn paint(
        &self,
        cr: &cairo::Context,
        season: &'static str,
        width: f64,
        height: f64,
        strength: f64,
    ) {
        if let Some(image) = self.get(season) {
            let factor = (width / f64::from(image.width())).max(height / f64::from(image.height()));
            let _ = cr.save();
            cr.translate(
                (width - f64::from(image.width()) * factor) / 2.,
                (height - f64::from(image.height()) * factor) / 2.,
            );
            cr.scale(factor, factor);
            cr.set_source_pixbuf(&image, 0., 0.);
            let _ = cr.paint_with_alpha(strength);
            let _ = cr.restore();
        }
    }
}

pub fn rounded(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, radius: f64) {
    let half_pi = std::f64::consts::FRAC_PI_2;
    cr.new_sub_path();
    for (cx, cy, turn) in [
        (x + w - radius, y + radius, -1.),
        (x + w - radius, y + h - radius, 0.),
        (x + radius, y + h - radius, 1.),
        (x + radius, y + radius, 2.),
    ] {
        cr.arc(cx, cy, radius, turn * half_pi, (turn + 1.) * half_pi);
    }
    cr.close_path();
}

pub fn source(cr: &cairo::Context, color: &str, alpha: f64) {
    let (r, g, b) = rgb(color);
    cr.set_source_rgba(r, g, b, alpha);
}

pub fn cairo_text(
    cr: &cairo::Context,
    value: &str,
    font: &str,
    size: f64,
    weight: pango::Weight,
    alignment: pango::Alignment,
    width: f64,
) {
    let layout = pangocairo::functions::create_layout(cr);
    let mut description = pango::FontDescription::new();
    description.set_family(font);
    description.set_absolute_size(size * f64::from(pango::SCALE));
    description.set_weight(weight);
    layout.set_font_description(Some(&description));
    layout.set_text(value);
    layout.set_auto_dir(alignment == pango::Alignment::Center);
    layout.set_alignment(alignment);
    layout.set_width((width * f64::from(pango::SCALE)).round() as i32);
    layout.set_ellipsize(pango::EllipsizeMode::End);
    pangocairo::functions::show_layout(cr, &layout);
}

/// The effect for a stack, or none when motion is off.
pub fn effect(cfg: &Config, effect: gtk::StackTransitionType) -> gtk::StackTransitionType {
    if motion(cfg) {
        effect
    } else {
        gtk::StackTransitionType::None
    }
}

pub fn icon(name: &str) -> gtk::Image {
    let image = gtk::Image::from_icon_name(Some(name), gtk::IconSize::Button);
    if density() != 1. {
        image.set_pixel_size(px(16));
    }
    image
}

pub fn register_gtk_names() {
    glib::set_prgname(Some("rooz"));
    glib::set_application_name("Roozlet");
    gdk::set_program_class("Rooz");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_follow_the_display_scale() {
        assert_eq!(
            scaled(
                "a { padding: 0 11px -2.5px; margin: 14px; opacity: .5; }",
                1.5
            ),
            "a { padding: 0 16.5px -3.75px; margin: 21px; opacity: .5; }"
        );
    }
    use crate::ui::preferences::COLORS;

    #[test]
    fn accent_text_is_readable_with_every_season_theme_and_color() {
        let today = NaiveDate::from_ymd_opt(2026, 10, 12).unwrap();
        let mut cfg = Config::default();
        for theme in ["dark", "light"] {
            for season in SEASONS {
                for color in std::iter::once(None).chain(COLORS.iter().map(Some)) {
                    cfg.appearance.theme = theme.into();
                    cfg.appearance.season = season.into();
                    cfg.appearance.accent_source = "seasonal".into();
                    if let Some((color, _)) = color {
                        cfg.appearance.accent_source = "custom".into();
                        cfg.appearance.accent_color = (*color).into();
                    }
                    let palette = palette(&cfg, today, None);
                    let text = luminance(rgb(&palette.accent_text));
                    for surface in [palette.bg, palette.panel] {
                        for backing in [rgb(surface), tinted(surface, &palette.accent)] {
                            let ratio = contrast(luminance(backing), text);
                            assert!(ratio >= 4.5, "{theme} {season} {color:?}: {ratio:.2}");
                        }
                    }
                }
            }
        }
    }
}
