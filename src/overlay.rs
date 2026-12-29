use gpui::prelude::*;
use gpui::{div, px, rgb, Context, FontWeight, Render, Window};

use crate::ui::theme::palette_of;

#[derive(Clone, Debug, PartialEq)]
pub enum OverlayMode {
    Hidden,
    Listening,
    Transcribing,
    Done(String),
    Error(String),
}

pub struct OverlayView {
    pub mode: OverlayMode,
    pub level: f32,
    pub frame: u64,
}

impl OverlayView {
    pub fn new() -> Self {
        Self {
            mode: OverlayMode::Hidden,
            level: 0.0,
            frame: 0,
        }
    }

    pub fn apply(&mut self, mode: OverlayMode, level: f32, frame: u64, cx: &mut Context<Self>) {
        let mode_changed = self.mode != mode;
        let level_changed = (self.level - level).abs() > 0.01;
        if mode_changed
            || level_changed
            || (frame != self.frame
                && matches!(self.mode, OverlayMode::Listening | OverlayMode::Transcribing))
        {
            self.mode = mode;
            self.level = level;
            self.frame = frame;
            cx.notify();
        }
    }
}

impl Render for OverlayView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette_of(cx);
        let root = div()
            .size_full()
            .flex()
            .items_center()
            .justify_center();

        let pill = |dot: u32, border: u32| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .h(px(44.))
                .px_5()
                .rounded_full()
                .bg(rgb(p.card))
                .border_1()
                .border_color(rgb(border).opacity(0.55))
                .shadow_sm()
                .child(div().size(px(9.)).rounded_full().bg(rgb(dot)))
        };

        match &self.mode {
            OverlayMode::Hidden => root,
            OverlayMode::Listening => {
                let level = self.level.clamp(0.0, 1.0);
                let mut bars = div().flex().items_center().gap(px(3.)).h(px(22.));
                for i in 0..12 {
                    let threshold = (i as f32 + 1.0) / 12.0;
                    let active = level >= threshold * 0.85;
                    let base = 4.0 + ((i * 5) % 7) as f32;
                    let h = if active {
                        (6.0 + level * 16.0 + base).min(20.0)
                    } else {
                        4.0
                    };
                    bars = bars.child(
                        div()
                            .w(px(3.))
                            .h(px(h))
                            .rounded_full()
                            .bg(if active {
                                rgb(p.accent)
                            } else {
                                rgb(p.border)
                            }),
                    );
                }
                root.child(
                    pill(p.destructive, p.destructive)
                        .gap_3()
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.fg))
                                .child("Listening"),
                        )
                        .child(bars),
                )
            }
            OverlayMode::Transcribing => {
                let dots = match (self.frame / 6) % 4 {
                    0 => "",
                    1 => ".",
                    2 => "..",
                    _ => "...",
                };
                root.child(
                    pill(p.warning, p.warning).child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.fg))
                            .child(format!("Transcribing{dots}")),
                    ),
                )
            }
            OverlayMode::Done(text) => root.child(
                pill(p.success, p.success).child(
                    div()
                        .max_w(px(240.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.fg))
                        .child(text.clone()),
                ),
            ),
            OverlayMode::Error(text) => root.child(
                pill(p.destructive, p.destructive).child(
                    div()
                        .max_w(px(240.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.fg))
                        .child(text.clone()),
                ),
            ),
        }
    }
}
