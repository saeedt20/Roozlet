pub mod card;
pub mod entries;
pub mod preferences;
pub mod shell;
pub mod theme;

use crate::{app::App, locale::Locale};
use gtk::{prelude::*, Button, Label, Orientation, PolicyType, ScrolledWindow, TextDirection};
use std::rc::Rc;

pub fn direction(loc: Locale) -> TextDirection {
    if loc.rtl {
        TextDirection::Rtl
    } else {
        TextDirection::Ltr
    }
}

/// The part of the display scale that GTK does not apply itself. Always 1 on Linux.
pub fn density() -> f64 {
    #[cfg(unix)]
    return 1.;
    #[cfg(windows)]
    crate::windows::density()
}

/// A length for GTK, which does not know about `density`.
pub fn px(length: i32) -> i32 {
    (f64::from(length) * density()).round() as i32
}

pub fn vertical(spacing: i32) -> gtk::Box {
    gtk::Box::new(Orientation::Vertical, px(spacing))
}

pub fn horizontal(spacing: i32) -> gtk::Box {
    gtk::Box::new(Orientation::Horizontal, px(spacing))
}

pub fn style(widget: &impl IsA<gtk::Widget>, class: &str) {
    widget.style_context().add_class(class);
}

/// Give a window or dialog the look of the app.
pub fn dress(window: &(impl IsA<gtk::Window> + IsA<gtk::Widget>)) {
    style(window, "rooz");
    #[cfg(windows)]
    window.connect_realize(|window| crate::windows::dress_window(window.upcast_ref()));
}

pub fn clear(container: &impl IsA<gtk::Container>) {
    for child in container.children() {
        container.remove(&child);
    }
}

pub fn text(value: &str, class: &str, loc: Locale) -> Label {
    let label = Label::new(Some(value));
    label.set_direction(direction(loc));
    label.set_xalign(0.0);
    if !class.is_empty() {
        style(&label, class);
    }
    label
}

pub fn wrapped(value: &str, class: &str, loc: Locale) -> Label {
    let label = text(value, class, loc);
    label.set_line_wrap(true);
    label.set_line_wrap_mode(gtk::pango::WrapMode::WordChar);
    label.set_max_width_chars(60);
    label
}

pub fn scroll(widget: &impl IsA<gtk::Widget>) -> ScrolledWindow {
    let scroll = ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    scroll.set_policy(PolicyType::Never, PolicyType::Automatic);
    scroll.set_overlay_scrolling(false);
    scroll.add(widget);
    scroll
}

pub fn button(value: &str, description: &str, clicked: impl Fn() + 'static) -> Button {
    let button = if value.is_empty() {
        Button::new()
    } else {
        Button::with_label(value)
    };
    if !description.is_empty() {
        button.set_tooltip_text(Some(description));
        accessible(&button, description);
    }
    button.connect_clicked(move |_| clicked());
    button
}

pub fn accessible(widget: &impl IsA<gtk::Widget>, name: &str) {
    if let Some(accessible) = widget.accessible() {
        accessible.set_name(name);
    }
}

pub fn action(app: &Rc<App>, callback: impl Fn(&Rc<App>) + 'static) -> impl Fn() + 'static {
    let app = Rc::downgrade(app);
    move || {
        if let Some(app) = app.upgrade() {
            callback(&app);
        }
    }
}

pub fn heading(box_: &gtk::Box, value: &str, loc: Locale) {
    box_.pack_start(&wrapped(value, "heading", loc), false, false, 0);
}

/// A stack that shows one child at a time and forgets the others when its effect ends.
pub fn swapper(duration: u32) -> gtk::Stack {
    let stack = gtk::Stack::new();
    stack.set_transition_duration(duration);
    stack.connect_transition_running_notify(|stack| {
        // GTK is still using the old child while it reports the end.
        let stack = stack.clone();
        gtk::glib::idle_add_local_once(move || forget_hidden(&stack));
    });
    stack
}

fn forget_hidden(stack: &gtk::Stack) {
    if !stack.is_transition_running() {
        let shown = stack.visible_child();
        for child in stack.children() {
            if Some(&child) != shown.as_ref() {
                stack.remove(&child);
            }
        }
    }
}

/// Replace what a `swapper` shows.
pub fn swap(stack: &gtk::Stack, next: &impl IsA<gtk::Widget>, effect: gtk::StackTransitionType) {
    next.show_all();
    stack.add(next);
    stack.set_transition_type(effect);
    stack.set_visible_child(next);
    forget_hidden(stack);
}

/// A small mark for a kind of day: an occasion, a note (`note`) or a holiday (`off`).
pub fn mark(kind: &str) -> gtk::Box {
    let mark = horizontal(0);
    style(&mark, "mark");
    if !kind.is_empty() {
        style(&mark, kind);
    }
    mark.set_valign(gtk::Align::Center);
    mark
}

/// A row of buttons with one chosen. Labels shorten before the window has to grow.
pub fn tabs(
    app: &Rc<App>,
    keys: &[&'static str],
    active: &str,
    choose: impl Fn(&Rc<App>, &'static str) + Clone + 'static,
) -> gtk::Box {
    let loc = app.locale();
    let tabs = horizontal(18);
    tabs.set_halign(gtk::Align::Start);
    style(&tabs, "tabs");
    for &key in keys {
        let choose = choose.clone();
        let control = button(loc.t(key), "", action(app, move |app| choose(app, key)));
        control.connect_clicked(|control| {
            let row = control.parent().and_downcast::<gtk::Box>();
            for other in row.iter().flat_map(ContainerExt::children) {
                other.style_context().remove_class("selected");
            }
            style(control, "selected");
        });
        if let Some(label) = control.child().and_downcast::<Label>() {
            label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        }
        if key == active {
            style(&control, "selected");
        }
        tabs.pack_start(&control, false, false, 0);
    }
    tabs
}
