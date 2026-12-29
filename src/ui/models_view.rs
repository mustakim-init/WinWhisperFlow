use gpui::{div, prelude::*, px, rgb, ClickEvent, Context, Div, FontWeight};

use super::app::AppView;
use super::theme::Palette;
use super::widgets::{self, badge_soft, BtnKind};
use crate::models::ModelInfo;
use crate::paths;

impl AppView {
    fn render_model_row(&mut self, m: &ModelInfo, p: &Palette, cx: &mut Context<Self>) -> Div {
        let id = m.name.clone();
        let downloading = self.downloads.get(&id).cloned();
        let confirming = self.confirm_delete_model.as_deref() == Some(id.as_str());
        let any_loading = self.model_state.loading;

        let mut badges = div().flex().items_center().gap_2().flex_wrap();
        if m.loaded {
            badges = badges.child(badge_soft("Active", p.success));
        } else if m.downloaded {
            badges = badges.child(badge_soft("Ready", p.accent));
        }
        if m.recommended && !m.loaded {
            badges = badges.child(badge_soft("Recommended", p.warning));
        }
        if m.custom {
            badges = badges.child(badge_soft("Custom", p.info));
        }
        if !m.custom {
            badges = badges.child(badge_soft(m.family_label.clone(), p.info));
        }
        badges = badges.child(badge_soft(paths::format_bytes(m.size), p.muted_fg));

        let info_col = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .flex_1()
            .min_w(px(0.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        widgets::text(m.display_name.clone(), 14.0, p.fg)
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(badges),
            )
            .child(widgets::text(m.note.clone(), 12.0, p.muted_fg));

        let mut actions = div().flex().items_center().gap_2().flex_none();

        if let Some(dl) = &downloading {
            let pct = if dl.total > 0 {
                (dl.downloaded as f64 / dl.total as f64 * 100.0).min(100.0)
            } else {
                0.0
            };
            let id_cancel = id.clone();
            let dl_line = div()
                .flex()
                .flex_col()
                .gap_1()
                .w_full()
                .pt_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(widgets::text(
                            format!(
                                "{} / {} · {:.1} MB/s",
                                paths::format_bytes(dl.downloaded),
                                paths::format_bytes(dl.total),
                                dl.speed
                            ),
                            11.5,
                            p.muted_fg,
                        ))
                        .child(widgets::text(format!("{pct:.0}%"), 11.5, p.accent)),
                )
                .child(widgets::progress_bar((pct / 100.0) as f32, p));
            let cancel_btn = widgets::small_btn(
                format!("dl-cancel-{id}"),
                "Pause",
                BtnKind::DangerGhost,
                p,
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.svc.cancel_download(&id_cancel);
                    cx.notify();
                }),
            );
            let row = div()
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .child(info_col)
                .child(actions.child(cancel_btn));
            return widgets::card_tight(p).child(row).child(dl_line);
        }

        if m.downloaded {
            if !m.loaded {
                let id_load = id.clone();
                actions = actions.child(widgets::small_btn(
                    format!("load-{id}"),
                    if any_loading { "Loading..." } else { "Load" },
                    BtnKind::Primary,
                    p,
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.svc.load_model(&id_load);
                        cx.notify();
                    }),
                ));
            }
            {
                let id_verify = id.clone();
                actions = actions.child(widgets::small_btn(
                    format!("verify-{id}"),
                    "Verify",
                    BtnKind::Secondary,
                    p,
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.svc.verify_model(&id_verify);
                        cx.notify();
                    }),
                ));
            }
            if !m.custom {
                let id_repair = id.clone();
                actions = actions.child(widgets::small_btn(
                    format!("repair-{id}"),
                    "Repair",
                    BtnKind::Ghost,
                    p,
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.svc.repair_model(&id_repair);
                        cx.notify();
                    }),
                ));
            }
            if confirming {
                let id_del = id.clone();
                actions = actions
                    .child(widgets::text("Delete?", 12.0, p.fg))
                    .child(widgets::small_btn(
                        format!("del-yes-{id}"),
                        "Yes",
                        BtnKind::Danger,
                        p,
                        cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.confirm_delete_model = None;
                            this.svc.delete_model(&id_del);
                            cx.notify();
                        }),
                    ))
                    .child(widgets::small_btn(
                        format!("del-no-{id}"),
                        "No",
                        BtnKind::Ghost,
                        p,
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.confirm_delete_model = None;
                            cx.notify();
                        }),
                    ));
            } else {
                let id_confirm = id.clone();
                actions = actions.child(widgets::small_btn(
                    format!("del-{id}"),
                    "Delete",
                    BtnKind::DangerGhost,
                    p,
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.confirm_delete_model = Some(id_confirm.clone());
                        cx.notify();
                    }),
                ));
            }
        } else {
            let id_dl = id.clone();
            actions = actions.child(widgets::small_btn(
                format!("download-{id}"),
                "Download",
                if m.recommended {
                    BtnKind::Primary
                } else {
                    BtnKind::Secondary
                },
                p,
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.svc.download_model(&id_dl);
                    cx.notify();
                }),
            ));
        }

        let row = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .child(info_col)
            .child(actions);
        let mut card = widgets::card_tight(p).child(row);
        if let Some((ok, msg)) = self.verify_results.get(&id) {
            card = card.child(widgets::text(
                msg.clone(),
                11.5,
                if *ok { p.success } else { p.destructive },
            ));
        }
        card
    }

    pub fn render_models(&mut self, cx: &mut Context<Self>) -> Div {
        let p = self.palette;
        let all: Vec<ModelInfo> = self.models.clone();
        let mut col = div().flex().flex_col().gap_3().w_full();

        if self.model_state.loading {
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .p_4()
                    .rounded_xl()
                    .bg(rgb(p.accent).opacity(0.12))
                    .border_1()
                    .border_color(rgb(p.accent).opacity(0.35))
                    .child(widgets::text("Loading model...", 13.0, p.fg)),
            );
        }
        if let Some(err) = &self.model_state.error {
            if !self.model_state.loading {
                col = col.child(
                    div()
                        .p_4()
                        .rounded_xl()
                        .bg(rgb(p.destructive).opacity(0.12))
                        .border_1()
                        .border_color(rgb(p.destructive).opacity(0.4))
                        .child(widgets::text(err.clone(), 12.5, p.destructive)),
                );
            }
        }

        // Language- and memory-aware suggestion.
        let rec = crate::models::recommend_for_language(
            &self.settings.language,
            self.hardware.total_ram,
        );
        let rec_name = crate::models::display_name(rec.model_id);
        let rec_row = all.iter().find(|m| m.name == rec.model_id);
        let rec_downloaded = rec_row.map(|m| m.downloaded).unwrap_or(false);
        let rec_loaded = rec_row.map(|m| m.loaded).unwrap_or(false);
        let mut rec_card = widgets::card_tight(&p)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(widgets::bold(format!("Recommended: {rec_name}"), 13.5, p.fg))
                    .when(rec_loaded, |d| d.child(badge_soft("Active", p.success)))
                    .when(rec_downloaded && !rec_loaded, |d| d.child(badge_soft("Ready", p.accent))),
            )
            .child(widgets::text(rec.reason.clone(), 12.0, p.muted_fg));
        if !rec_downloaded {
            let id_dl = rec.model_id.to_string();
            rec_card = rec_card.child(widgets::small_btn(
                "models-rec-download",
                "Download recommended",
                BtnKind::Primary,
                &p,
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.svc.download_model(&id_dl);
                    cx.notify();
                }),
            ));
        } else if !rec_loaded {
            let id_load = rec.model_id.to_string();
            rec_card = rec_card.child(widgets::small_btn(
                "models-rec-load",
                "Use this model",
                BtnKind::Primary,
                &p,
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.svc.load_model(&id_load);
                    cx.notify();
                }),
            ));
        }
        col = col.child(rec_card);

        let store_path = paths::models_root().to_string_lossy().to_string();
        col = col.child(
            widgets::card_tight(&p).child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .flex_1()
                            .min_w(px(0.))
                            .child(
                                widgets::text("Storage", 13.0, p.fg)
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(
                                widgets::text(store_path, 11.5, p.muted_fg)
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis(),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .flex_none()
                            .child(widgets::small_btn(
                                "models-open-folder",
                                "Open",
                                BtnKind::Secondary,
                                &p,
                                cx.listener(|this, _: &ClickEvent, _, _| {
                                    this.svc.open_directory("models");
                                }),
                            ))
                            .child(widgets::small_btn(
                                "models-change-folder",
                                "Move",
                                BtnKind::Secondary,
                                &p,
                                cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.svc.pick_directory("models");
                                    cx.notify();
                                }),
                            ))
                            .child(widgets::small_btn(
                                "models-import-gguf",
                                "Add GGUF file",
                                BtnKind::Secondary,
                                &p,
                                cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.svc.import_model_dialog();
                                    cx.notify();
                                }),
                            ))
                            .child(widgets::small_btn(
                                "models-refresh",
                                "Refresh",
                                BtnKind::Ghost,
                                &p,
                                cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.svc.refresh_models();
                                    cx.notify();
                                }),
                            )),
                    ),
            ),
        );

        // Group the catalog by model family: Whisper first, then the other
        // families Handy also offers (Parakeet, Moonshine, Canary, SenseVoice).
        let families = [
            ("whisper", "Whisper"),
            ("parakeet", "Parakeet"),
            ("moonshine", "Moonshine"),
            ("canary", "Canary"),
            ("sensevoice", "SenseVoice"),
        ];
        for (key, title) in families {
            let group: Vec<&ModelInfo> = all.iter().filter(|m| !m.custom && m.family == key).collect();
            if group.is_empty() {
                continue;
            }
            let hint = if key == "whisper" {
                "Any language · GPU (CUDA / Vulkan) or CPU".to_string()
            } else {
                format!("{} model · GPU (CUDA / Vulkan) or CPU", title)
            };
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pt_2()
                    .child(widgets::section_title(title, &p))
                    .child(widgets::text(hint, 11.5, p.muted_fg)),
            );
            for m in group {
                col = col.child(self.render_model_row(m, &p, cx));
            }
        }

        let custom: Vec<&ModelInfo> = all.iter().filter(|m| m.custom).collect();
        if !custom.is_empty() {
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pt_2()
                    .child(widgets::section_title("Custom models", &p))
                    .child(widgets::text("Imported GGUF files", 11.5, p.muted_fg)),
            );
            for m in custom {
                col = col.child(self.render_model_row(m, &p, cx));
            }
        }

        if all.is_empty() {
            col = col.child(widgets::text("Scanning...", 12.5, p.muted_fg));
        }

        col = col.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .pt_2()
                .child(widgets::section_title("Music tools", &p))
                .child(widgets::text("ONNX · MDX-Net", 11.5, p.muted_fg)),
        );
        col = col.child(self.render_separator_row(&p, cx));

        super::app::page_scroll("scroll-models", col)
    }

    fn render_separator_row(&mut self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let id = crate::models::SEPARATOR_ID;
        let downloaded = self.vocals_ready;
        let downloading = self.downloads.get(id).cloned();
        let confirming = self.confirm_delete_model.as_deref() == Some(id);

        let mut badges = div().flex().items_center().gap_2().flex_wrap();
        if downloaded {
            badges = badges.child(badge_soft("Installed", p.success));
        }
        badges = badges.child(badge_soft(
            paths::format_bytes(crate::models::SEPARATOR_SIZE),
            p.muted_fg,
        ));

        let info_col = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .flex_1()
            .min_w(px(0.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        widgets::text("Vocal Separator (MDX-Net)", 14.0, p.fg)
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(badges),
            )
            .child(widgets::text(
                "Splits voice from music for the Music tab. UVR-MDX-NET-Voc_FT, runs locally on ONNX Runtime.",
                12.0,
                p.muted_fg,
            ));

        if let Some(dl) = &downloading {
            let pct = if dl.total > 0 {
                (dl.downloaded as f64 / dl.total as f64 * 100.0).min(100.0)
            } else {
                0.0
            };
            let dl_line = div()
                .flex()
                .flex_col()
                .gap_1()
                .w_full()
                .pt_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(widgets::text(
                            format!(
                                "{} / {} · {:.1} MB/s",
                                paths::format_bytes(dl.downloaded),
                                paths::format_bytes(dl.total),
                                dl.speed
                            ),
                            11.5,
                            p.muted_fg,
                        ))
                        .child(widgets::text(format!("{pct:.0}%"), 11.5, p.accent)),
                )
                .child(widgets::progress_bar((pct / 100.0) as f32, p));
            let cancel_btn = widgets::small_btn(
                "dl-cancel-vocals",
                "Cancel",
                BtnKind::DangerGhost,
                p,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.svc.cancel_download("vocals");
                    cx.notify();
                }),
            );
            let row = div()
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .child(info_col)
                .child(div().flex().items_center().gap_2().child(cancel_btn));
            return widgets::card_tight(p).child(row).child(dl_line);
        }

        let mut actions = div().flex().items_center().gap_2().flex_none();
        if downloaded {
            if confirming {
                actions = actions
                    .child(widgets::text("Delete?", 12.0, p.fg))
                    .child(widgets::small_btn(
                        "del-yes-vocals",
                        "Yes",
                        BtnKind::Danger,
                        p,
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.confirm_delete_model = None;
                            this.svc.delete_model("vocals");
                            cx.notify();
                        }),
                    ))
                    .child(widgets::small_btn(
                        "del-no-vocals",
                        "No",
                        BtnKind::Ghost,
                        p,
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.confirm_delete_model = None;
                            cx.notify();
                        }),
                    ));
            } else {
                actions = actions.child(widgets::small_btn(
                    "del-vocals",
                    "Delete",
                    BtnKind::DangerGhost,
                    p,
                    cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.confirm_delete_model = Some("vocals".into());
                        cx.notify();
                    }),
                ));
            }
        } else {
            actions = actions.child(widgets::small_btn(
                "download-vocals",
                "Download",
                BtnKind::Primary,
                p,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.svc.download_model("vocals");
                    cx.notify();
                }),
            ));
        }
        let row = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .child(info_col)
            .child(actions);
        widgets::card_tight(p).child(row)
    }
}
