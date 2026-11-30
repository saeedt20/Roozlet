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

pub fn apply_direction(widget: &impl IsA<gtk::Widget>, loc: Locale) {
    if !widget.style_context().has_class("license-body") {
        widget.set_direction(direction(loc));
    }
    if let Some(container) = widget.as_ref().downcast_ref::<gtk::Container>() {
        for child in container.children() {
            apply_direction(&child, loc);
        }
    }
}

pub fn vertical(spacing: i32) -> gtk::Box {
    gtk::Box::new(Orientation::Vertical, spacing)
}

pub fn horizontal(spacing: i32) -> gtk::Box {
    gtk::Box::new(Orientation::Horizontal, spacing)
}

pub fn style(widget: &impl IsA<gtk::Widget>, class: &str) {
    widget.style_context().add_class(class);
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
