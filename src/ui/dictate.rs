use gpui::{div, prelude::*, px, rgb, ClickEvent, Context, Div, FontWeight, SharedString};
use serde_json::{json, Value};

use super::app::{format_hotkey, profile_default_json, AppView, DictateTab};
use super::theme::Palette;
use super::widgets::{self, badge_soft, BtnKind};

impl AppView {
    pub fn push_local_toast(
        &mut self,
        title: &str,
        message: &str,
        variant: &str,
        cx: &mut Context<Self>,
    ) {
        self.toast_seq += 1;
        self.toasts.push(super::app::Toast {
            id: self.toast_seq,
            title: title.into(),
            message: message.into(),
            variant: variant.into(),
            created: std::time::Instant::now(),
        });
        if self.toasts.len() > 5 {
            let excess = self.toasts.len() - 5;
            self.toasts.drain(0..excess);
        }
        cx.notify();
    }

    pub fn profile_num(&self, key: &str) -> f64 {
        let pr = &self.settings.voice_profile;
        match key {
            "temperature" => pr.temperature,
            "no_speech_threshold" => pr.no_speech_threshold,
            "log_prob_threshold" => pr.log_prob_threshold,
            "compression_ratio_threshold" => pr.compression_ratio_threshold,
            _ => 0.0,
        }
    }

    pub fn profile_bool(&self, key: &str) -> bool {
        let pr = &self.settings.voice_profile;
        match key {
            "condition_on_previous_text" => pr.condition_on_previous_text,
            _ => false,
        }
    }

    pub fn set_profile_num(&mut self, key: &str, value: f64, cx: &mut Context<Self>) {
        let v: Value = json!((value * 100.0).round() / 100.0);
        self.set_tuning(key, v, cx);
    }

    fn tuning_stepper(
        &mut self,
        key: &'static str,
        label: &'static str,
        desc: &'static str,
        step: f64,
        min: f64,
        max: f64,
        decimals: usize,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let cur = self.profile_num(key);
        let display = format!("{:.*}", decimals, cur);
        let dec = cx.listener(move |this, _: &ClickEvent, _, cx| {
            let next = (this.profile_num(key) - step).clamp(min, max);
            this.set_profile_num(key, next, cx);
        });
        let inc = cx.listener(move |this, _: &ClickEvent, _, cx| {
            let next = (this.profile_num(key) + step).clamp(min, max);
            this.set_profile_num(key, next, cx);
        });
        widgets::row_setting(label, desc, p, widgets::stepper(key, display, p, dec, inc))
    }

    fn tuning_toggle(
        &mut self,
        key: &'static str,
        label: &'static str,
        desc: &'static str,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let current = self.profile_bool(key);
        let on_click = cx.listener(move |this, _: &ClickEvent, _, cx| {
            let next = !this.profile_bool(key);
            this.set_tuning(key, json!(next), cx);
        });
        widgets::row_setting(label, desc, p, widgets::toggle_switch(key, current, p, on_click))
    }

