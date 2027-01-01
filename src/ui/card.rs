use super::{accessible, action, density, style, theme};
use crate::{
    app::App,
    calendar::{clamp_day, jalali},
    config::Config,
    locale::CalendarKind,
};
use chrono::{Datelike, NaiveDate};
use gtk::{cairo, gdk, glib, pango, prelude::*};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub struct Card {
    pub window: gtk::ApplicationWindow,
    canvas: gtk::DrawingArea,
    fixed: gtk::Fixed,
    gear: gtk::Button,
    occasion: gtk::Button,
    drag: Cell<Option<Drag>>,
    /// Where the picture of the screen in Settings is moving the card.
    moving: Cell<Option<[i32; 2]>>,
    context_menu: RefCell<Option<gtk::Menu>>,
    position_timer: RefCell<Option<glib::SourceId>>,
}

#[derive(Clone, Copy)]
struct Drag {
    mouse: (f64, f64),
    position: (i32, i32),
    moved: bool,
}

impl Card {
    pub fn new(application: &gtk::Application) -> Self {
        let window = gtk::ApplicationWindow::builder()
            .application(application)
            .decorated(false)
            .resizable(false)
            .accept_focus(false)
            .focus_on_map(false)
            .skip_taskbar_hint(true)
            .skip_pager_hint(true)
            .title("Roozlet · Widget")
            .build();
        window.set_icon_name(Some("rooz"));
        let screen = WidgetExt::screen(&window);
        if let Some(visual) = screen.and_then(|screen| screen.rgba_visual()) {
            window.set_visual(Some(&visual));
        }
        window.set_app_paintable(true);
        style(&window, "rooz");
        style(&window, "rooz-card");
        let canvas = gtk::DrawingArea::new();
        canvas.add_events(
            gdk::EventMask::BUTTON_PRESS_MASK
                | gdk::EventMask::BUTTON_RELEASE_MASK
                | gdk::EventMask::POINTER_MOTION_MASK,
        );
        let fixed = gtk::Fixed::new();
        // Card positions use physical coordinates. Its controls inherit the locale.
        fixed.set_direction(gtk::TextDirection::Ltr);
        fixed.put(&canvas, 0, 0);
        window.add(&fixed);
        let gear = gtk::Button::with_label("⚙");
        let occasion = gtk::Button::new();
        for control in [&gear, &occasion] {
            style(control, "card-control");
            fixed.put(control, 0, 0);
        }
        Self {
            window,
            canvas,
            fixed,
            gear,
            occasion,
            drag: Cell::new(None),
            moving: Cell::new(None),
            context_menu: RefCell::new(None),
            position_timer: RefCell::new(None),
        }
    }

