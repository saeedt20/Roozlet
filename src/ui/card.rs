use super::{accessible, action, direction, style, theme};
use crate::{
    app::App,
    calendar::{clamp_day, jalali},
    config::Config,
    locale::CalendarKind,
};
use chrono::Datelike;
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
                app.card.draw(
                    &app,
                    context,
                    area.allocated_width(),
                    area.allocated_height(),
                );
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

    fn workarea(&self, cfg: &Config) -> Option<gdk::Rectangle> {
        let display = WidgetExt::display(&self.window);
        let monitor = (0..display.n_monitors())
            .filter_map(|index| display.monitor(index))
            .find(|monitor| self.monitor_key(monitor) == cfg.window.monitor)
            .or_else(|| display.primary_monitor())
            .or_else(|| display.monitor(0))?;
        Some(monitor.workarea())
    }

    fn scale(&self, cfg: &Config) -> f64 {
        let text = cfg.appearance.text_scale.max(1.);
        self.workarea(cfg)
            .map_or(cfg.appearance.widget_scale, |area| {
                cfg.appearance
                    .widget_scale
                    .min(((f64::from(area.width()) - 48.) / 320.).max(0.4))
                    .min(((f64::from(area.height()) - 48.) / (236. * text)).max(0.4))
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
        let (width, height) = (px(320.), px(236. * ts));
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
        let summary = if let Some(event) = events.first() {
            let mut summary = format!(
                "{}{}",
                if event.is_public_holiday { "◆ " } else { "" },
                loc.event_title(event)
            );
            if events.len() > 1 {
                summary.push_str(&format!(" · {}", loc.more(events.len() - 1)));
            }
            summary
        } else {
            app.event_message(day).into()
        };
        self.occasion.set_size_request(px(288.), px(23. * ts));
        self.fixed.move_(&self.occasion, px(16.), px(192. * ts));
        self.occasion.set_label(&summary);
        self.occasion.set_direction(direction(loc));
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
        self.window.set_type_hint(if above {
            gdk::WindowTypeHint::Normal
        } else {
            gdk::WindowTypeHint::Desktop
        });
        if above {
            self.window.set_keep_above(true);
        } else {
            self.window.set_keep_below(true);
        }
        if cfg.window.all_workspaces {
            self.window.stick();
        } else {
            self.window.unstick();
        }
        if let Some(area) = self.workarea(&cfg) {
            let [x, y] = position(
                [area.x(), area.y(), area.width(), area.height()],
                [width, height],
                cfg.window.position,
                cfg.window.margin,
            );
            self.window.move_(x, y);
        }
        self.canvas.queue_draw();
    }

    fn menu(&self, app: &Rc<App>, event: &gdk::EventButton) {
        use super::shell::View;
        let menu = gtk::Menu::new();
        let loc = app.locale();
        menu.set_direction(direction(loc));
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
    }

    fn draw(&self, app: &App, cr: &cairo::Context, w: i32, h: i32) {
        use theme::{rounded, source};
        let cfg = app.config.borrow();
        let a = &cfg.appearance;
        let loc = app.locale();
        let today = app.today.get();
        let palette = theme::palette(&cfg, today, None);
        let (w, h) = (f64::from(w), f64::from(h));
        let s = self.scale(&cfg);
        let ts = a.text_scale;
        let ys = ts.max(1.);
        let composited =
            WidgetExt::screen(&self.window).is_some_and(|screen| screen.is_composited());
        cr.set_operator(cairo::Operator::Source);
        source(cr, palette.bg, if composited { 0. } else { 1. });
        let _ = cr.paint();
        cr.set_operator(cairo::Operator::Over);
        let _ = cr.save();
        rounded(cr, 0., 0., w, h, 18. * s);
        cr.clip();
        source(
            cr,
            palette.bg,
            if composited { a.background_opacity } else { 1. },
        );
        let _ = cr.paint();
        if a.style == "seasonal" && a.show_artwork && a.artwork_intensity > 0. {
            app.artwork
                .paint(cr, palette.season, w, h, a.artwork_intensity * 0.58);
            let shade = cairo::LinearGradient::new(0., 0., 0., h);
            let (r, g, b) = theme::rgb(palette.bg);
            shade.add_color_stop_rgba(0., r, g, b, 0.12);
            shade.add_color_stop_rgba(0.42, r, g, b, 0.62);
            shade.add_color_stop_rgba(1., r, g, b, 0.94);
            let _ = cr.set_source(&shade);
            let _ = cr.paint();
        }
        let _ = cr.restore();
        rounded(cr, 0.5, 0.5, w - 1., h - 1., 18. * s);
        source(cr, palette.muted, 0.35);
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
            12.,
            palette.fg,
            Semibold,
            if rtl { Right } else { Left },
        );
        if a.style == "seasonal" {
            season_mark(
                cr,
                palette.season,
                if rtl { 296. } else { 23. },
                20.,
                8.,
                &palette.accent_text,
            );
        }
        draw_text(
            loc.weekday(today.weekday(), false),
            16.,
            39. * ys,
            288.,
            11.,
            palette.muted,
            Normal,
            Center,
        );

        let solar = jalali(clamp_day(today)).unwrap();
        let mut date_slots = vec![(
            CalendarKind::Shamsi,
            Some((solar.year, solar.month, solar.day)),
            110.,
            100.,
        )];
        if cfg.calendar.show_gregorian_column {
            date_slots.push((
                CalendarKind::Gregorian,
                Some((today.year(), today.month(), today.day())),
                14.,
                88.,
            ));
        }
        if cfg.calendar.show_hijri_column {
            date_slots.push((CalendarKind::Hijri, app.repo.hijri(today), 218., 88.));
        }
        for (kind, date, x, width) in date_slots {
            let primary = kind == CalendarKind::Shamsi;
            let (num, month, year) = date.map_or_else(
                || ("—".into(), loc.t("unavailable"), "—".into()),
                |(y, m, d)| {
                    (
                        loc.number(d),
                        loc.months(kind)[m as usize - 1].as_str(),
                        loc.number(y),
                    )
                },
            );
            rounded(
                cr,
                x,
                if primary { 62. * ys } else { 75. * ys },
                width,
                if primary { 120. * ys } else { 107. * ys },
                12.,
            );
            let color = if primary {
                &palette.accent
            } else {
                palette.muted
            };
            source(cr, color, if primary { 0.16 } else { 0.04 });
            let _ = cr.fill_preserve();
            source(cr, color, if primary { 0.7 } else { 0.16 });
            let _ = cr.stroke();
            if primary && a.style == "seasonal" {
                season_mark(cr, palette.season, 160., 78. * ys, 8., &palette.accent_text);
            }
            draw_text(
                &num,
                x + 3.,
                if primary { 89. * ys } else { 99. * ys },
                width - 6.,
                if primary { 34. } else { 24. },
                if primary {
                    &palette.accent_text
                } else {
                    palette.fg
                },
                Semibold,
                Center,
            );
            draw_text(
                month,
                x + 3.,
                140. * ys,
                width - 6.,
                10.5,
                palette.fg,
                Normal,
                Center,
            );
            draw_text(
                &year,
                x + 3.,
                161. * ys,
                width - 6.,
                10.,
                palette.muted,
                Normal,
                Center,
            );
        }
        source(cr, palette.line, 0.85);
        cr.move_to(16., 188. * ys);
        cr.line_to(304., 188. * ys);
        let _ = cr.stroke();
        if cfg.calendar.show_next_public_holiday {
            let next = app.repo.next_holiday(today).map_or_else(
                || loc.t("no_next").into(),
                |(_, count)| loc.remaining(count),
            );
            draw_text(
                &next,
                16.,
                218. * ys,
                288.,
                9.,
                palette.muted,
                Normal,
                Center,
            );
        }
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

fn season_mark(cr: &cairo::Context, season: &str, x: f64, y: f64, radius: f64, color: &str) {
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
