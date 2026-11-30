use crate::{
    calendar::{clamp_day, jalali},
    config::{Config, SEASONS},
    resources,
};
use chrono::NaiveDate;
use gtk::{cairo, gdk, gdk_pixbuf::Pixbuf, glib, pango, prelude::*};
use std::{
    cell::RefCell,
    collections::HashMap,
    ffi::{c_char, c_int, c_void, CString},
    os::unix::ffi::OsStrExt,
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
        let loaded = CString::new(filename.as_os_str().as_bytes()).is_ok_and(|name| {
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

pub fn palette(cfg: &Config, today: NaiveDate, viewed: Option<u32>) -> Palette {
    let a = &cfg.appearance;
    let season = season(cfg, today, viewed);
    let dark = a.theme == "dark";
    let seasonal = a.style == "seasonal";
    let (mut bg, fg, muted, panel, line, holiday, accents) = if dark {
        (
            "#14252E",
            "#F0F5F7",
            "#B8C5CC",
            "#1D2530",
            "#314550",
            "#FF9B92",
            ["#E99ABB", "#E6C45C", "#F2A15B", "#82C8F4"],
        )
    } else {
        (
            "#F4F6F5",
            "#172C35",
            "#48606B",
            "#EEEBE5",
            "#CDD8D7",
            "#A23330",
            ["#A63B69", "#805E0C", "#A34D15", "#216995"],
        )
    };
    if seasonal {
        bg = if dark { "#171D27" } else { "#F6F4F0" };
    }
    let accent = if seasonal && a.accent_source == "seasonal" {
        accents[SEASONS.iter().position(|name| *name == season).unwrap()].into()
    } else {
        a.accent_color.clone()
    };
    let (mut r, mut g, mut b) = rgb(&accent);
    let selected_fg = if luminance((r, g, b)) > 0.179 {
        "#000000"
    } else {
        "#FFFFFF"
    };
    let background = luminance(rgb(bg));
    let mut accent_text = accent.clone();
    for _ in 0..40 {
        accent_text = format!(
            "#{:02X}{:02X}{:02X}",
            (r * 255.).round() as u8,
            (g * 255.).round() as u8,
            (b * 255.).round() as u8
        );
        let foreground = luminance(rgb(&accent_text));
        if (background.max(foreground) + 0.05) / (background.min(foreground) + 0.05) >= 4.5 {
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

pub fn apply(provider: &gtk::CssProvider, cfg: &Config, today: NaiveDate, viewed: Option<u32>) {
    let family = font(cfg).replace(['"', '\\', '\n', '\r'], "");
    let base = palette(cfg, today, None);
    let calendar = palette(cfg, today, viewed);
    let css = rules(".rooz", &base, &family, cfg) + &rules(".rooz.calendar-theme", &calendar, &family, cfg)
        + "\nwindow.rooz-card { background: transparent; }\n.rooz .card-control { padding:0; min-height: 0; min-width:0; }";
    if let Err(error) = provider.load_from_data(css.as_bytes()) {
        eprintln!("Roozlet: {error}");
    }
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
{selector} label {{ color: {fg}; }}
{selector} .muted {{ color: {muted}; font-size: {small}px; }}
{selector} .heading {{ font-size: {heading}px; font-weight: 600; }}
{selector} decoration {{ border: 1px solid {line}; margin: 0; box-shadow: none; }}
{selector} headerbar, {selector} .sidebar {{ background: {panel}; color: {fg}; border-color: {line}; box-shadow: none; }}
{selector} .panel {{ background: {panel}; border: 1px solid {line}; border-radius: 12px; padding: 12px; }}
{selector} .hero-overlay {{ padding: 12px; }}
{selector} .scenic .hero-overlay label, {selector} .scenic .hero-overlay button {{ color: #F4F6F8; }}
{selector} .scenic .hero-overlay button {{ background-color: alpha(#101A28,.74); }}
{selector} button {{ background-image: none; background-color: transparent; border: 1px solid transparent; box-shadow: none; border-radius: 9px; color: {fg}; padding: 5px 9px; transition: background-color {duration}; }}
{selector} button:hover {{ background-color: alpha({accent}, .14); }}
{selector} button:focus {{ border-color: {accent_text}; }}
{selector} button:disabled, {selector} button:disabled label {{ color: alpha({muted}, .60); }}
{selector} button.selected {{ background: {accent}; color: {selected_fg}; }}
{selector} button.selected label {{ color: {selected_fg}; }}
{selector} .day {{ min-width: 28px; min-height: 36px; padding: 2px; }}
{selector} .day .day-number {{ font-size: {day}px; font-weight: 600; }}
{selector} .day .marker {{ font-size: {small}px; }}
{selector} .today {{ border: 2px solid {accent_text}; }}
{selector} .today.selected {{ box-shadow: inset 0 0 0 2px {bg}; }}
{selector} .holiday, {selector} .friday {{ color: {holiday}; }}
{selector} .accent {{ color: {accent_text}; }}
{selector} entry, {selector} spinbutton, {selector} combobox button, {selector} button.bordered {{ background-color: alpha({muted},.08); color: {fg}; border-color: {line}; }}
{selector} switch {{ background-color: {line}; background-image: none; border-color: {line}; }}
{selector} switch:checked {{ background-color: {accent}; color: {selected_fg}; }}
{selector} textview, {selector} textview text {{ background: {panel}; color: {fg}; }}
{selector} separator {{ background: {line}; }}
{selector} menu, menu{selector} {{ background: {bg}; color: {fg}; }}
{selector} menuitem:hover {{ background: alpha({accent},.15); }}
{selector} .day-detail-title {{ font-weight: 600; }}
{selector} .preview-primary {{ background: {accent}; padding: 4px 10px; border-radius: 8px; }}
{selector} .preview-primary label {{ color: {selected_fg}; }}
"#,
        small = size * 0.87,
        heading = size * 1.5,
        day = size * 1.40
    )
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
                    .join("landscape.png");
                Pixbuf::from_file_at_scale(path, 1100, 720, true).ok()
            })
            .clone()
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

pub fn control_transition(cfg: &Config) -> gtk::StackTransitionType {
    if motion(cfg) {
        gtk::StackTransitionType::Crossfade
    } else {
        gtk::StackTransitionType::None
    }
}

pub fn icon(name: &str) -> gtk::Image {
    gtk::Image::from_icon_name(Some(name), gtk::IconSize::Button)
}

pub fn register_gtk_names() {
    glib::set_prgname(Some("rooz"));
    glib::set_application_name("Roozlet");
    gdk::set_program_class("Rooz");
}