    pub fn render_tuning(&mut self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let col = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pb_2()
                    .child(widgets::section_title("Recognition tuning", p))
                    .child(widgets::small_btn(
                        "tuning-reset",
                        "Reset",
                        BtnKind::Ghost,
                        p,
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.svc.save_profile(&profile_default_json());
                            this.reload_settings(cx);
                            this.sync_hotwords(cx);
                            cx.notify();
                        }),
                    )),
            )
            .child(self.tuning_stepper(
                "temperature",
                "Temperature",
                "0 = most consistent. Higher = more varied.",
                0.1,
                0.0,
                1.0,
                1,
                p,
                cx,
            ))
            .child(widgets::divider(p))
            .child(self.tuning_stepper(
                "no_speech_threshold",
                "Silence sensitivity",
                "Higher skips quiet audio more aggressively.",
                0.05,
                0.0,
                1.0,
                2,
                p,
                cx,
            ))
            .child(widgets::divider(p))
            .child(self.tuning_stepper(
                "log_prob_threshold",
                "Confidence threshold",
                "Lower keeps less confident words.",
                0.1,
                -10.0,
                0.0,
                1,
                p,
                cx,
            ))
            .child(widgets::divider(p))
            .child(self.tuning_stepper(
                "compression_ratio_threshold",
                "Repetition limit",
                "Lower cuts repeating loops sooner.",
                0.1,
                0.0,
                10.0,
                1,
                p,
                cx,
            ))
            .child(widgets::divider(p))
            .child(self.tuning_toggle(
                "condition_on_previous_text",
                "Use previous text as context",
                "Improves flow across sentences.",
                p,
                cx,
            ))
            .child(widgets::divider(p))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .pt_2()
                    .child(widgets::bold("Hotwords", 13.0, p.fg))
                    .child(widgets::text(
                        "Names or terms to favor, separated by commas.",
                        12.0,
                        p.muted_fg,
                    ))
                    .child(self.hotwords_input.clone()),
            );

        widgets::card(p).child(col)
    }

    fn render_mic_panel(&mut self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let listening = self.listening;
        let transcribing = self.transcribing;
        let level = self.audio_level.clamp(0.0, 1.0);
        let phone_recording = self.phone.recording;
        let model_loaded = self.model_state.model_id.is_some();
        let loading = self.model_state.loading;
        let has_any_model = self.models.iter().any(|m| m.downloaded);

        let state_text = if phone_recording {
            "Phone mic is recording. Finish on your phone.".to_string()
        } else if listening {
            "Listening — press Stop or your hotkey when done.".to_string()
        } else if transcribing {
            "Transcribing...".to_string()
        } else if loading {
            "Loading model...".to_string()
        } else if !model_loaded && self.model_state.standby {
            "Model resting to save RAM. Press Speak to wake it.".to_string()
        } else if !has_any_model {
            "Download a speech model from Models to start.".to_string()
        } else {
            format!(
                "Press {} or tap the mic",
                format_hotkey(self.settings.hotkey_chord.as_deref())
            )
        };
        let state_color = if phone_recording || listening || transcribing {
            p.warning
        } else {
            p.muted_fg
        };

        let mic_click = cx.listener(|this, _: &ClickEvent, _, _cx| {
            this.svc.toggle_listening();
        });
        let mic_bg = if listening { p.destructive } else { p.accent };

        // Center-symmetric audio visualizer bars inspired by Voicebox / Hex
        let mut meter = div()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(4.))
            .h(px(44.));
        let bar_count = 25usize;
        let center_idx = (bar_count / 2) as f32;
        for i in 0..bar_count {
            let dist = ((i as f32) - center_idx).abs() / center_idx;
            let falloff = (1.0 - dist * 0.72).max(0.2);
            let active = listening && level > 0.02;
            let h = if active {
                (6.0 + level * 34.0 * falloff + (((i * 7) % 5) as f32) * level * 1.4).min(40.0)
            } else {
                5.0 + (1.0 - dist) * 3.0
            };
            let color = if active { p.fg } else { p.border };
            meter = meter.child(div().w(px(3.)).h(px(h)).rounded_full().bg(rgb(color)));
        }

        let mic_button = div()
            .id("mic-toggle")
            .flex()
            .items_center()
            .justify_center()
            .size(px(62.))
            .rounded_full()
            .bg(rgb(mic_bg))
            .text_color(rgb(p.accent_fg))
            .cursor_pointer()
            .hover(|s| s.opacity(0.86))
            .on_click(mic_click)
            .child(super::icons::icon(
                if listening {
                    super::icons::STOP
                } else {
                    super::icons::MIC
                },
                26.0,
                p.accent_fg,
            ));
        let mut center = div()
            .flex()
            .flex_col()
            .items_center()
            .gap_4()
            .py(px(18.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(88.))
                    .rounded_full()
                    .bg(rgb(p.card))
                    .border_1()
                    .border_color(if listening {
                        rgb(p.destructive).opacity(0.55)
                    } else {
                        rgb(p.border)
                    })
                    .child(mic_button),
            )
            .child(meter)
            .child(
                div()
                    .text_size(px(13.))
                    .line_height(px(19.))
                    .text_color(rgb(state_color))
                    .text_align(gpui::TextAlign::Center)
                    .child(state_text),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(p.muted_fg))
                    .child(if listening { "Tap the button to stop" } else { "Tap the button to start" }),
            );

        if listening {
            center = center.child(widgets::small_btn(
                "mic-cancel",
                "Cancel",
                BtnKind::Ghost,
                p,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.svc.cancel_recording();
                    cx.notify();
                }),
            ));
        } else if !has_any_model {
            center = center.child(widgets::small_btn(
                "go-models",
                "Open Models",
                BtnKind::Primary,
                p,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.view = super::app::View::Models;
                    cx.notify();
                }),
            ));
        }

        widgets::card(p).items_center().child(center)
    }

    fn render_last_transcription(&mut self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let text = self.last_transcription.clone();
        let meta = self.last_meta.clone();
        let has_text = !text.is_empty();
        let mut col = div().flex().flex_col().gap_3().flex_1().min_w(px(0.));
        let mut head = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .child(widgets::section_title("Latest result", p));
        if !meta.is_empty() {
            head = head.child(badge_soft(meta.clone(), p.accent));
        }
        col = col.child(head);
        if has_text {
            col = col
                .child(
                    div()
                        .w_full()
                        .text_size(px(14.5))
                        .child(self.edit_input.clone()),
                )
                .child(widgets::text(
                    "You can edit this text here. Changes are saved to Captures.",
                    11.5,
                    p.muted_fg,
                ));
        } else if !meta.is_empty() {
            col = col.child(widgets::text(meta.clone(), 13.0, p.muted_fg));
        } else {
            col = col.child(widgets::text(
                "Your latest transcription will appear here.",
                13.0,
                p.muted_fg,
            ));
        }
        let mut actions = div().flex().items_center().gap_2();
        if has_text {
            actions = actions
                .child(widgets::small_btn(
                    "transcription-copy",
                    "Copy",
                    BtnKind::Secondary,
                    p,
                    cx.listener(|this, _: &ClickEvent, _, cx| {
                        let edited = this.edit_input.read(cx).content().to_string();
                        let text = if edited.trim().is_empty() {
                            this.last_transcription.clone()
                        } else {
                            edited
                        };
                        if !text.is_empty() {
                            this.svc.copy_text(&text);
                            this.push_local_toast("Copied", "Copied to clipboard.", "success", cx);
                        }
                    }),
                ))
                .child(widgets::small_btn(
                    "transcription-history",
                    "Captures",
                    BtnKind::Ghost,
                    p,
                    cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.view = super::app::View::Captures;
                        cx.notify();
                    }),
                ));
        }
        col = col.child(actions);
        widgets::card(p).child(col)
    }

    fn render_file_panel(&mut self, p: &Palette, cx: &mut Context<Self>, music: bool) -> Div {
        let busy = self.file_busy;
        let tag = if music { "music" } else { "file" };

        let browse = cx.listener(|this, _: &ClickEvent, _, cx| {
            if let Some(path) = rfd::FileDialog::new()
                .set_title("Select an audio or video file")
                .add_filter(
                    "Media files",
                    &["wav", "mp3", "m4a", "flac", "ogg", "aac", "aiff", "mp4", "mkv", "mov", "m4v"],
                )
                .pick_file()
            {
                let text = path.to_string_lossy().to_string();
                this.file_input.update(cx, |i, cx| i.set_text(&text, cx));
                cx.notify();
            }
        });
        let transcribe = cx.listener(move |this, _: &ClickEvent, _, cx| {
            let path = this.file_input.read(cx).content().trim().to_string();
            if path.is_empty() {
                this.push_local_toast(
                    "No file selected",
                    "Pick an audio or video file first.",
                    "warning",
                    cx,
                );
                return;
            }
            this.file = super::app::FileUi::default();
            this.svc.transcribe_file_with_mode(&path, music);
            cx.notify();
        });

        let title = if music {
            "Transcribe song lyrics"
        } else {
            "Transcribe audio or video"
        };
        let desc = if music {
            "Splits the voice from the music with MDX-Net, then transcribes the lyrics. Everything runs on this PC."
        } else {
            "WAV, MP3, M4A, FLAC, OGG, AAC, MP4, MKV — decoded on this PC in Rust."
        };

        let mut col = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(widgets::section_title(title, p))
                    .child(widgets::text(desc, 12.0, p.muted_fg)),
            );

        if music && !self.vocals_ready {
            let dl = self.downloads.get("vocals").cloned();
            let mut need = div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded_md()
                .bg(rgb(p.accent).opacity(0.08))
                .border_1()
                .border_color(rgb(p.accent).opacity(0.35))
                .child(widgets::text(
                    "One-time download: Vocal Separator (MDX-Net), about 64 MB.",
                    12.5,
                    p.fg,
                ));
            if let Some(dl) = dl {
                let pct = if dl.total > 0 {
                    (dl.downloaded as f64 / dl.total as f64 * 100.0).min(100.0)
                } else {
                    0.0
                };
                need = need
                    .child(widgets::progress_bar((pct / 100.0) as f32, p))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(widgets::text(
                                format!("Downloading... {pct:.0}%"),
                                12.0,
                                p.muted_fg,
                            ))
                            .child(widgets::small_btn(
                                "music-dl-cancel",
                                "Cancel",
                                BtnKind::DangerGhost,
                                p,
                                cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.svc.cancel_download("vocals");
                                    cx.notify();
                                }),
                            )),
                    );
            } else {
                need = need.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(widgets::small_btn(
                            "music-dl-separator",
                            "Download separator",
                            BtnKind::Primary,
                            p,
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.svc.download_model("vocals");
                                cx.notify();
                            }),
                        ))
                        .child(widgets::small_btn(
                            "music-open-models",
                            "Open Models",
                            BtnKind::Ghost,
                            p,
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.view = super::app::View::Models;
                                cx.notify();
                            }),
                        )),
                );
            }
            col = col.child(need);
        }

        col = col
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w(px(0.)).child(self.file_input.clone()))
                    .child(widgets::btn(
                        format!("{tag}-browse"),
                        "Browse",
                        BtnKind::Secondary,
                        p,
                        browse,
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(widgets::btn(
                        format!("{tag}-transcribe"),
                        if music { "Separate & transcribe" } else { "Transcribe" },
                        BtnKind::Primary,
                        p,
                        transcribe,
                    ))
                    .when(busy, |d| {
                        d.child(widgets::btn(
                            format!("{tag}-cancel"),
                            "Cancel",
                            BtnKind::DangerGhost,
                            p,
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.svc.cancel_file_transcribe();
                                cx.notify();
                            }),
                        ))
                    }),
            );

        if !self.file.status.is_empty() {
            let status = self.file.status.clone();
            let message = self.file.message.clone();
            let progress = self.file.progress as f32 / 100.0;
            let elapsed = self.file.elapsed;
            let file_name = self.file.file_name.clone();
            let color = match status.as_str() {
                "error" => p.destructive,
                "cancelled" => p.muted_fg,
                "done" => p.success,
                _ => p.accent,
            };
            let box_row = div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded_md()
                .bg(rgb(p.secondary))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(rgb(p.fg))
                                .font_weight(FontWeight::MEDIUM)
                                .flex_1()
                                .min_w(px(0.))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(if file_name.is_empty() {
                                    "File".to_string()
                                } else {
                                    file_name
                                }),
                        )
                        .child(widgets::text(
                            format!("{:.0}% · {:.1}s", self.file.progress, elapsed),
                            11.5,
                            p.muted_fg,
                        )),
                )
                .child(widgets::progress_bar(progress, p))
                .child(widgets::text(message, 12.0, color));
            col = col.child(box_row);
        }

        let drop_listener = cx.listener(move |this, paths: &gpui::ExternalPaths, _, cx| {
            let picked = paths
                .paths()
                .iter()
                .find(|p| crate::media::is_supported_media(p))
                .cloned();
            match picked {
                Some(path) => {
                    let text = path.to_string_lossy().to_string();
                    this.file_input.update(cx, |i, cx| i.set_text(&text, cx));
                    this.push_local_toast(
                        "File added",
                        "Press Transcribe to start.",
                        "success",
                        cx,
                    );
                }
                None => this.push_local_toast(
                    "Unsupported file",
                    "Drop an audio or video file (WAV, MP3, M4A, FLAC, OGG, MP4, MKV...).",
                    "warning",
                    cx,
                ),
            }
        });
        let card = widgets::card(p)
            .child(col)
            .child(widgets::text(
                "Tip: you can also drag and drop an audio or video file here.",
                11.5,
                p.muted_fg,
            ));
        div()
            .child(
                div()
                    .id(SharedString::from(format!("file-drop-{tag}")))
                    .on_drop(drop_listener)
                    .child(card),
            )
    }

    pub fn render_dictate(&mut self, cx: &mut Context<Self>) -> Div {
        let p = self.palette;
        let mut col = div().flex().flex_col().gap_4().w_full();

        let mut tabs_row = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .p(px(3.))
            .rounded(px(10.))
            .bg(rgb(p.sidebar))
            .border_1()
            .border_color(rgb(p.border))
            .w_full()
            .max_w(px(320.));
        for (tab, label) in [
            (DictateTab::Voice, "Voice"),
            (DictateTab::File, "File"),
            (DictateTab::Music, "Music"),
        ] {
            let active = self.dictation_tab == tab;
            let bg = if active { rgb(p.card) } else { rgb(p.sidebar).opacity(0.0) };
            let fg = if active { p.fg } else { p.muted_fg };
            let hover_fg = if active { p.fg } else { p.fg };
            tabs_row = tabs_row.child(
                div()
                    .id(format!("dict-tab-{label}"))
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_1()
                    .h(px(28.))
                    .rounded(px(7.))
                    .bg(bg)
                    .when(active, |d| d.border_1().border_color(rgb(p.border)))
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(fg))
                    .cursor_pointer()
                    .hover(move |s| s.text_color(rgb(hover_fg)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.dictation_tab = tab;
                        cx.notify();
                    }))
                    .child(label),
            );
        }
        col = col.child(tabs_row);

        if self.phone.recording {
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_3()
                    .rounded_md()
                    .bg(rgb(p.warning).opacity(0.12))
                    .border_1()
                    .border_color(rgb(p.warning).opacity(0.35))
                    .child(widgets::text(
                        "Phone mic is recording right now.",
                        12.5,
                        p.warning,
                    )),
            );
        }

        match self.dictation_tab {
            DictateTab::Voice => {
                col = col
                    .child(self.render_mic_panel(&p, cx))
                    .child(self.render_last_transcription(&p, cx));
            }
            DictateTab::File => {
                col = col
                    .child(self.render_file_panel(&p, cx, false))
                    .child(self.render_last_transcription(&p, cx));
            }
            DictateTab::Music => {
                col = col
                    .child(self.render_file_panel(&p, cx, true))
                    .child(self.render_last_transcription(&p, cx));
            }
        }

        let tuning_label = if self.tuning_open {
            "Hide tuning"
        } else {
            "Tuning"
        };
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .child(widgets::section_title("Recognition tuning", &p))
            .child(widgets::small_btn(
                "tuning-toggle",
                tuning_label,
                BtnKind::Secondary,
                &p,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.tuning_open = !this.tuning_open;
                    cx.notify();
                }),
            ));

        if self.tuning_open {
            col = col.child(self.render_tuning(&p, cx));
        } else {
            col = col.child(widgets::card_tight(&p).child(header));
        }

        super::app::page_scroll("scroll-dictate", col)
    }
}
