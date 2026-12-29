use gpui::{div, prelude::*, px, rgb, ClickEvent, Context, Div};

use super::app::{source_label, AppView};
use super::theme::Palette;
use super::widgets::{self, badge_soft, BtnKind};
use crate::history::{self, HistoryEntry};

pub const CAPTURES_PAGE_SIZE: usize = 40;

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
    filter_captures(history, query, false)
}

pub fn filter_captures(history: &[HistoryEntry], query: &str, starred_only: bool) -> Vec<HistoryEntry> {
    let query = query.trim().to_lowercase();
    history
        .iter()
        .filter(|e| {
            if starred_only && !e.favorite {
                return false;
            }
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

/// Compute `(start, end, page_count)` for a 0-based page, clamping page into range.
pub fn page_slice_range(total: usize, page: usize, page_size: usize) -> (usize, usize, usize) {
    let page_size = page_size.max(1);
    let pages = total.div_ceil(page_size).max(1);
    let current = page.min(pages - 1);
    let start = current * page_size;
    let end = (start + page_size).min(total);
    (start, end, pages)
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
        let ts = e.ts.clone();

        let star_btn = {
            let ts_star = ts.clone();
            widgets::small_btn(
                "capture-star",
                if e.favorite { "Unstar" } else { "Star" },
                if e.favorite { BtnKind::Primary } else { BtnKind::Secondary },
                p,
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.svc.toggle_favorite(&ts_star);
                    cx.notify();
                }),
            )
        };

        let copy_btn = {
            let text_copy = e.text.clone();
            widgets::small_btn(
                "capture-copy",
                "Copy",
                BtnKind::Secondary,
                p,
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.svc.copy_text(&text_copy);
                    this.push_local_toast(
                        "Copied",
                        "Capture copied to clipboard.",
                        "success",
                        cx,
                    );
                }),
            )
        };

        let edit_btn = {
            let text_edit = e.text.clone();
            widgets::small_btn(
                "capture-edit",
                if self.editing_capture { "Cancel edit" } else { "Edit" },
                BtnKind::Ghost,
                p,
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if this.editing_capture {
                        this.editing_capture = false;
                    } else {
                        this.editing_capture = true;
                        let t = text_edit.clone();
                        this.capture_edit_input.update(cx, |i, cx| i.set_text(&t, cx));
                    }
                    cx.notify();
                }),
            )
        };

        let delete_btn = {
            let text_del = e.text.clone();
            let ts_del = ts.clone();
            widgets::small_btn(
                "capture-delete",
                "Delete",
                BtnKind::DangerGhost,
                p,
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.selected_capture = None;
                    this.editing_capture = false;
                    this.svc.delete_history_entry(&ts_del, &text_del);
                    cx.notify();
                }),
            )
        };

        let header = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_wrap()
                    .child(badge_soft(source_label(&e.source), color))
                    .child(badge_soft(history::action_label(&e.action), p.muted_fg))
                    .when(e.favorite, |d| d.child(badge_soft("Starred", p.warning)))
                    .child(widgets::text(e.timestamp.clone(), 12.0, p.muted_fg)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_wrap()
                    .child(star_btn)
                    .child(copy_btn)
                    .child(edit_btn)
                    .child(delete_btn),
            );

        let text_block: Div = if self.editing_capture {
            let ts_save = ts.clone();
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(self.capture_edit_input.clone())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(widgets::small_btn(
                            "capture-save-edit",
                            "Save changes",
                            BtnKind::Primary,
                            p,
                            cx.listener(move |this, _: &ClickEvent, _, cx| {
                                let new_text = this.capture_edit_input.read(cx).content().to_string();
                                if !new_text.trim().is_empty() {
                                    this.svc.update_history_entry(&ts_save, &new_text);
                                }
                                this.editing_capture = false;
                                cx.notify();
                            }),
                        ))
                        .child(widgets::text(
                            "Saved to Captures immediately.",
                            11.5,
                            p.muted_fg,
                        )),
                )
        } else {
            widgets::card(p).child(
                div()
                    .text_size(px(15.))
                    .line_height(px(25.))
                    .text_color(rgb(p.fg))
                    .child(e.text.clone()),
            )
        };

        let mut meta_card = widgets::card_tight(p)
            .child(widgets::kv("Captured", e.timestamp.clone(), p))
            .child(widgets::kv("Source", source_label(&e.source), p))
            .child(widgets::kv("Action", history::action_label(&e.action), p))
            .child(widgets::kv("Language", meta_label, p))
            .child(widgets::kv(
                "Starred",
                if e.favorite { "Yes" } else { "No" },
                p,
            ));
        if e.confidence > 0.0 {
            meta_card = meta_card.child(widgets::kv(
                "Confidence",
                format!("{:.0}%", e.confidence * 100.0),
                p,
            ));
        }

        let mut scroll = div()
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .max_w(px(760.))
            .w_full()
            .child(header)
            .child(text_block)
            .child(meta_card);

        if let Some(audio) = &e.audio_path {
            let path = audio.clone();
            let path_folder = audio.clone();
            let audio_card = widgets::card(p)
                .child(widgets::section_title("Saved recording", p))
                .child(widgets::text(
                    "The audio for this capture was kept on this PC. Only this app deletes it, and only when you delete the capture.",
                    12.0,
                    p.muted_fg,
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(widgets::small_btn(
                            "capture-play-audio",
                            "Play recording",
                            BtnKind::Secondary,
                            p,
                            cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.svc.play_recording(&path);
                                cx.notify();
                            }),
                        ))
                        .child(widgets::small_btn(
                            "capture-open-audio",
                            "Show file",
                            BtnKind::Ghost,
                            p,
                            cx.listener(move |_, _: &ClickEvent, _, _| {
                                crate::inject::open_folder(&path_folder);
                            }),
                        )),
                );
            scroll = scroll.child(audio_card);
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
                    .child(scroll),
            )
    }

    pub fn render_captures(&mut self, cx: &mut Context<Self>) -> Div {
        let p = self.palette;
        let filtered = filter_captures(&self.history, &self.search_query, self.captures_starred_only);
        let (start, end, page_count) =
            page_slice_range(filtered.len(), self.captures_page, CAPTURES_PAGE_SIZE);
        let current_page = self.captures_page.min(page_count.saturating_sub(1));
        self.captures_page = current_page;

        let selected_entry = self.selected_capture.as_ref().and_then(|sel| {
            self.history.iter().find(|h| &h.ts == sel).cloned()
        });

        let starred_only = self.captures_starred_only;
        let toolbar = div()
            .flex()
            .flex_col()
            .gap_3()
            .px_6()
            .py_3()
            .flex_none()
            .border_b_1()
            .border_color(rgb(p.border))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .flex_1()
                            .min_w(px(0.))
                            .child(div().w(px(280.)).child(self.search_input.clone()))
                            .child(widgets::text(
                                format!("{} of {} captures", filtered.len(), self.history.len()),
                                12.0,
                                p.muted_fg,
                            )),
                    )
                    .child({
                        if self.history.iter().all(|e| !e.favorite) && self.history.is_empty() {
                            div()
                        } else if self.history.is_empty() {
                            div()
                        } else if self.confirm_clear_history {
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(widgets::text(
                                    "Clear all unstarred captures? Starred ones stay.",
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
                                        this.editing_capture = false;
                                        this.svc.clear_history();
                                        this.push_local_toast(
                                            "Captures cleared",
                                            "Unstarred captures were removed. Starred captures were kept.",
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
                                "Clear unstarred",
                                BtnKind::DangerGhost,
                                &p,
                                cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.confirm_clear_history = true;
                                    cx.notify();
                                }),
                            )
                        }
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        widgets::small_btn(
                            "captures-filter-all",
                            "All",
                            if starred_only { BtnKind::Ghost } else { BtnKind::Secondary },
                            &p,
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.captures_starred_only = false;
                                this.captures_page = 0;
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        widgets::small_btn(
                            "captures-filter-starred",
                            "Starred only",
                            if starred_only { BtnKind::Primary } else { BtnKind::Ghost },
                            &p,
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.captures_starred_only = true;
                                this.captures_page = 0;
                                cx.notify();
                            }),
                        ),
                    ),
            );

        let mut rows = div().flex().flex_col();
        if filtered.is_empty() {
            rows = rows.child(widgets::empty_state(
                "No captures",
                if self.history.is_empty() {
                    "Nothing here yet"
                } else {
                    "No matches"
                },
                if self.history.is_empty() {
                    "Transcriptions you make will be saved here automatically."
                } else {
                    "Try a different search, turn off Starred only, or clear the search box."
                },
                &p,
            ));
        } else {
            for e in &filtered[start..end] {
                let key = e.ts.clone();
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
                        this.editing_capture = false;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(badge_soft(source_label(&e.source), color))
                            .when(e.favorite, |d| {
                                d.child(div().text_size(px(12.)).text_color(rgb(p.warning)).child("★"))
                            })
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(rgb(p.muted_fg))
                                    .child(history::action_label(&e.action)),
                            )
                            .when(e.audio_path.is_some(), |d| {
                                d.child(badge_soft("Audio", p.info))
                            })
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
                rows = rows.child(row);
            }
        }

        let list_col = div()
            .flex()
            .flex_col()
            .w(px(350.))
            .flex_none()
            .h_full()
            .border_r_1()
            .border_color(rgb(p.border))
            .child(
                div()
                    .id("captures-list")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .track_scroll(&self.captures_scroll)
                    .child(rows),
            )
            .when(page_count > 1 || filtered.len() > CAPTURES_PAGE_SIZE, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px_3()
                        .py_2()
                        .border_t_1()
                        .border_color(rgb(p.border))
                        .child(widgets::small_btn(
                            "captures-prev-page",
                            "Prev",
                            BtnKind::Ghost,
                            &p,
                            cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.captures_page = this.captures_page.saturating_sub(1);
                                cx.notify();
                            }),
                        ))
                        .child(widgets::text(
                            format!("Page {} of {page_count}", current_page + 1),
                            12.0,
                            p.muted_fg,
                        ))
                        .child(widgets::small_btn(
                            "captures-next-page",
                            "Next",
                            BtnKind::Ghost,
                            &p,
                            cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.captures_page += 1;
                                cx.notify();
                            }),
                        )),
                )
            });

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
                        "Click a capture on the left to read, edit, star or play its recording.",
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
            favorite: false,
            audio_path: None,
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

    #[test]
    fn starred_filter_and_pagination_math() {
        let mut a = entry("starred one", "mic", "en");
        a.favorite = true;
        let list = vec![a, entry("plain one", "mic", "en")];
        assert_eq!(filter_captures(&list, "", true).len(), 1);
        assert_eq!(filter_captures(&list, "plain", true).len(), 0);

        assert_eq!(page_slice_range(0, 0, 40), (0, 0, 1));
        assert_eq!(page_slice_range(100, 0, 40), (0, 40, 3));
        assert_eq!(page_slice_range(100, 1, 40), (40, 80, 3));
        assert_eq!(page_slice_range(100, 2, 40), (80, 100, 3));
        // Out-of-range page clamps to the last page.
        assert_eq!(page_slice_range(100, 99, 40), (80, 100, 3));
    }
}