    pub fn connect(&self, app: &Rc<App>) {
        let settings = action(app, |a| a.show(super::shell::View::Settings));
        self.gear.connect_clicked(move |_| settings());
        let today = action(app, |a| a.select(a.today.get(), false));
        self.occasion.connect_clicked(move |_| today());

        let handle = Rc::downgrade(app);
        self.canvas.connect_draw(move |area, context| {
            if let Some(app) = handle.upgrade() {
                let card = &app.card;
                let composited =
                    WidgetExt::screen(&card.window).is_some_and(|screen| screen.is_composited());
                context.set_operator(cairo::Operator::Source);
                let backing = theme::palette(&app.config.borrow(), app.today.get(), None).bg;
                theme::source(context, backing, if composited { 0. } else { 1. });
                let _ = context.paint();
                context.set_operator(cairo::Operator::Over);
                let size = (area.allocated_width(), area.allocated_height());
                let scale = card.scale(&app.config.borrow());
                draw(&app, context, size, scale, composited);
            }
            glib::Propagation::Proceed
        });
        let handle = Rc::downgrade(app);
        self.canvas.connect_button_press_event(move |_, event| {
            let Some(app) = handle.upgrade() else {
                return glib::Propagation::Proceed;
            };
            let card = &app.card;
            match (event.button(), event.event_type()) {
                (3, _) => {
                    card.menu(&app, event);
                    glib::Propagation::Stop
                }
                (1, gdk::EventType::DoubleButtonPress) => {
                    card.finish_drag();
                    app.show(app.shell.active());
                    glib::Propagation::Stop
                }
                (1, _)
                    if !app.config.borrow().window.locked
                        && event.position().1 <= 36. * card.scale(&app.config.borrow()) =>
                {
                    card.drag.set(Some(Drag {
                        mouse: event.root(),
                        position: card.window.position(),
                        moved: false,
                    }));
                    card.canvas.grab_add();
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
        let handle = Rc::downgrade(app);
        self.canvas.connect_motion_notify_event(move |_, event| {
            if let Some(app) = handle.upgrade() {
                let card = &app.card;
                if let Some(mut drag) = card.drag.get() {
                    let (x, y) = event.root();
                    let dx = (x - drag.mouse.0).round() as i32;
                    let dy = (y - drag.mouse.1).round() as i32;
                    if drag.moved || dx.abs().max(dy.abs()) >= 6 {
                        drag.moved = true;
                        card.drag.set(Some(drag));
                        card.window
                            .move_(drag.position.0 + dx, drag.position.1 + dy);
                    }
                }
            }
            glib::Propagation::Proceed
        });
        let handle = Rc::downgrade(app);
        self.canvas.connect_button_release_event(move |_, event| {
            if let Some(app) = handle.upgrade() {
                let card = &app.card;
                if event.button() == 1 && card.finish_drag() {
                    card.schedule_position_save(&app);
                    return glib::Propagation::Stop;
                }
            }
            glib::Propagation::Proceed
        });
        #[cfg(windows)]
        {
            self.window.connect_realize(crate::windows::leave_taskbar);
            // Windows shows a new window in front, so put the card back once it is visible.
            let handle = Rc::downgrade(app);
            self.window.connect_map_event(move |window, _| {
                if let Some(app) = handle.upgrade() {
                    let above = app.config.borrow().window.always_on_top;
                    crate::windows::keep_on_desktop(window, !above);
                }
                glib::Propagation::Proceed
            });
        }
        let quit = action(app, |a| a.application.quit());
        self.window.connect_delete_event(move |_, _| {
            quit();
            glib::Propagation::Stop
        });
        if let Some(screen) = WidgetExt::screen(&self.window) {
            let handle = Rc::downgrade(app);
            screen.connect_monitors_changed(move |_| {
                if let Some(app) = handle.upgrade() {
                    app.card.update(&app);
                }
            });
            let handle = Rc::downgrade(app);
            screen.connect_size_changed(move |_| {
                if let Some(app) = handle.upgrade() {
                    app.card.update(&app);
                }
            });
            let canvas = self.canvas.downgrade();
            screen.connect_composited_changed(move |_| {
                if let Some(canvas) = canvas.upgrade() {
                    canvas.queue_draw();
                }
            });
        }
    }

    fn finish_drag(&self) -> bool {
        if let Some(drag) = self.drag.take() {
            self.canvas.grab_remove();
            drag.moved
        } else {
            false
        }
    }

    /// Move the card without saving yet, and keep it on its screen.
    fn move_to(&self, app: &App, target: [i32; 2]) {
        self.moving.set(Some(target));
        if let Some(place) = self.placement(&app.config.borrow()) {
            self.moving.set(Some(place));
            self.window.move_(place[0], place[1]);
        }
    }

    pub fn cancel_position_save(&self) {
        if let Some(timer) = self.position_timer.borrow_mut().take() {
            timer.remove();
        }
    }

    fn schedule_position_save(&self, app: &Rc<App>) {
        self.cancel_position_save();
        let handle = Rc::downgrade(app);
        let timer =
            glib::timeout_add_local_once(std::time::Duration::from_millis(150), move || {
                let Some(app) = handle.upgrade() else {
                    return;
                };
                let card = &app.card;
                card.position_timer.borrow_mut().take();
                let (x, y) = card.window.position();
                let display = WidgetExt::display(&card.window);
                let monitor = card
                    .window
                    .window()
                    .and_then(|window| display.monitor_at_window(&window));
                let monitor =
                    monitor.map_or_else(|| "primary".into(), |monitor| card.monitor_key(&monitor));
                app.change(|cfg| {
                    cfg.window.position = Some([x, y]);
                    cfg.window.monitor = monitor;
                });
            });
        self.position_timer.replace(Some(timer));
    }

    fn monitor_key(&self, monitor: &gdk::Monitor) -> String {
        let display = WidgetExt::display(&self.window);
        for index in 0..display.n_monitors() {
            if display.monitor(index).as_ref() == Some(monitor) {
                return self
                    .window_x11_monitor_name(index)
                    .unwrap_or_else(|| format!("monitor-{index}"));
            }
        }
        "primary".into()
    }

    fn window_x11_monitor_name(&self, index: i32) -> Option<String> {
        // The previous GTK binding used the same X11 connector name for saved placement.
        use gtk::glib::translate::{from_glib_full, ToGlibPtr};
        let screen = WidgetExt::screen(&self.window)?;
        extern "C" {
            fn gdk_screen_get_monitor_plug_name(
                screen: *mut gdk::ffi::GdkScreen,
                monitor: i32,
            ) -> *mut std::ffi::c_char;
        }
        // Screen and monitor index come from the active GTK display.
        let name: Option<glib::GString> = unsafe {
            from_glib_full(gdk_screen_get_monitor_plug_name(
                screen.to_glib_none().0,
                index,
            ))
        };
        name.map(|name| name.to_string())
    }

    fn monitor(&self, cfg: &Config) -> Option<gdk::Monitor> {
        let display = WidgetExt::display(&self.window);
        (0..display.n_monitors())
            .filter_map(|index| display.monitor(index))
            .find(|monitor| self.monitor_key(monitor) == cfg.window.monitor)
            .or_else(|| display.primary_monitor())
            .or_else(|| display.monitor(0))
    }

    fn workarea(&self, cfg: &Config) -> Option<gdk::Rectangle> {
        self.monitor(cfg).map(|monitor| monitor.workarea())
    }

    fn scale(&self, cfg: &Config) -> f64 {
        let text = cfg.appearance.text_scale.max(1.);
        let scale = cfg.appearance.widget_scale * density();
        self.workarea(cfg).map_or(scale, |area| {
            scale
                .min(((f64::from(area.width()) - 48.) / 320.).max(0.4))
                .min(((f64::from(area.height()) - 48.) / (236. * text)).max(0.4))
        })
    }

    fn size(&self, cfg: &Config) -> [i32; 2] {
        let scale = self.scale(cfg);
        let height = 236. * cfg.appearance.text_scale.max(1.);
        [320., height].map(|length| (length * scale).round() as i32)
    }

    /// Where the card sits on the usable part of its screen.
    fn placement(&self, cfg: &Config) -> Option<[i32; 2]> {
        let area = self.workarea(cfg)?;
        let area = [area.x(), area.y(), area.width(), area.height()];
        let target = self.moving.get().or(cfg.window.position);
        Some(position(area, self.size(cfg), target, cfg.window.margin))
    }

    pub fn screen_ratio(&self, app: &App) -> f64 {
        self.monitor(&app.config.borrow()).map_or(0.6, |monitor| {
            let screen = monitor.geometry();
            f64::from(screen.height()) / f64::from(screen.width().max(1))
        })
    }

    pub fn update(&self, app: &App) {
        let cfg = app.config.borrow();
        let loc = app.locale();
        self.window.set_title(if loc.rtl {
            "روزلت · ویجت"
        } else {
            "Roozlet · Widget"
        });
        let scale = self.scale(&cfg);
        let ts = cfg.appearance.text_scale.max(1.);
        let px = |value: f64| (value * scale).round() as i32;
        let [width, height] = self.size(&cfg);
        self.canvas.set_size_request(width, height);
        self.fixed.set_size_request(width, height);
        self.window.resize(width, height);
        self.gear.set_size_request(px(30.), px(27.));
        self.fixed
            .move_(&self.gear, if loc.rtl { px(10.) } else { px(280.) }, px(7.));
        self.gear.set_tooltip_text(Some(loc.t("settings")));
        accessible(&self.gear, loc.t("settings"));

        let day = app.today.get();
        let events: Vec<_> = app.repo.visible(day, &cfg.events).collect();
        let summary = summary(app, day);
        self.occasion.set_size_request(px(288.), px(23. * ts));
        self.fixed
            .move_(&self.occasion, px(16.), px(OCCASION_Y * ts));
        self.occasion.set_label(&summary);
        let style = self.occasion.style_context();
        if is_holiday(app) {
            style.add_class("holiday");
        } else {
            style.remove_class("holiday");
        }
        if let Some(label) = self.occasion.child().and_downcast::<gtk::Label>() {
            label.set_ellipsize(pango::EllipsizeMode::End);
            label.set_width_chars(1);
            label.set_max_width_chars(1);
        }
        let tooltip = if events.is_empty() {
            summary.clone()
        } else {
            events
                .iter()
                .map(|event| loc.event_title(event))
                .collect::<Vec<_>>()
                .join("\n")
        };
        self.occasion.set_tooltip_text(Some(&tooltip));
        accessible(&self.occasion, &summary);
        let date = app.full_date(day);
        self.canvas
            .set_tooltip_text(Some(&format!("{date}\n{}", cfg.timezone)));
        accessible(&self.canvas, &date);

        let above = cfg.window.always_on_top;
        self.window.set_keep_below(false);
        self.window.set_keep_above(false);
        self.window.set_type_hint(if above || cfg!(windows) {
            gdk::WindowTypeHint::Normal
        } else {
            gdk::WindowTypeHint::Desktop
        });
        if above {
            self.window.set_keep_above(true);
        } else {
            self.window.set_keep_below(true);
        }
        #[cfg(windows)]
        crate::windows::keep_on_desktop(&self.window, !above);
        if cfg.window.all_workspaces {
            self.window.stick();
        } else {
            self.window.unstick();
        }
        if let Some([x, y]) = self.placement(&cfg) {
            self.window.move_(x, y);
        }
        self.canvas.queue_draw();
    }

    fn menu(&self, app: &Rc<App>, event: &gdk::EventButton) {
        use super::shell::View;
        let menu = gtk::Menu::new();
        let loc = app.locale();
        style(&menu, "rooz");
        for (key, view) in [
            ("open", View::Calendar),
            ("search", View::Search),
            ("personal", View::Personal),
            ("settings", View::Settings),
        ] {
            menu.append(&menu_item(
                loc.t(key),
                action(app, move |app| app.show(view)),
            ));
        }
        menu.append(&gtk::SeparatorMenuItem::new());
        let day = app.today.get();
        super::shell::copy_items(app, &menu, day);
        menu.append(&gtk::SeparatorMenuItem::new());
        for (key, active, invert) in [
            ("lock", app.config.borrow().window.locked, true),
            ("above", app.config.borrow().window.always_on_top, false),
        ] {
            let item = gtk::CheckMenuItem::with_label(loc.t(key));
            item.set_active(active);
            let app = Rc::downgrade(app);
            item.connect_toggled(move |item| {
                if let Some(app) = app.upgrade() {
                    app.shell.invalidate_preferences();
                    app.change(|cfg| {
                        if invert {
                            cfg.window.locked = item.is_active();
                        } else {
                            cfg.window.always_on_top = item.is_active();
                        }
                    });
                }
            });
            menu.append(&item);
        }
        menu.append(&menu_item(
            loc.t("reset_position"),
            action(app, |app| app.reset_position()),
        ));
        menu.append(&menu_item(
            loc.t("quit"),
            action(app, |app| app.application.quit()),
        ));
        menu.show_all();
        self.context_menu.replace(Some(menu.clone()));
        menu.popup_at_pointer(Some(event));
        #[cfg(windows)]
        crate::windows::activate_menu(&menu);
    }
}

const OCCASION_Y: f64 = 180.;

fn summary(app: &App, day: NaiveDate) -> String {
    let cfg = app.config.borrow();
    let loc = app.locale();
    let events: Vec<_> = app.repo.visible(day, &cfg.events).collect();
    let Some(event) = events.first() else {
        return app.event_message(day).into();
    };
    let mut summary = loc.event_title(event);
    if events.len() > 1 {
        summary.push_str(&format!(" · {}", loc.more(events.len() - 1)));
    }
    summary
}

/// Whether the occasion on the card is a public holiday, which has its own color.
fn is_holiday(app: &App) -> bool {
    let events = &app.config.borrow().events;
    let mut shown = app.repo.visible(app.today.get(), events);
    shown.next().is_some_and(|event| event.is_public_holiday)
}

/// The card's height for each unit of width.
pub fn ratio(app: &App) -> f64 {
    236. * app.config.borrow().appearance.text_scale.max(1.) / 320.
}

/// Draw the card for Settings. The desktop card shows its occasion in a real button instead.
pub fn draw_preview(app: &App, cr: &cairo::Context, (w, h): (i32, i32)) {
    let cfg = app.config.borrow();
    let text_scale = cfg.appearance.text_scale;
    let scale = f64::from(w) / 320.;
    let _ = cr.save();
    draw(app, cr, (w, h), scale, true);
    let _ = cr.restore();
    cr.scale(scale, scale);
    let palette = theme::palette(&cfg, app.today.get(), None);
    let color = if is_holiday(app) {
        palette.holiday
    } else {
        palette.fg
    };
    theme::source(cr, color, 1.);
    cr.move_to(24., (OCCASION_Y + 1.) * text_scale.max(1.));
    theme::cairo_text(
        cr,
        &summary(app, app.today.get()),
        &theme::font(&cfg),
        13. * text_scale,
        pango::Weight::Normal,
        pango::Alignment::Center,
        272.,
    );
}

fn draw(app: &App, cr: &cairo::Context, (w, h): (i32, i32), s: f64, composited: bool) {
    use theme::{rounded, source};
    let cfg = app.config.borrow();
    let a = &cfg.appearance;
    let loc = app.locale();
    let today = app.today.get();
    let palette = theme::palette(&cfg, today, None);
    let (w, h) = (f64::from(w), f64::from(h));
    let ts = a.text_scale;
    let ys = ts.max(1.);
    let _ = cr.save();
    rounded(cr, 0., 0., w, h, 18. * s);
    cr.clip();
    let opacity = if composited { a.background_opacity } else { 1. };
    source(cr, palette.bg, opacity);
    let _ = cr.paint();
    if a.scenic() {
        app.artwork
            .paint(cr, palette.season, w, h, a.artwork_intensity * opacity);
        // The landscape stays clear behind the large day and fades out below it.
        let shade = cairo::LinearGradient::new(0., 0., 0., h);
        let (r, g, b) = theme::rgb(palette.bg);
        let stops = if a.theme == "dark" {
            [(0., 0.42), (0.45, 0.52), (0.74, 0.88), (1., 0.95)]
        } else {
            [(0., 0.62), (0.45, 0.72), (0.74, 0.92), (1., 0.96)]
        };
        for (stop, alpha) in stops {
            let alpha = theme::veil(alpha, a.artwork_intensity);
            shade.add_color_stop_rgba(stop, r, g, b, alpha);
        }
        let _ = cr.set_source(&shade);
        let _ = cr.paint();
    }
    let _ = cr.restore();
    rounded(cr, 0.5, 0.5, w - 1., h - 1., 18. * s);
    source(cr, palette.muted, 0.30);
    cr.set_line_width(1.);
    let _ = cr.stroke();
    cr.scale(s, s);

    let font = theme::font(&cfg);
    let draw_text = |value: &str, x, y, width, size, color: &str, weight, align| {
        source(cr, color, 1.);
        cr.move_to(x, y);
        theme::cairo_text(cr, value, &font, size * ts, weight, align, width);
    };
    use pango::{
        Alignment::{Center, Left, Right},
        Weight::{Normal, Semibold},
    };
    let rtl = loc.rtl;
    draw_text(
        if rtl { "روزلت" } else { "Roozlet" },
        if rtl { 54. } else { 40. },
        11.,
        228.,
        11.,
        palette.fg,
        Normal,
        if rtl { Right } else { Left },
    );
    if a.style == "seasonal" {
        season_mark(
            cr,
            palette.season,
            if rtl { 296. } else { 23. },
            20.,
            7.,
            &palette.accent_text,
        );
    }

    let solar = jalali(clamp_day(today)).unwrap();
    let months = loc.months(CalendarKind::Shamsi);
    for (value, y, size, color, weight) in [
        (
            loc.weekday(today.weekday(), false).to_string(),
            38.,
            13.,
            palette.fg,
            Normal,
        ),
        (
            loc.number(solar.day),
            47.,
            60.,
            palette.accent_text.as_str(),
            Semibold,
        ),
        (
            loc.number(format!(
                "{} {}",
                months[solar.month as usize - 1],
                solar.year
            )),
            131.,
            14.,
            palette.fg,
            Semibold,
        ),
    ] {
        draw_text(&value, 100., y * ys, 120., size, color, weight, Center);
    }

    let mut sides = Vec::new();
    if cfg.calendar.show_gregorian_column {
        sides.push((
            CalendarKind::Gregorian,
            Some((today.year(), today.month(), today.day())),
            14.,
        ));
    }
    if cfg.calendar.show_hijri_column {
        sides.push((CalendarKind::Hijri, app.repo.hijri(today), 218.));
    }
    for (kind, date, x) in sides {
        let (day, month, year) = date.map_or_else(
            || ("—".into(), loc.t("hijri_unavailable"), String::new()),
            |(y, m, d)| {
                (
                    loc.number(d),
                    loc.months(kind)[m as usize - 1].as_str(),
                    loc.number(y),
                )
            },
        );
        for (value, y, size, color, weight) in [
            (day.as_str(), 76., 23., palette.fg, Semibold),
            (month, 114., 11., palette.fg, Normal),
            (year.as_str(), 133., 10., palette.muted, Normal),
        ] {
            draw_text(value, x, y * ys, 88., size, color, weight, Center);
        }
    }
    source(cr, palette.muted, 0.22);
    cr.move_to(24., 171. * ys);
    cr.line_to(296., 171. * ys);
    let _ = cr.stroke();
    if cfg.calendar.show_next_public_holiday {
        let next = app.repo.next_holiday(today).map_or_else(
            || loc.t("no_next").into(),
            |(_, count)| loc.remaining(count),
        );
        draw_text(
            &next,
            16.,
            207. * ys,
            288.,
            10.,
            palette.muted,
            Normal,
            Center,
        );
    }
}

/// Draw the card's screen in Settings, with the card at its real place and size.
pub fn draw_screen(app: &App, cr: &cairo::Context, (w, h): (i32, i32)) {
    let cfg = app.config.borrow();
    let card = &app.card;
    let (Some(monitor), Some([x, y])) = (card.monitor(&cfg), card.placement(&cfg)) else {
        return;
    };
    let (screen, area) = (monitor.geometry(), monitor.workarea());
    let palette = theme::palette(&cfg, app.today.get(), None);
    let factor = f64::from(w) / f64::from(screen.width().max(1));
    let shrink = |length: i32| f64::from(length) * factor;
    theme::rounded(cr, 0., 0., f64::from(w), f64::from(h), 8.);
    cr.clip();
    // Desktop panels take the part of the screen that the card cannot use.
    theme::source(cr, palette.bg, 1.);
    let _ = cr.paint();
    theme::source(cr, palette.muted, 0.60);
    let _ = cr.paint();
    cr.rectangle(
        shrink(area.x() - screen.x()),
        shrink(area.y() - screen.y()),
        shrink(area.width()),
        shrink(area.height()),
    );
    theme::source(cr, palette.line, 1.);
    let _ = cr.fill();
    cr.translate(shrink(x - screen.x()), shrink(y - screen.y()));
    let size = card.size(&cfg).map(|length| shrink(length).round() as i32);
    draw(app, cr, (size[0], size[1]), card.scale(&cfg) * factor, true);
}

/// Let people drag the card on the picture of its screen.
pub fn connect_screen(app: &Rc<App>, screen: &gtk::DrawingArea) {
    screen.add_events(
        gdk::EventMask::BUTTON_PRESS_MASK
            | gdk::EventMask::BUTTON_RELEASE_MASK
            | gdk::EventMask::POINTER_MOTION_MASK,
    );
    // The distance from the card's corner to the pointer, in screen pixels.
    let grip = Rc::new(Cell::new(None::<[i32; 2]>));
    let pointer = |app: &App, screen: &gtk::DrawingArea, (x, y): (f64, f64)| {
        let cfg = app.config.borrow();
        let place = app.card.placement(&cfg)?;
        let monitor = app.card.monitor(&cfg)?.geometry();
        let factor = f64::from(monitor.width()) / f64::from(screen.allocated_width().max(1));
        let at = [
            monitor.x() + (x * factor).round() as i32,
            monitor.y() + (y * factor).round() as i32,
        ];
        Some((at, place))
    };
    let (weak, held) = (Rc::downgrade(app), grip.clone());
    screen.connect_button_press_event(move |screen, event| {
        let Some(app) = weak.upgrade() else {
            return glib::Propagation::Proceed;
        };
        if event.button() != 1 || app.config.borrow().window.locked {
            return glib::Propagation::Proceed;
        }
        if let Some(([x, y], place)) = pointer(&app, screen, event.position()) {
            let [w, h] = app.card.size(&app.config.borrow());
            let offset = [x - place[0], y - place[1]];
            let inside = (0..w).contains(&offset[0]) && (0..h).contains(&offset[1]);
            held.set(Some(if inside { offset } else { [w / 2, h / 2] }));
            if !inside {
                app.card.move_to(&app, [x - w / 2, y - h / 2]);
                screen.queue_draw();
            }
        }
        glib::Propagation::Stop
    });
    let (weak, held) = (Rc::downgrade(app), grip.clone());
    screen.connect_motion_notify_event(move |screen, event| {
        if let (Some(app), Some(offset)) = (weak.upgrade(), held.get()) {
            if let Some(([x, y], _)) = pointer(&app, screen, event.position()) {
                app.card.move_to(&app, [x - offset[0], y - offset[1]]);
                screen.queue_draw();
            }
        }
        glib::Propagation::Proceed
    });
    let weak = Rc::downgrade(app);
    screen.connect_button_release_event(move |_, _| {
        if let Some(app) = weak.upgrade().filter(|_| grip.take().is_some()) {
            if let Some(place) = app.card.moving.take() {
                app.card.cancel_position_save();
                app.change(|cfg| cfg.window.position = Some(place));
            }
        }
        glib::Propagation::Proceed
    });
    let weak = Rc::downgrade(app);
    screen.connect_realize(move |screen| {
        if let Some(app) = weak.upgrade() {
            update_screen_cursor(&app, screen);
        }
    });
}

/// Show the open hand only while the card can move.
pub fn update_screen_cursor(app: &App, screen: &gtk::DrawingArea) {
    if let Some(window) = screen.window() {
        let free = !app.config.borrow().window.locked;
        let display = WidgetExt::display(screen);
        let cursor = free.then(|| gdk::Cursor::from_name(&display, "grab"));
        window.set_cursor(cursor.flatten().as_ref());
    }
}

fn position(
    [x, y, width, height]: [i32; 4],
    [w, h]: [i32; 2],
    offset: Option<[i32; 2]>,
    margin: i32,
) -> [i32; 2] {
    let [px, py] = offset.unwrap_or([x + width - w - margin, y + margin]);
    [
        px.clamp(x, x + (width - w).max(0)),
        py.clamp(y, y + (height - h).max(0)),
    ]
}

pub fn season_mark(cr: &cairo::Context, season: &str, x: f64, y: f64, radius: f64, color: &str) {
    theme::source(cr, color, 1.);
    cr.set_line_width(1.3);
    let tau = std::f64::consts::TAU;
    match season {
        "spring" => {
            for index in 0..5 {
                let angle = tau * f64::from(index) / 5.;
                cr.new_sub_path();
                cr.arc(
                    x + angle.cos() * radius * 0.57,
                    y + angle.sin() * radius * 0.57,
                    radius * 0.34,
                    0.,
                    tau,
                );
            }
        }
        "summer" => {
            cr.arc(x, y, radius * 0.46, 0., tau);
            for index in 0..8 {
                let a = tau * f64::from(index) / 8.;
                cr.move_to(x + a.cos() * radius * 0.70, y + a.sin() * radius * 0.70);
                cr.line_to(x + a.cos() * radius, y + a.sin() * radius);
            }
        }
        "autumn" => {
            cr.move_to(x - radius * 0.62, y + radius * 0.58);
            cr.curve_to(
                x - radius * 1.1,
                y - radius * 0.65,
                x + radius * 0.5,
                y - radius * 0.63,
                x + radius * 0.94,
                y - radius * 0.88,
            );
            cr.curve_to(
                x + radius * 0.80,
                y + radius * 0.38,
                x + radius * 0.03,
                y + radius * 0.79,
                x - radius * 0.62,
                y + radius * 0.58,
            );
            cr.move_to(x - radius * 0.90, y + radius * 0.85);
            cr.line_to(x + radius * 0.48, y - radius * 0.40);
        }
        _ => {
            for i in 0..6 {
                let a = tau * f64::from(i) / 6.;
                let (dx, dy) = (a.cos(), a.sin());
                cr.move_to(x, y);
                cr.line_to(x + dx * radius, y + dy * radius);
                for b in [a - 0.65, a + 0.65] {
                    cr.move_to(x + dx * radius * 0.75, y + dy * radius * 0.75);
                    cr.line_to(
                        x + dx * radius * 0.75 - b.cos() * radius * 0.29,
                        y + dy * radius * 0.75 - b.sin() * radius * 0.29,
                    );
                }
            }
        }
    }
    let _ = cr.stroke();
}

pub fn menu_item(title: &str, clicked: impl Fn() + 'static) -> gtk::MenuItem {
    let item = gtk::MenuItem::with_label(title);
    item.connect_activate(move |_| clicked());
    item
}

#[cfg(test)]
mod tests {
    use super::position;

    #[test]
    fn clamps_placement_including_negative_monitor_coordinates() {
        assert_eq!(
            position([-1280, 32, 1280, 700], [320, 236], None, 24),
            [-344, 56]
        );
        assert_eq!(
            position([-1280, 32, 1280, 700], [320, 236], Some([10, -1]), 24),
            [-320, 32]
        );
    }
}
