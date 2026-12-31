use gpui::{
    div, prelude::*, px, relative, rgb, ClickEvent, Div, FontWeight, SharedString, Window,
};
use gpui_kit::component::button::{Button, ButtonVariants};

use super::theme::Palette;

pub fn text(value: impl Into<SharedString>, size: f32, color: u32) -> Div {
    div()
        .text_size(px(size))
        .line_height(px(size * 1.45))
        .text_color(rgb(color))
        .child(value.into())
}

pub fn bold(value: impl Into<SharedString>, size: f32, color: u32) -> Div {
    text(value, size, color).font_weight(FontWeight::SEMIBOLD)
}

pub fn title(value: impl Into<SharedString>, p: &Palette) -> Div {
    text(value, 20.0, p.fg).font_weight(FontWeight::SEMIBOLD)
}

pub fn section_title(value: impl Into<SharedString>, p: &Palette) -> Div {
    text(value, 13.0, p.fg).font_weight(FontWeight::SEMIBOLD)
}

pub fn muted(value: impl Into<SharedString>, p: &Palette) -> Div {
    text(value, 12.5, p.muted_fg)
}

/// Flat card with a hairline border (the reference apps' grouping surface).
pub fn card(p: &Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p(px(20.))
        .rounded(px(14.))
        .bg(rgb(p.card))
        .border_1()
        .border_color(rgb(p.border))
}

/// Compact card for list rows.
pub fn card_tight(p: &Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .p(px(14.))
        .rounded(px(12.))
        .bg(rgb(p.card))
        .border_1()
        .border_color(rgb(p.border))
}

pub fn badge(label: impl Into<SharedString>, bg: u32, fg: u32) -> Div {
    div()
        .flex()
        .items_center()
        .px(px(7.))
        .py(px(2.))
        .rounded(px(6.))
        .bg(rgb(bg))
        .border_1()
        .border_color(rgb(fg).opacity(0.22))
        .text_size(px(11.))
        .line_height(px(15.))
        .text_color(rgb(fg))
        .font_weight(FontWeight::MEDIUM)
        .child(label.into())
}

pub fn badge_soft(label: impl Into<SharedString>, color: u32) -> Div {
    let label = label.into();
    badge(label, 0, color)
        .bg(rgb(color).opacity(0.10))
        .text_color(rgb(color))
}

pub fn status_pill(label: impl Into<SharedString>, variant: &str, p: &Palette) -> Div {
    let color = p.variant_hex(variant);
    div()
        .flex()
        .items_center()
        .gap_2()
        .px(px(10.))
        .py(px(3.))
        .rounded_full()
        .bg(rgb(p.card))
        .border_1()
        .border_color(rgb(p.border))
        .child(div().size(px(6.)).rounded_full().bg(rgb(color)))
        .child(text(label, 12.0, p.fg).font_weight(FontWeight::MEDIUM))
}

