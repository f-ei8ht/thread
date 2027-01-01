use crate::theme::Palette;
use rune::{
    Color, Cursor, El, el, row, text,
    tok::{motion, type_},
};

pub(crate) const ROW_RADIUS: f32 = 6.0;
pub(crate) const PANEL_RADIUS: f32 = 10.0;
pub(crate) const SHELL_INSET: f32 = 8.0;
pub(crate) const FIELD_HEIGHT: f32 = 32.0;
const BUTTON_HEIGHT: f32 = 28.0;

pub(crate) enum ButtonStyle {
    Primary,
    Neutral,
    Navigation { selected: bool },
}

pub(crate) fn button(theme: &Palette, title: &str, style: ButtonStyle) -> El {
    let (fill, ink, hover, pressed) = match style {
        ButtonStyle::Primary => (
            theme.accent,
            theme.on_accent,
            theme.contrast_hover,
            theme.contrast_pressed,
        ),
        ButtonStyle::Neutral => (theme.button, theme.text, theme.hover, theme.pressed),
        ButtonStyle::Navigation { selected } => (
            if selected {
                theme.background
            } else {
                Color::TRANSPARENT
            },
            theme.text,
            theme.hover,
            theme.pressed,
        ),
    };
    let nav = matches!(style, ButtonStyle::Navigation { .. });
    let control = chrome(row().role("button").label(title.to_owned()), theme)
        .h(BUTTON_HEIGHT)
        .px(8.0)
        .center_y()
        .fill(fill)
        .hover(hover)
        .press(pressed);
    let control = if nav { control } else { control.center() };
    let control = if matches!(style, ButtonStyle::Neutral) {
        control.border(1.0, theme.border)
    } else {
        control
    };
    control.child(text(title).font(type_::LABEL).color(ink).truncate())
}

pub(crate) fn link_button(theme: &Palette, title: &'static str) -> El {
    chrome(row().role("button").label(title), theme)
        .h(BUTTON_HEIGHT)
        .px(4.0)
        .center()
        .hover_group_pointer()
        .child(
            el().a11y_hidden()
                .child(text(title).font(type_::BODY).color(theme.focus))
                .child(
                    el().pin(Some(0.), None, Some(0.), Some(0.))
                        .h(1.)
                        .fill(theme.focus)
                        .group_opacity(0., 1.),
                ),
        )
}

pub(crate) fn icon_button(theme: &Palette, label: &'static str, icon: El) -> El {
    icon_control(theme, label)
        .fill(theme.button)
        .border(1.0, theme.border)
        .hover(theme.hover)
        .press(theme.pressed)
        .child(icon)
}

pub(crate) fn inset_icon_button(theme: &Palette, label: &'static str, icon: El) -> El {
    icon_control(theme, label)
        .hover(Color::srgba(0x7f7f7f1f))
        .hover_group_pointer()
        .child(icon.group_color(theme.text))
}

fn icon_control(theme: &Palette, label: &'static str) -> El {
    chrome(row().role("button").label(label), theme)
        .size(FIELD_HEIGHT, FIELD_HEIGHT)
        .center()
}

pub(crate) fn field(theme: &Palette, input: El) -> El {
    input
        .h(FIELD_HEIGHT)
        .px(8.0)
        .radius(ROW_RADIUS)
        .fill(theme.layer)
        .border(1.0, theme.border)
        .focus_ring(2.0, 2.0, theme.focus)
}

pub(crate) fn appearance_switch(theme: &Palette, checked: bool) -> El {
    chrome(
        el().role("switch")
            .label("Dark appearance")
            .checked(checked),
        theme,
    )
    .size(36.0, 20.0)
    .radius(10.0)
    .fill(if checked { theme.accent } else { theme.muted })
    .hover(theme.contrast_hover)
    .press(theme.contrast_pressed)
    .motion(motion::SNAPPY)
    .child(
        el().key("home/appearance-knob")
            .size(16.0, 16.0)
            .radius(8.0)
            .fill(theme.on_accent)
            .absolute(if checked { 18.0 } else { 2.0 }, 2.0),
    )
}

pub(crate) fn enabled(control: El, enabled: bool) -> El {
    if enabled {
        control
    } else {
        control.disabled(true).opacity(0.5).cursor(Cursor::Default)
    }
}

fn chrome(control: El, theme: &Palette) -> El {
    control
        .radius(ROW_RADIUS)
        .focusable(true)
        .focus_ring(2.0, 2.0, theme.focus)
        .cursor(Cursor::Pointer)
}
