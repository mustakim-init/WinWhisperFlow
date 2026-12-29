use gpui::{div, prelude::*, px, rgb, ClickEvent, Context, Div};

use super::app::{source_label, AppView};
use super::theme::Palette;
use super::widgets::{self, badge_soft, BtnKind};
use crate::history::{self, HistoryEntry};

fn source_color(source: &str, p: &Palette) -> u32 {
    match source {
        "mic" => p.accent,
        "phone" => p.warning,
        "file" => p.success,
        _ => p.muted_fg,
    }
}

/// Captures are stored newest-first; keep that order and filter on text,
/// source label or language.
pub fn filter_history(history: &[HistoryEntry], query: &str) -> Vec<HistoryEntry> {
    let query = query.trim().to_lowercase();
    history
        .iter()
        .filter(|e| {
            if query.is_empty() {
                return true;
            }
            e.text.to_lowercase().contains(&query)
                || source_label(&e.source).to_lowercase().contains(&query)
                || e.language.to_lowercase().contains(&query)
        })
        .cloned()
        .collect()
}

impl AppView {
    fn render_capture_detail(
        &mut self,
        entry: &HistoryEntry,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let e = entry.clone();
        let color = source_color(&e.source, p);
        let meta_label = if e.language.is_empty() {
            "Auto".to_string()
        } else {
            e.language.to_uppercase()
        };

        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_wrap()
                    .child(badge_soft(source_label(&e.source), color))
                    .child(badge_soft(history::action_label(&e.action), p.muted_fg))
                    .child(widgets::text(e.timestamp.clone(), 12.0, p.muted_fg)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(widgets::small_btn(
                        "capture-copy",
                        "Copy",
                        BtnKind::Secondary,
                        p,
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            if let Some(sel) = this.selected_capture.clone() {
                                if let Some(entry) = this
                                    .history
                                    .iter()
                                    .find(|h| format!("{}|{}", h.ts, h.text) == sel)
                                    .cloned()
                                {
                                    this.svc.copy_text(&entry.text);
                                    this.push_local_toast(
                                        "Copied",
                                        "Capture copied to clipboard.",
                                        "success",
                                        cx,
                                    );
                                }
                            }
                        }),
                    ))
                    .child(widgets::small_btn(
                        "capture-delete",
                        "Delete",
                        BtnKind::DangerGhost,
                        p,
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            if let Some(sel) = this.selected_capture.clone() {
                                if let Some(entry) = this
                                    .history
                                    .iter()
                                    .find(|h| format!("{}|{}", h.ts, h.text) == sel)
                                    .cloned()
                                {
                                    this.selected_capture = None;
                                    this.svc.delete_history_entry(&entry.ts, &entry.text);
                                    cx.notify();
                                }
                            }
                        }),
                    )),
            );

        let mut meta_card = widgets::card_tight(p)
            .child(widgets::kv("Captured", e.timestamp.clone(), p))
            .child(widgets::kv("Source", source_label(&e.source), p))
            .child(widgets::kv("Action", history::action_label(&e.action), p))
            .child(widgets::kv("Language", meta_label, p));
        if e.confidence > 0.0 {
            meta_card = meta_card.child(widgets::kv(
                "Confidence",
                format!("{:.0}%", e.confidence * 100.0),
                p,
            ));
        }

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .child(
                div()
                    .id("capture-detail-scroll")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_4()
                            .p_6()
                            .max_w(px(760.))
                            .w_full()
                            .child(header)
                            .child(
                                widgets::card(p).child(
                                    div()
                                        .text_size(px(15.))
                                        .line_height(px(25.))
                                        .text_color(rgb(p.fg))
                                        .child(e.text.clone()),
                                ),
                            )
                            .child(meta_card),
                    ),
            )
    }

    pub fn render_captures(&mut self, cx: &mut Context<Self>) -> Div {
        let p = self.palette;
        let filtered = filter_history(&self.history, &self.search_query);

        let selected_entry = self.selected_capture.as_ref().and_then(|sel| {
            self.history
                .iter()
                .find(|h| format!("{}|{}", h.ts, h.text) == *sel)
                .cloned()
        });

        let toolbar = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .px_6()
            .py_4()
            .flex_none()
            .border_b_1()
            .border_color(rgb(p.border))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_1()
                    .min_w(px(0.))
                    .child(div().w(px(300.)).child(self.search_input.clone()))
                    .child(widgets::text(
                        format!(
                            "{} of {}",
                            filtered.len(),
                            self.history.len()
                        ),
                        12.0,
                        p.muted_fg,
                    )),
            )
            .child({
                if self.history.is_empty() {
                    div()
                } else if self.confirm_clear_history {
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(widgets::text(
                            format!("Clear all {} captures?", self.history.len()),
                            12.5,
                            p.fg,
                        ))
                        .child(widgets::small_btn(
                            "captures-clear-yes",
                            "Clear",
                            BtnKind::Danger,
                            &p,
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.confirm_clear_history = false;
                                this.selected_capture = None;
                                this.svc.clear_history();
                                this.push_local_toast(
                                    "Captures cleared",
                                    "All saved captures were removed.",
                                    "success",
                                    cx,
                                );
                            }),
                        ))
                        .child(widgets::small_btn(
                            "captures-clear-no",
                            "Cancel",
                            BtnKind::Ghost,
                            &p,
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.confirm_clear_history = false;
                                cx.notify();
                            }),
                        ))
                } else {
                    widgets::small_btn(
                        "captures-clear",
                        "Clear all",
                        BtnKind::DangerGhost,
                        &p,
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.confirm_clear_history = true;
                            cx.notify();
                        }),
                    )
                }
            });

        let mut list_col = div()
            .id("captures-list")
            .flex()
            .flex_col()
            .w(px(340.))
            .flex_none()
            .h_full()
            .border_r_1()
            .border_color(rgb(p.border))
            .overflow_y_scroll()
            .track_scroll(&self.captures_scroll);

        if filtered.is_empty() {
            list_col = list_col.child(widgets::empty_state(
                "No captures",
                if self.history.is_empty() {
                    "Nothing here yet"
                } else {
                    "No matches"
                },
                if self.history.is_empty() {
                    "Transcriptions you make will be saved here automatically."
                } else {
                    "Try a different search, or clear the search box."
                },
                &p,
            ));
        } else {
            for e in &filtered {
                let key = format!("{}|{}", e.ts, e.text);
                let selected = self.selected_capture.as_deref() == Some(key.as_str());
                let color = source_color(&e.source, &p);
                let bg = if selected {
                    rgb(p.accent).opacity(0.15)
                } else {
                    rgb(p.card)
                };
                let hover_bg = p.card_hover();
                let border_accent = if selected { p.accent } else { p.border };
                let preview = if e.text.chars().count() > 140 {
                    format!("{}...", e.text.chars().take(140).collect::<String>())
                } else {
                    e.text.clone()
                };
                let click_key = key.clone();
                let row = div()
                    .id(format!("capture-row-{key}"))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_3()
                    .mx_2()
                    .my(px(3.))
                    .rounded_md()
                    .bg(bg)
                    .border_1()
                    .border_color(rgb(border_accent).opacity(if selected { 0.5 } else { 1.0 }))
                    .cursor_pointer()
                    .hover(move |s| s.bg(rgb(hover_bg)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.selected_capture = Some(click_key.clone());
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(badge_soft(source_label(&e.source), color))
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(rgb(p.muted_fg))
                                    .child(history::action_label(&e.action)),
                            )
                            .child(div().flex_1())
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(rgb(p.muted_fg))
                                    .whitespace_nowrap()
                                    .child(e.timestamp.clone()),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .line_height(px(18.))
                            .text_color(rgb(p.fg))
                            .child(preview),
                    );
                list_col = list_col.child(row);
            }
        }

        let right = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .h_full();
        let right = if let Some(entry) = &selected_entry {
            right.child(self.render_capture_detail(entry, &p, cx))
        } else {
            right.child(
                div()
                    .flex()
                    .size_full()
                    .items_center()
                    .justify_center()
                    .child(widgets::empty_state(
                        "Pick a capture",
                        "Choose something from the list",
                        "Click a capture on the left to read the full text and details.",
                        &p,
                    )),
            )
        };

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .child(toolbar)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .child(list_col)
                    .child(right),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(text: &str, source: &str, language: &str) -> HistoryEntry {
        HistoryEntry {
            action: "Typed".into(),
            text: text.into(),
            timestamp: "2026/01/01 10:00".into(),
            ts: format!("ts-{text}"),
            source: source.into(),
            language: language.into(),
            confidence: 0.0,
        }
    }

    #[test]
    fn filter_keeps_newest_first_order() {
        let history = vec![
            entry("newest note", "mic", "en"),
            entry("middle note", "file", "de"),
            entry("oldest note", "phone", "fr"),
        ];
        let all = filter_history(&history, "");
        assert_eq!(all[0].text, "newest note");
        assert_eq!(all[2].text, "oldest note");
        assert_eq!(all.len(), 3);
    }

    #[test]
    fn filter_matches_text_source_and_language() {
        let history = vec![
            entry("Hello World", "mic", "en"),
            entry("Bonjour", "file", "fr"),
            entry("Guten Tag", "phone", "de"),
        ];
        assert_eq!(filter_history(&history, "  hello ").len(), 1);
        assert_eq!(filter_history(&history, "file")[0].text, "Bonjour");
        assert_eq!(filter_history(&history, "DE")[0].text, "Guten Tag");
        assert!(filter_history(&history, "nothing").is_empty());
    }
}