pub fn divider(p: &Palette) -> Div {
    div()
        .w_full()
        .h(px(1.))
        .bg(rgb(p.border))
        .flex_none()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BtnKind {
    Primary,
    Secondary,
    Ghost,
    Danger,
    DangerGhost,
    Success,
}

fn kit_button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    kind: BtnKind,
    compact: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> Button {
    let button = match kind {
        BtnKind::Primary => Button::new(id.into()).primary(),
        BtnKind::Secondary => Button::new(id.into()).secondary().outline(),
        BtnKind::Ghost => Button::new(id.into()).ghost(),
        BtnKind::Danger => Button::new(id.into()).danger(),
        BtnKind::DangerGhost => Button::new(id.into()).ghost(),
        BtnKind::Success => Button::new(id.into()).success(),
    }
    .label(label.into());
    let button = if compact { button.compact() } else { button };
    button.on_click(on_click)
}

/// Standard GPUI Kit button. Returns a wrapper Div so existing layout code can
/// size/position it like before.
pub fn btn(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    kind: BtnKind,
    _p: &Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> Div {
    div()
        .flex()
        .flex_none()
        .child(kit_button(id, label, kind, false, on_click))
}

pub fn small_btn(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    kind: BtnKind,
    _p: &Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> Div {
    div()
        .flex()
        .flex_none()
        .child(kit_button(id, label, kind, true, on_click))
}

pub fn icon_btn(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    kind: BtnKind,
    _p: &Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> Div {
    // Kit buttons keep a comfortable minimum width; "-" / "+" stay centred.
    div()
        .flex()
        .flex_none()
        .child(kit_button(id, label, kind, true, on_click))
}

pub fn progress_bar(fraction: f32, p: &Palette) -> Div {
    let f = fraction.clamp(0.0, 1.0);
    div()
        .w_full()
        .h(px(4.))
        .rounded_full()
        .bg(rgb(p.fg).opacity(0.10))
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(relative(f))
                .rounded_full()
                .bg(rgb(p.accent)),
        )
}

/// Standard pill switch: 40x22 track, 16px round knob with a small gap.
pub fn toggle_switch(
    id: impl Into<SharedString>,
    on: bool,
    p: &Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> Div {
    let bg = if on { p.accent } else { p.secondary };
    let border = if on { p.accent } else { p.border };
    let knob = if on { p.accent_fg } else { p.muted_fg };
    // The knob row must be a flex container, otherwise justify_* does nothing
    // and the knob never changes side.
    let justify = if on {
        div().flex().justify_end()
    } else {
        div().flex().justify_start()
    };
    let sw = div()
        .id(id.into())
        .flex()
        .items_center()
        .w(px(40.))
        .h(px(22.))
        .p(px(2.))
        .rounded_full()
        .bg(rgb(bg))
        .border_1()
        .border_color(rgb(border))
        .cursor_pointer()
        .child(
            justify
                .items_center()
                .w_full()
                .h_full()
                .child(div().size(px(16.)).rounded_full().bg(rgb(knob))),
        )
        .on_click(on_click);
    div().flex().child(sw)
}

pub fn row_setting(
    label: impl Into<SharedString>,
    description: impl Into<SharedString>,
    p: &Palette,
    control: impl IntoElement,
) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_6()
        .py(px(10.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .flex_1()
                .min_w(px(0.))
                .child(bold(label, 13.5, p.fg))
                .child(text(description, 12.5, p.muted_fg)),
        )
        .child(div().flex().flex_none().child(control))
}

pub fn empty_state(
    glyph: &'static [u8],
    heading: &str,
    description: &str,
    p: &Palette,
) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_2()
        .p_8()
        .child(super::icons::icon(glyph, 22.0, p.muted_fg))
        .child(bold(heading, 14.0, p.fg))
        .child(
            text(description, 12.5, p.muted_fg)
                .text_align(gpui::TextAlign::Center)
                .max_w(px(320.)),
        )
}

/// The app icon (Icon.png beside the exe or in the repo root), falling back to
/// a letter tile when the image file is missing.
pub fn app_logo(size: f32, radius: f32, p: &Palette) -> gpui::AnyElement {
    if let Some(path) = crate::paths::asset_dir("Icon.png") {
        return gpui::img(path)
            .size(px(size))
            .rounded(px(radius))
            .into_any_element();
    }
    div()
        .flex()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded(px(radius))
        .bg(rgb(p.accent))
        .text_color(rgb(p.accent_fg))
        .text_size(px(size * 0.55))
        .font_weight(FontWeight::BOLD)
        .child("W")
        .into_any_element()
}

pub fn stepper(
    id: &'static str,
    value: impl Into<SharedString>,
    p: &Palette,
    on_dec: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
    on_inc: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(icon_btn(format!("{id}-dec"), "-", BtnKind::Secondary, p, on_dec))
        .child(
            div()
                .w(px(48.))
                .flex()
                .justify_center()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.fg))
                .child(value.into()),
        )
        .child(icon_btn(format!("{id}-inc"), "+", BtnKind::Secondary, p, on_inc))
}

pub fn kv(label: &'static str, value: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .flex()
        .justify_between()
        .items_center()
        .gap_4()
        .py(px(5.))
        .child(text(label, 12.5, p.muted_fg))
        .child(
            text(value, 12.5, p.fg)
                .font_weight(FontWeight::MEDIUM)
                .text_align(gpui::TextAlign::Right),
        )
}
