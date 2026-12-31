use gpui::{div, prelude::*, px, rgb, ClickEvent, Context, Div, FontWeight};
use serde_json::json;

use super::app::{
    format_hotkey, language_cycle_value, language_label, AppView, HotkeyField, SettingsTab,
};
use super::theme::Palette;
use super::widgets::{self, badge_soft, BtnKind};
use crate::models;
use crate::paths;
use crate::update;

const GITHUB_URL: &str = "https://github.com/mustakim-init/WinWhisperFlow";
const RELEASES_URL: &str = "https://github.com/mustakim-init/WinWhisperFlow/releases/latest";
const ISSUES_URL: &str = "https://github.com/mustakim-init/WinWhisperFlow/issues/new";

impl AppView {
    fn settings_toggle_row(
        &mut self,
        setting_key: &'static str,
        label: &'static str,
        desc: &'static str,
        current: bool,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let on_click = cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.set_global_setting(setting_key, json!(!current), cx);
        });
        widgets::row_setting(
            label,
            desc,
            p,
            widgets::toggle_switch(format!("toggle-{setting_key}"), current, p, on_click),
        )
    }

    fn render_option_group(
        &mut self,
        key: &'static str,
        options: Vec<(String, serde_json::Value)>,
        current: &serde_json::Value,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut group = div()
            .flex()
            .items_center()
            .gap_1()
            .p(px(3.))
            .rounded_lg()
            .bg(rgb(p.card))
            .border_1()
            .border_color(rgb(p.border));
        for (i, (label, val)) in options.into_iter().enumerate() {
            let active = &val == current;
            let bg = if active { p.accent } else { p.secondary };
            let fg = if active { p.accent_fg } else { p.muted_fg };
            let value = val.clone();
            group = group.child(
                div()
                    .id(format!("opt-{key}-{i}"))
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(28.))
                    .px_3()
                    .rounded_md()
                    .bg(rgb(bg))
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(fg))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.set_global_setting(key, value.clone(), cx);
                    }))
                    .child(label),
            );
        }
        group
    }

    fn render_hotkey_field(
        &mut self,
        field: HotkeyField,
        title: &'static str,
        desc: &'static str,
        value: Option<String>,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let capturing = self.hotkey_capture && self.hotkey_capture_field == field;
        let value_text = if capturing {
            self.hotkey_capture_display.clone()
        } else {
            match field {
                HotkeyField::Main => format_hotkey(value.as_deref()),
                _ => crate::hotkey::optional_chord_display(value.as_deref()),
            }
        };
        let mut controls = div().flex().items_center().gap_2();
        if capturing {
            controls = controls.child(widgets::small_btn(
                format!("hotkey-cancel-{title}"),
                "Cancel",
                BtnKind::Ghost,
                p,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.end_hotkey_capture(cx);
                }),
            ));
        } else {
            controls = controls.child(widgets::small_btn(
                format!("hotkey-change-{title}"),
                if field.is_main() { "Change hotkey" } else { "Set shortcut" },
                BtnKind::Secondary,
                p,
                cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.begin_hotkey_capture(field, window, cx);
                }),
            ));
            if field.is_main() {
                controls = controls.child(widgets::small_btn(
                    "hotkey-reset",
                    "Reset",
                    BtnKind::Ghost,
                    p,
                    cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.set_global_setting(
                            "hotkey_chord",
                            json!(crate::hotkey::default_chord_string()),
                            cx,
                        );
                    }),
                ));
            } else if value.is_some() {
                let key = field.setting_key();
                controls = controls.child(widgets::small_btn(
                    format!("hotkey-clear-{title}"),
                    "Clear",
                    BtnKind::Ghost,
                    p,
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.set_global_setting(key, serde_json::Value::Null, cx);
                    }),
                ));
            }
        }
        let field_box = div()
            .flex()
            .items_center()
            .justify_center()
            .h(px(34.))
            .px_4()
            .rounded_md()
            .bg(rgb(p.secondary))
            .border_1()
            .border_color(rgb(if capturing { p.accent } else { p.border }))
            .text_size(px(12.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(p.fg))
            .child(value_text);
        widgets::row_setting(
            title,
            desc,
            p,
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(field_box)
                .child(controls),
        )
    }

    fn render_unload_row(&mut self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let current = self.settings.model_unload_secs;
        let options: [(u64, &'static str); 4] = [(120, "2 min"), (300, "5 min"), (900, "15 min"), (0, "Never")];
        let mut group = div()
            .flex()
            .items_center()
            .gap_1()
            .p(px(3.))
            .rounded_lg()
            .bg(rgb(p.card))
            .border_1()
            .border_color(rgb(p.border));
        for (secs, label) in options {
            let active = current == secs;
            let bg = if active { p.accent } else { p.secondary };
            let fg = if active { p.accent_fg } else { p.muted_fg };
            group = group.child(
                div()
                    .id(format!("unload-secs-{secs}"))
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(28.))
                    .px_3()
                    .rounded_md()
                    .bg(rgb(bg))
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(fg))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.set_global_setting("model_unload_secs", json!(secs), cx);
                    }))
                    .child(label),
            );
        }
        widgets::row_setting(
            "Free memory when idle",
            "Unload the model after a quiet period; it reloads on next use.",
            p,
            group,
        )
    }

    fn render_general(&mut self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let mut col = div().flex().flex_col().gap_4().w_full();
        let theme = self.settings.theme.clone();

        let make_theme_btn =
            |value: &'static str, label: &'static str, p: &Palette, cx: &mut Context<Self>| {
                let active = theme == value;
                let bg = if active { p.accent } else { p.secondary };
                let fg = if active { p.accent_fg } else { p.muted_fg };
                div()
                    .id(format!("theme-{value}"))
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(32.))
                    .px_5()
                    .rounded_md()
                    .bg(rgb(bg))
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(fg))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.set_global_setting("theme", json!(value), cx);
                    }))
                    .child(label)
            };

        col = col.child(
            widgets::card(p)
                .child(widgets::section_title("Appearance", p))
                .child(widgets::row_setting(
                    "Theme",
                    "Choose the look of the app.",
                    p,
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .p(px(3.))
                        .rounded_lg()
                        .bg(rgb(p.card))
                        .border_1()
                        .border_color(rgb(p.border))
                        .child(make_theme_btn("dark", "Dark", p, cx))
                        .child(make_theme_btn("light", "Light", p, cx)),
                )),
        );

        col = col.child(
            widgets::card(p)
                .child(widgets::section_title("Behavior", p))
                .child(self.settings_toggle_row(
                    "startup",
                    if cfg!(target_os = "windows") {
                        "Start with Windows"
                    } else {
                        "Start when you sign in"
                    },
                    "Open automatically when you sign in.",
                    self.settings.start_on_boot,
                    p,
                    cx,
                ))
                .child(widgets::divider(p))
                .child(self.settings_toggle_row(
                    "auto_paste",
                    "Paste into the active app",
                    "Type the transcript at your cursor after dictating. Off = clipboard only.",
                    self.settings.auto_paste,
                    p,
                    cx,
                ))
                .child(widgets::divider(p))
                .child(self.settings_toggle_row(
                    "sfx",
                    "Sound effects",
                    "Play a short sound when recording starts and stops.",
                    self.settings.sfx,
                    p,
                    cx,
                ))
                .child(widgets::divider(p))
                .child(self.render_unload_row(p, cx)),
        );

        let mode_now = json!(self.settings.shortcut_mode);
        let threshold_now = json!(self.settings.hold_threshold_ms);
        let capturing = self.hotkey_capture;
        let mut shortcuts_card = widgets::card(p)
            .child(widgets::section_title("Shortcuts", p))
            .child(self.render_hotkey_field(
                HotkeyField::Main,
                "Dictation",
                "Start or stop recording your voice.",
                self.settings.hotkey_chord.clone(),
                p,
                cx,
            ))
            .child(widgets::divider(p))
            .child(self.render_hotkey_field(
                HotkeyField::PasteLast,
                "Paste last dictation",
                "Pastes your most recent capture into the app you are using now.",
                self.settings.paste_last_hotkey.clone(),
                p,
                cx,
            ))
            .child(widgets::divider(p))
            .child(self.render_hotkey_field(
                HotkeyField::Cancel,
                "Cancel recording",
                "Throw away the current recording without transcribing. Esc works while recording too.",
                self.settings.cancel_hotkey.clone(),
                p,
                cx,
            ))
            .child(widgets::divider(p))
            .child(widgets::row_setting(
                "Shortcut behaviour",
                "Toggle: press to start, press again to stop. Hold: record while held. Hold or tap: both.",
                p,
                self.render_option_group(
                    "shortcut_mode",
                    vec![
                        ("Toggle".into(), json!("toggle")),
                        ("Hold to talk".into(), json!("hold")),
                        ("Hold or tap".into(), json!("hold_or_toggle")),
                    ],
                    &mode_now,
                    p,
                    cx,
                ),
            ))
            .child(widgets::divider(p))
            .child(widgets::row_setting(
                "Hold threshold",
                "How long you hold before releasing stops the recording.",
                p,
                self.render_option_group(
                    "hold_threshold_ms",
                    vec![
                        ("200 ms".into(), json!(200)),
                        ("300 ms".into(), json!(300)),
                        ("500 ms".into(), json!(500)),
                    ],
                    &threshold_now,
                    p,
                    cx,
                ),
            ));
        if capturing {
            shortcuts_card = shortcuts_card.child(widgets::text(
                "Hold Ctrl, Alt, or Win together with a letter, digit, or F-key. Press Esc to cancel. Backspace clears optional shortcuts.",
                12.0,
                p.accent,
            ));
        }
        col = col.child(shortcuts_card);

        let paste_method_now = json!(self.settings.paste_method);
        let submit_key_now = json!(self.settings.submit_key);
        let paste_delay_now = json!(self.settings.paste_delay_ms);
        col = col.child(
            widgets::card(p)
                .child(widgets::section_title("Paste and clipboard", p))
                .child(widgets::row_setting(
                    "Paste method",
                    "Try Shift+Insert if Ctrl+V does not work in an app.",
                    p,
                    self.render_option_group(
                        "paste_method",
                        vec![
                            ("Ctrl+V".into(), json!("ctrl_v")),
                            ("Shift+Insert".into(), json!("shift_insert")),
                        ],
                        &paste_method_now,
                        p,
                        cx,
                    ),
                ))
                .child(widgets::divider(p))
                .child(self.settings_toggle_row(
                    "restore_clipboard",
                    "Keep my clipboard unchanged",
                    "Put your previous clipboard text back after pasting.",
                    self.settings.restore_clipboard,
                    p,
                    cx,
                ))
                .child(widgets::divider(p))
                .child(self.settings_toggle_row(
                    "auto_submit",
                    "Press a key after pasting",
                    "Send Enter (or Ctrl+Enter) after the text is typed.",
                    self.settings.auto_submit,
                    p,
                    cx,
                ))
                .when(self.settings.auto_submit, |d| {
                    d.child(widgets::row_setting(
                        "Submit key",
                        "Key pressed after pasting.",
                        p,
                        self.render_option_group(
                            "submit_key",
                            vec![
                                ("Enter".into(), json!("enter")),
                                ("Ctrl+Enter".into(), json!("ctrl_enter")),
                            ],
                            &submit_key_now,
                            p,
                            cx,
                        ),
                    ))
                })
                .child(widgets::row_setting(
                    "Paste delay",
                    "Pause before pasting. Increase it if text lands in the wrong place.",
                    p,
                    self.render_option_group(
                        "paste_delay_ms",
                        vec![
                            ("Fast".into(), json!(40)),
                            ("Normal".into(), json!(80)),
                            ("Slow".into(), json!(200)),
                        ],
                        &paste_delay_now,
                        p,
                        cx,
                    ),
                )),
        );

        col = col.child(self.render_updates_card(p, cx));

        col
    }

    fn render_updates_card(&mut self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let st = self.update.clone();
        let mut card = widgets::card(p)
            .child(widgets::section_title("Updates", p))
            .child(widgets::row_setting(
                "Current version",
                "Check for a newer release of WinWhisperFlow.",
                p,
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(badge_soft(
                        format!("v{}", update::CURRENT_VERSION),
                        p.muted_fg,
                    ))
                    .when(!st.checking && !st.downloading, |d| {
                        d.child(widgets::small_btn(
                            "update-check",
                            "Check for updates",
                            BtnKind::Secondary,
                            p,
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.update.checking = true;
                                this.update.error = None;
                                this.update.status.clear();
                                this.svc.check_for_updates();
                                cx.notify();
                            }),
                        ))
                    }),
            ));

        if st.checking {
            card = card.child(widgets::text("Checking for updates...", 12.5, p.muted_fg));
        }
        if st.status == "up_to_date" {
            card = card.child(widgets::text(
                "You are using the latest version.",
                12.5,
                p.success,
            ));
        }
        if st.status == "error" {
            card = card.child(widgets::text(
                format!(
                    "Could not check for updates: {}",
                    st.error.clone().unwrap_or_default()
                ),
                12.5,
                p.destructive,
            ));
        }
        if let Some(info) = &st.info {
            card = card.child(widgets::divider(p)).child(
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
                            .child(widgets::bold(
                                format!("Version {} is available", info.version),
                                13.0,
                                p.fg,
                            ))
                            .child(widgets::text(
                                "Download the update, then restart to finish installing.",
                                12.0,
                                p.muted_fg,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .when(!st.downloading && st.status != "ready", |d| {
                                d.child(widgets::small_btn(
                                    "settings-update-download",
                                    "Download update",
                                    BtnKind::Primary,
                                    p,
                                    cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.svc.download_update();
                                        cx.notify();
                                    }),
                                ))
                            })
                            .when(st.status == "ready", |d| {
                                d.child(widgets::small_btn(
                                    "settings-update-apply",
                                    "Restart & update",
                                    BtnKind::Success,
                                    p,
                                    cx.listener(|this, _: &ClickEvent, _, _| {
                                        this.svc.apply_update();
                                    }),
                                ))
                            }),
                    ),
            );
            if st.status == "downloading" || st.downloading {
                card = card.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(widgets::progress_bar(st.progress as f32 / 100.0, p))
                        .child(widgets::text(
                            format!("Downloading... {}%", st.progress),
                            12.0,
                            p.muted_fg,
                        )),
                );
            }
            if self.update_notes_open {
                let notes = if info.notes.trim().is_empty() {
                    "No release notes provided.".to_string()
                } else {
                    info.notes.clone()
                };
                card = card
                    .child(widgets::divider(p))
                    .child(widgets::text(notes, 12.0, p.muted_fg));
                card = card.child(widgets::small_btn(
                    "settings-update-notes-hide",
                    "Hide release notes",
                    BtnKind::Ghost,
                    p,
                    cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.update_notes_open = false;
                        cx.notify();
                    }),
                ));
            } else {
                card = card.child(widgets::small_btn(
                    "settings-update-notes",
                    "Show release notes",
                    BtnKind::Ghost,
                    p,
                    cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.update_notes_open = true;
                        cx.notify();
                    }),
                ));
            }
        }
        card
    }

    fn render_capture_options(&mut self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let level = self.mic_test_level.clamp(0.0, 1.0);
        let mut test_card = widgets::card(p)
            .child(widgets::section_title("Capture options", p))
            .child(self.settings_toggle_row(
                "vad_enabled",
                "Trim silence and shorten pauses",
                "Trims long quiet gaps before transcribing.",
                self.settings.vad_enabled,
                p,
                cx,
            ))
            .child(widgets::divider(p))
            .child(self.settings_toggle_row(
                "long_form_chunking",
                "Split long recordings at pauses",
                "Cuts recordings over 30 s at pauses and transcribes them in parts.",
                self.settings.long_form_chunking,
                p,
                cx,
            ))
            .child(widgets::divider(p))
            .child(self.settings_toggle_row(
                "keep_mic_warm",
                "Keep microphone warm",
                "Keeps the mic open so recording starts instantly and the first word is not clipped.",
                self.settings.keep_mic_warm,
                p,
                cx,
            ));
        test_card = test_card.child(widgets::divider(p)).child(
            widgets::row_setting(
                "Test your microphone",
                "Not pasted or saved.",
                p,
                if self.mic_test_running {
                    widgets::small_btn(
                        "audio-mic-test-stop",
                        "Stop test",
                        BtnKind::Secondary,
                        p,
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.svc.stop_mic_test();
                            this.mic_test_running = false;
                            cx.notify();
                        }),
                    )
                } else {
                    widgets::small_btn(
                        "audio-mic-test-start",
                        "Test microphone",
                        BtnKind::Secondary,
                        p,
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.mic_test_message.clear();
                            this.mic_test_text.clear();
                            this.mic_test_peak = 0.0;
                            this.mic_test_running = true;
                            this.svc.start_mic_test();
                            cx.notify();
                        }),
                    )
                },
            ),
        );
        if self.mic_test_running {
            test_card = test_card.child(widgets::progress_bar(level, p));
        }
        if !self.mic_test_message.is_empty() {
            test_card = test_card.child(widgets::text(self.mic_test_message.clone(), 12.0, p.muted_fg));
        }
        if !self.mic_test_text.is_empty() {
            test_card = test_card.child(widgets::kv("Heard", self.mic_test_text.clone(), p));
        }
        test_card
    }

    fn render_audio(&mut self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let mut col = div().flex().flex_col().gap_4().w_full();
        let selected = self.settings.audio_device;
        let devices = self.audio_devices.clone();
        let default_name = self
            .default_audio_device
            .clone()
            .unwrap_or_else(|| "System default recording device".into());
        let mut entries: Vec<(i32, String, String)> = Vec::with_capacity(devices.len() + 1);
        entries.push((
            -1,
            "System default".to_string(),
            format!("Follows your Windows default microphone · {default_name}"),
        ));
        for (idx, name) in devices.iter().enumerate() {
            entries.push((idx as i32, name.clone(), format!("Microphone {}", idx + 1)));
        }
        let mut list = div().flex().flex_col().gap_1();
        if devices.is_empty() {
            list = list.child(widgets::text(
                "No microphones found. Connect a microphone and restart the app.",
                12.5,
                p.muted_fg,
            ));
        }
        for (value, name, sub) in entries {
            let is_sel = selected == value;
            let bg = if is_sel {
                rgb(p.accent).opacity(0.14)
            } else {
                rgb(p.card)
            };
            let hover_bg = p.card_hover();
            let border = if is_sel { p.accent } else { p.border };
            let inner = if is_sel {
                div().size(px(8.)).rounded_full().bg(rgb(p.accent))
            } else {
                div().size(px(8.)).rounded_full().bg(rgb(p.muted_fg)).opacity(0.4)
            };
            list = list.child(
                div()
                    .id(format!("audio-device-{value}"))
                    .flex()
                    .items_center()
                    .gap_3()
                    .p_3()
                    .rounded_md()
                    .bg(bg)
                    .border_1()
                    .border_color(rgb(border).opacity(if is_sel { 0.5 } else { 1.0 }))
                    .cursor_pointer()
                    .hover(move |s| s.bg(rgb(hover_bg)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.set_global_setting("audio_device", json!(value), cx);
                    }))
                    .child(inner)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .flex_1()
                            .min_w(px(0.))
                            .child(widgets::text(name.clone(), 13.0, p.fg))
                            .child(widgets::text(sub, 11.0, p.muted_fg)),
                    )
            );
        }
        col = col.child(
            widgets::card(p)
                .child(widgets::section_title("Microphone", p))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(widgets::text(
                            "Microphone used for dictation.",
                            12.5,
                            p.muted_fg,
                        ))
                        .child(widgets::small_btn(
                            "audio-refresh",
                            "Refresh",
                            BtnKind::Ghost,
                            p,
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.svc.rescan_audio_devices();
                                cx.notify();
                            }),
                        )),
                )
                .child(list),
        );
        col = col.child(self.render_capture_options(p, cx));
        let _ = self.hardware;
        col
    }

    fn render_transcription(&mut self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let mut col = div().flex().flex_col().gap_4().w_full();
        let lang = self.settings.language.clone();

        col = col.child(
            widgets::card(p)
                .child(widgets::section_title("Language", p))
                .child(widgets::row_setting(
                    "Spoken language",
                    "Pick your language for better accuracy. Auto can be slower.",
                    p,
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(widgets::icon_btn(
                            "lang-prev",
                            "<",
                            BtnKind::Secondary,
                            p,
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                let cur = this.settings.language.clone();
                                let next = language_cycle_value(&cur, -1);
                                this.set_global_setting("language", json!(next), cx);
                            }),
                        ))
                        .child(
                            div()
                                .w(px(128.))
                                .flex()
                                .justify_center()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.fg))
                                .child(language_label(&lang)),
                        )
                        .child(widgets::icon_btn(
                            "lang-next",
                            ">",
                            BtnKind::Secondary,
                            p,
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                let cur = this.settings.language.clone();
                                let next = language_cycle_value(&cur, 1);
                                this.set_global_setting("language", json!(next), cx);
                            }),
                        )),
                ))
        );

        col = col.child(
            widgets::card(p)
                .child(widgets::section_title("Text cleanup", p))
                .child(self.settings_toggle_row(
                    "cleanup_enabled",
                    "Clean up dictated text",
                    "Master switch for the cleanup steps below.",
                    self.settings.cleanup_enabled,
                    p,
                    cx,
                ))
                .child(widgets::divider(p))
                .child(self.settings_toggle_row(
                    "remove_filler_words",
                    "Remove filler words",
                    "Drops \"um\", \"uh\" and similar sounds in English.",
                    self.settings.remove_filler_words,
                    p,
                    cx,
                ))
                .child(widgets::divider(p))
                .child(self.settings_toggle_row(
                    "remove_stutters",
                    "Remove stutters and repeated words",
                    "Drops repeats like \"the the\" or \"th- th- think\" in every language.",
                    self.settings.remove_stutters,
                    p,
                    cx,
                ))
                .child(widgets::divider(p))
                .child(self.settings_toggle_row(
                    "spoken_formatting",
                    "Spoken punctuation and formatting",
                    "Turns \"comma\", \"new line\", \"bullet point\" into punctuation and lists.",
                    self.settings.spoken_formatting,
                    p,
                    cx,
                ))
                .child(widgets::divider(p))
                .child(widgets::row_setting(
                    "Output format",
                    "How lists are written when your words are a list.",
                    p,
                    self.render_option_group(
                        "output_format",
                        vec![
                            ("Plain text".into(), json!("plain")),
                            ("Bullet list".into(), json!("bullets")),
                            ("Numbered list".into(), json!("numbered")),
                        ],
                        &json!(self.settings.output_format),
                        p,
                        cx,
                    ),
                ))
                .child(widgets::divider(p))
                .child(self.settings_toggle_row(
                    "fix_casing",
                    "Fix English capitalisation",
                    "Capitalises \"I\" and sentence starts.",
                    self.settings.fix_casing,
                    p,
                    cx,
                ))
                .child(widgets::divider(p))
                .child(self.settings_toggle_row(
                    "fix_grammar",
                    "Fix grammar and common mistakes",
                    "Fixes a/an, contractions and common slips.",
                    self.settings.fix_grammar,
                    p,
                    cx,
                ))
                .child(widgets::divider(p))
                .child(self.settings_toggle_row(
                    "append_trailing_space",
                    "Add a space at the end",
                    "Adds a space after each dictation.",
                    self.settings.append_trailing_space,
                    p,
                    cx,
                )),
        );

        col = col.child(self.render_smart_model_card(p, cx));
        col = col.child(self.render_replacements_card(p, cx));
        col
    }

    fn render_smart_model_card(&mut self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let ready = crate::smart::ready();
        let downloading = self.downloads.get(crate::smart::SMART_ID).cloned();
        let title = div()
            .flex()
            .items_center()
            .gap_2()
            .child(widgets::section_title(crate::smart::SMART_NAME, p));
        let card = widgets::card(p).child(if ready {
            title.child(badge_soft("Ready", p.success))
        } else {
            title.child(badge_soft("Not downloaded", p.warning))
        });
        if let Some(dl) = downloading {
            let pct = if dl.total > 0 {
                (dl.downloaded as f64 / dl.total as f64 * 100.0).min(100.0)
            } else {
                0.0
            };
            return card
                .child(widgets::text(
                    "Downloading the small AI model. It runs only on this PC. After this one-time download, it works without internet.",
                    12.5,
                    p.muted_fg,
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .pt_2()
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
                .child(widgets::progress_bar((pct / 100.0) as f32, p))
                .child(
                    div().flex().justify_end().pt_2().child(widgets::small_btn(
                        "smart-dl-pause",
                        "Pause",
                        BtnKind::DangerGhost,
                        p,
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.svc.cancel_download(crate::smart::SMART_ID);
                            cx.notify();
                        }),
                    )),
                );
        }
        if ready {
            card.child(widgets::text(
                "Powers grammar fixing, spoken punctuation and list formatting. Runs locally.",
                12.5,
                p.muted_fg,
            ))
        } else {
            card.child(widgets::text(
                "One-time download (~1 GB) for grammar fixing, spoken punctuation and list formatting. Runs locally.",
                12.5,
                p.muted_fg,
            ))
            .child(
                div().flex().justify_start().pt_2().child(widgets::small_btn(
                    "smart-dl-start",
                    "Download smart model",
                    BtnKind::Primary,
                    p,
                    cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.svc.download_smart_model();
                        cx.notify();
                    }),
                )),
            )
        }
    }

    fn render_replacements_card(&mut self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let list = self.settings.replacements.clone();
        let mut card = widgets::card(p)
            .child(widgets::section_title("Word replacements", p))
            .child(widgets::text(
                "Fix names the model gets wrong. Whole phrases, ignores case.",
                12.5,
                p.muted_fg,
            ));
        if list.is_empty() {
            card = card.child(widgets::text("No replacements yet.", 12.0, p.muted_fg));
        }
        for r in &list {
            let heard = r.heard.clone();
            let write = r.write.clone();
            let heard_show = r.heard.clone();
            let write_show = r.write.clone();
            card = card.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .p_3()
                    .rounded_md()
                    .bg(rgb(p.secondary))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .flex_1()
                            .min_w(px(0.))
                            .flex_wrap()
                            .child(widgets::text(heard_show, 12.5, p.muted_fg))
                            .child(widgets::text("→", 12.5, p.muted_fg))
                            .child(widgets::text(write_show, 12.5, p.fg)),
                    )
                    .child(widgets::small_btn(
                        format!("rep-del-{heard}"),
                        "Remove",
                        BtnKind::DangerGhost,
                        p,
                        cx.listener(move |this, _: &ClickEvent, _, cx| {
                            let mut arr = Vec::new();
                            for item in this.settings.replacements.clone() {
                                if item.heard.eq_ignore_ascii_case(&heard)
                                    && item.write == write
                                {
                                    continue;
                                }
                                arr.push(json!({"heard": item.heard, "write": item.write}));
                            }
                            this.set_global_setting("replacements", json!(arr), cx);
                        }),
                    )),
            );
        }
        card = card
            .child(widgets::divider(p))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w(px(0.)).child(self.rep_heard_input.clone()))
                    .child(div().flex_1().min_w(px(0.)).child(self.rep_write_input.clone()))
                    .child(widgets::small_btn(
                        "rep-add",
                        "Add",
                        BtnKind::Primary,
                        p,
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            let heard = this.rep_heard_input.read(cx).content().trim().to_string();
                            let write = this.rep_write_input.read(cx).content().trim().to_string();
                            if heard.is_empty() || write.is_empty() {
                                this.push_local_toast(
                                    "Fill both boxes",
                                    "Type what you say and what should be written.",
                                    "warning",
                                    cx,
                                );
                                return;
                            }
                            let mut arr = Vec::new();
                            for item in this.settings.replacements.clone() {
                                if item.heard.eq_ignore_ascii_case(&heard) {
                                    continue;
                                }
                                arr.push(json!({"heard": item.heard, "write": item.write}));
                            }
                            arr.push(json!({"heard": heard, "write": write}));
                            this.rep_heard_input.update(cx, |i, cx| i.set_text("", cx));
                            this.rep_write_input.update(cx, |i, cx| i.set_text("", cx));
                            this.set_global_setting("replacements", json!(arr), cx);
                        }),
                    )),
            );
        card
    }

    fn render_captures_settings(&mut self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let mut col = div().flex().flex_col().gap_4().w_full();
        col = col.child(
            widgets::card(p)
                .child(widgets::section_title("Captures", p))
                .child(widgets::row_setting(
                    "Keep captures",
                    "Recent transcriptions kept on this PC. Starred items are always kept.",
                    p,
                    badge_soft(format!("{} saved", self.history.len()), p.muted_fg),
                ))
                .child(widgets::divider(p))
                .child(widgets::row_setting(
                    "Maximum captures",
                    "Starred items do not count toward this limit.",
                    p,
                    self.render_option_group(
                        "history_limit",
                        vec![
                            ("50".into(), json!(50)),
                            ("100".into(), json!(100)),
                            ("200".into(), json!(200)),
                            ("500".into(), json!(500)),
                            ("1000".into(), json!(1000)),
                        ],
                        &json!(self.settings.history_limit),
                        p,
                        cx,
                    ),
                ))
                .child(widgets::divider(p))
                .child(widgets::row_setting(
                    "Delete old captures after",
                    "Starred captures are never removed.",
                    p,
                    self.render_option_group(
                        "history_retention_days",
                        vec![
                            ("Never".into(), json!(0)),
                            ("7 days".into(), json!(7)),
                            ("30 days".into(), json!(30)),
                            ("90 days".into(), json!(90)),
                        ],
                        &json!(self.settings.history_retention_days),
                        p,
                        cx,
                    ),
                ))
                .child(widgets::divider(p))
                .child(self.settings_toggle_row(
                    "keep_recordings",
                    "Save audio recordings",
                    "Keep each dictation's audio to play it again from Captures.",
                    self.settings.keep_recordings,
                    p,
                    cx,
                ))
                .when(self.settings.keep_recordings, |d| {
                    d.child(
                        div().flex().items_center().gap_2().child(widgets::small_btn(
                            "settings-open-recordings",
                            "Open recordings folder",
                            BtnKind::Ghost,
                            p,
                            cx.listener(|this, _: &ClickEvent, _, _| {
                                this.svc.open_directory("recordings");
                            }),
                        )),
                    )
                }),
        );

        let mut clear_controls = div().flex().items_center().gap_2();
        if self.confirm_clear_history {
            clear_controls = clear_controls
                .child(widgets::text("Remove every saved capture?", 12.5, p.fg))
                .child(widgets::small_btn(
                    "settings-clear-yes",
                    "Clear",
                    BtnKind::Danger,
                    p,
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
                    "settings-clear-no",
                    "Cancel",
                    BtnKind::Ghost,
                    p,
                    cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.confirm_clear_history = false;
                        cx.notify();
                    }),
                ));
        } else {
            clear_controls = clear_controls
                .child(widgets::small_btn(
                    "settings-open-captures",
                    "Open Captures",
                    BtnKind::Secondary,
                    p,
                    cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.view = super::app::View::Captures;
                        cx.notify();
                    }),
                ))
                .child(widgets::small_btn(
                    "settings-clear-history",
                    "Clear all captures",
                    BtnKind::DangerGhost,
                    p,
                    cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.confirm_clear_history = true;
                        cx.notify();
                    }),
                ));
        }
        col = col.child(widgets::card(p).child(clear_controls));
        col
    }

    fn render_storage(&mut self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let models_dir = paths::models_root().to_string_lossy().to_string();
        let default_dir = paths::default_models_root().to_string_lossy().to_string();
        let app_dir = paths::app_data_root().to_string_lossy().to_string();
        let using_default = self.settings.model_dir.is_none();

        let path_box = |value: String, p: &Palette| {
            div()
                .flex()
                .items_center()
                .flex_1()
                .min_w(px(0.))
                .p_3()
                .rounded_md()
                .bg(rgb(p.secondary))
                .border_1()
                .border_color(rgb(p.border))
                .text_size(px(12.))
                .line_height(px(17.))
                .text_color(rgb(p.fg))
                .child(value)
        };

        let mut col = div().flex().flex_col().gap_4().w_full();

        let mut models_actions = div().flex().items_center().gap_2().flex_wrap();
        models_actions = models_actions
            .child(widgets::small_btn(
                "storage-models-open",
                "Open folder",
                BtnKind::Secondary,
                p,
                cx.listener(|this, _: &ClickEvent, _, _| {
                    this.svc.open_directory("models");
                }),
            ))
            .child(widgets::small_btn(
                "storage-models-change",
                "Change folder",
                BtnKind::Secondary,
                p,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.svc.pick_directory("models");
                    cx.notify();
                }),
            ));
        if !using_default {
            models_actions = models_actions.child(widgets::small_btn(
                "storage-models-reset",
                "Use default location",
                BtnKind::Ghost,
                p,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.set_global_setting("model_dir", json!(null), cx);
                }),
            ));
        }
        col = col.child(
            widgets::card(p)
                .child(widgets::section_title("Model storage", p))
                .child(widgets::text(
                    "Where downloaded models are stored.",
                    12.5,
                    p.muted_fg,
                ))
                .child(path_box(models_dir, p))
                .child(models_actions)
                .when(!using_default, |d| {
                    d.child(widgets::text(format!("Default: {default_dir}"), 11.5, p.muted_fg))
                }),
        );

        col = col.child(
            widgets::card(p)
                .child(widgets::section_title("Downloads", p))
                .child(widgets::text(
                    "Downloads resume after a pause or network problem. Set a mirror or proxy if Hugging Face is slow or blocked.",
                    12.5,
                    p.muted_fg,
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(widgets::bold("Mirror address", 12.5, p.fg))
                        .child(widgets::text(
                            "Another site hosting the same files, e.g. https://hf-mirror.com. Empty = official site.",
                            11.5,
                            p.muted_fg,
                        ))
                        .child(self.hf_mirror_input.clone()),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(widgets::bold("Proxy", 12.5, p.fg))
                        .child(widgets::text(
                            "Optional, e.g. http://127.0.0.1:7890.",
                            11.5,
                            p.muted_fg,
                        ))
                        .child(self.http_proxy_input.clone()),
                ),
        );

        col = col.child(
            widgets::card(p)
                .child(widgets::section_title("App data", p))
                .child(widgets::text(
                    "Settings, captures and logs live here.",
                    12.5,
                    p.muted_fg,
                ))
                .child(path_box(app_dir, p))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(widgets::small_btn(
                            "storage-app-open",
                            "Open app data folder",
                            BtnKind::Secondary,
                            p,
                            cx.listener(|this, _: &ClickEvent, _, _| {
                                this.svc.open_directory("app");
                            }),
                        ))
                        .child(widgets::small_btn(
                            "storage-logs-open",
                            "Open logs folder",
                            BtnKind::Secondary,
                            p,
                            cx.listener(|this, _: &ClickEvent, _, _| {
                                this.svc.open_directory("logs");
                            }),
                        )),
                ),
        );
        col
    }

    fn render_system(&mut self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let cpu_name = if self.hardware.cpu_name.is_empty() {
            "Unknown".to_string()
        } else {
            self.hardware.cpu_name.clone()
        };
        let cores = format!(
            "{} cores / {} threads",
            self.hardware.cpu_cores.max(1),
            self.hardware.cpu_threads.max(1)
        );
        let ram = if self.hardware.total_ram > 0 {
            paths::format_bytes(self.hardware.total_ram)
        } else {
            "Unknown".to_string()
        };
        let active_model = self
            .model_state
            .model_id
            .as_deref()
            .map(models::display_name)
            .unwrap_or_else(|| if self.model_state.standby { "Resting".into() } else { "None".into() });
        let engine_label = if self.model_state.backend.is_empty() {
            "CPU (in-process)"
        } else {
            self.model_state.backend.as_str()
        };
        let gpu_summary = if self.hardware.gpus.is_empty() {
            if self.hardware.gpu_build {
                "No compatible GPU found".to_string()
            } else {
                "No GPU backend in this build".to_string()
            }
        } else {
            self.hardware
                .gpus
                .iter()
                .map(|g| {
                    let mem = if g.memory > 0 {
                        format!(", {}", paths::format_bytes(g.memory))
                    } else {
                        String::new()
                    };
                    format!("{} ({}{})", g.name, g.backend, mem)
                })
                .collect::<Vec<_>>()
                .join(" · ")
        };
        let gpu_on = self.settings.gpu_acceleration;
        let gpu_toggle = widgets::toggle_switch(
            "gpu-toggle",
            gpu_on,
            p,
            cx.listener(|this, _: &ClickEvent, _, cx| {
                let next = !this.settings.gpu_acceleration;
                this.set_global_setting("gpu_acceleration", json!(next), cx);
            }),
        );

        let mut col = div().flex().flex_col().gap_4().w_full();
        col = col.child(
            widgets::card(p)
                .child(widgets::section_title("System", p))
                .child(widgets::kv("Engine", format!("Rust · {engine_label}"), p))
                .child(widgets::kv("Active model", active_model, p))
                .child(widgets::kv("Recommended", models::display_name(models::RECOMMENDED_MODEL), p))
                .child(widgets::divider(p))
                .child(widgets::row_setting(
                    "GPU acceleration",
                    "Run the speech model on your graphics card (CUDA or Vulkan) when possible. Falls back to the CPU automatically.",
                    p,
                    gpu_toggle,
                ))
                .child(widgets::kv("Graphics", gpu_summary, p))
                .child(widgets::divider(p))
                .child(widgets::kv("Processor", cpu_name, p))
                .child(widgets::kv("CPU cores", cores, p))
                .child(widgets::kv("Memory", ram, p))
                .child(widgets::kv(
                    "Microphones",
                    format!("{}", self.audio_devices.len()),
                    p,
                )),
        );
        col
    }

    fn render_logs(&mut self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let toolbar = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .px_6()
            .pt_4()
            .pb_3()
            .flex_none()
            .child(widgets::text(
                format!("{} log lines", self.logs.len()),
                12.5,
                p.muted_fg,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(widgets::small_btn(
                        "logs-copy",
                        "Copy logs",
                        BtnKind::Secondary,
                        p,
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            if this.logs.is_empty() {
                                this.push_local_toast(
                                    "Nothing to copy",
                                    "There are no log lines yet.",
                                    "warning",
                                    cx,
                                );
                            } else {
                                let text = this.logs.join("\n");
                                this.svc.copy_text(&text);
                                this.push_local_toast(
                                    "Copied",
                                    "Logs copied to clipboard.",
                                    "success",
                                    cx,
                                );
                            }
                        }),
                    ))
                    .child(widgets::small_btn(
                        "logs-clear",
                        "Clear logs",
                        BtnKind::DangerGhost,
                        p,
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.svc.clear_logs();
                            cx.notify();
                        }),
                    ))
                    .child(widgets::small_btn(
                        "logs-open-folder",
                        "Open log file",
                        BtnKind::Ghost,
                        p,
                        cx.listener(|this, _: &ClickEvent, _, _| {
                            this.svc.open_directory("logs");
                        }),
                    )),
            );

        let total_logs = self.logs.len();
        let visible_from = total_logs.saturating_sub(300);
        let mut inner = div().flex().flex_col().gap(px(2.));
        if self.logs.is_empty() {
            inner = inner.child(widgets::text("No log entries yet.", 12.0, p.muted_fg));
        } else {
            if visible_from > 0 {
                inner = inner.child(widgets::text(
                    format!("Showing the last {} of {} lines. Copy logs to get everything.", total_logs - visible_from, total_logs),
                    11.5,
                    p.muted_fg,
                ));
            }
            for line in &self.logs[visible_from..] {
                inner = inner.child(
                    div()
                        .font_family("Consolas")
                        .text_size(px(11.5))
                        .line_height(px(17.))
                        .text_color(rgb(p.fg))
                        .child(line.clone()),
                );
            }
        }

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .child(toolbar)
            .child(
                div()
                    .id("logs-scroll")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .track_scroll(&self.logs_scroll)
                    .mx_6()
                    .mb_6()
                    .p_4()
                    .rounded_lg()
                    .bg(rgb(p.card))
                    .border_1()
                    .border_color(rgb(p.border))
                    .child(inner),
            )
    }

    fn render_about(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let mut col = div().flex().flex_col().gap_4().w_full();
        let app_dir = paths::app_data_root().to_string_lossy().to_string();
        let app_dir_copy = app_dir.clone();
        col = col.child(
            widgets::card(p)
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .py_6()
                .child(widgets::app_logo(56.0, 12.0, p))
                .child(
                    widgets::text("WinWhisperFlow", 20.0, p.fg)
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(badge_soft(
                    format!("Version {}", update::CURRENT_VERSION),
                    p.muted_fg,
                ))
                .child(
                    widgets::text(
                        "Private speech-to-text on your computer. Your voice, files and phone audio never leave this PC.",
                        12.5,
                        p.muted_fg,
                    )
                    .text_align(gpui::TextAlign::Center)
                    .max_w(px(460.)),
                ),
        );

        col = col.child(
            widgets::card(p)
                .child(widgets::section_title("Built with", p))
                .child(widgets::kv("Interface", "Rust + GPUI", p))
                .child(widgets::kv("Speech engine", "transcribe.cpp (ggml, in-process)", p))
                .child(widgets::kv("Media decoding", "symphonia + rubato (pure Rust)", p))
                .child(widgets::kv("Audio capture", "cpal (native system audio)", p)),
        );

        col = col.child(
            widgets::card(p)
                .child(widgets::section_title("Privacy", p))
                .child(widgets::text(
                    "Your recordings and transcriptions stay on this PC. The internet is only used when you download models or updates, and the phone mic only talks to devices on your own Wi-Fi.",
                    12.5,
                    p.muted_fg,
                )),
        );

        col = col.child(
            widgets::card(p)
                .child(widgets::section_title("Data folder", p))
                .child(
                    div()
                        .p_3()
                        .rounded_md()
                        .bg(rgb(p.secondary))
                        .border_1()
                        .border_color(rgb(p.border))
                        .text_size(px(12.))
                        .text_color(rgb(p.fg))
                        .child(app_dir),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(widgets::small_btn(
                            "about-open-data",
                            "Open data folder",
                            BtnKind::Secondary,
                            p,
                            cx.listener(|this, _: &ClickEvent, _, _| {
                                this.svc.open_directory("app");
                            }),
                        ))
                        .child(widgets::small_btn(
                            "about-copy-data",
                            "Copy path",
                            BtnKind::Ghost,
                            p,
                            cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.svc.copy_text(&app_dir_copy);
                                this.push_local_toast(
                                    "Copied",
                                    "Data folder path copied.",
                                    "success",
                                    cx,
                                );
                            }),
                        )),
                ),
        );

        col = col.child(
            widgets::card(p)
                .child(widgets::section_title("Links", p))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .flex_wrap()
                        .child(widgets::small_btn(
                            "about-github",
                            "GitHub",
                            BtnKind::Secondary,
                            p,
                            cx.listener(|_, _: &ClickEvent, _, _| {
                                crate::inject::open_url(GITHUB_URL);
                            }),
                        ))
                        .child(widgets::small_btn(
                            "about-releases",
                            "Releases",
                            BtnKind::Secondary,
                            p,
                            cx.listener(|_, _: &ClickEvent, _, _| {
                                crate::inject::open_url(RELEASES_URL);
                            }),
                        ))
                        .child(widgets::small_btn(
                            "about-issues",
                            "Report a problem",
                            BtnKind::Secondary,
                            p,
                            cx.listener(|_, _: &ClickEvent, _, _| {
                                crate::inject::open_url(ISSUES_URL);
                            }),
                        )),
                ),
        );
        col
    }

    pub fn render_settings(&mut self, cx: &mut Context<Self>) -> Div {
        let p = self.palette;
        let tabs = [
            (SettingsTab::General, "General"),
            (SettingsTab::Audio, "Audio"),
            (SettingsTab::Transcription, "Transcription"),
            (SettingsTab::Captures, "Captures"),
            (SettingsTab::Storage, "Storage"),
            (SettingsTab::System, "System"),
            (SettingsTab::Logs, "Logs"),
            (SettingsTab::About, "About"),
        ];
        let mut tab_row = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .flex_wrap()
            .px(px(24.))
            .py(px(8.))
            .border_b_1()
            .border_color(rgb(p.border))
            .flex_none();
        for (tab, label) in tabs {
            let active = self.settings_tab == tab;
            let bg = if active {
                p.row_selected()
            } else {
                rgb(p.card).opacity(0.0)
            };
            let fg = if active { p.fg } else { p.muted_fg };
            let hover_bg = rgb(p.bg_hover());
            tab_row = tab_row.child(
                div()
                    .id(format!("settings-tab-{label}"))
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(30.))
                    .px_3()
                    .rounded(px(8.))
                    .bg(bg)
                    .text_size(px(13.))
                    .font_weight(if active {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(rgb(fg))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover_bg).text_color(rgb(p.fg)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.settings_tab = tab;
                        cx.notify();
                    }))
                    .child(label),
            );
        }

        let body: Div = match self.settings_tab {
            SettingsTab::Logs => self.render_logs(&p, cx),
            SettingsTab::General => {
                let content = self.render_general(&p, cx);
                super::app::page_scroll("scroll-settings-general", content)
            }
            SettingsTab::Audio => {
                let content = self.render_audio(&p, cx);
                super::app::page_scroll("scroll-settings-audio", content)
            }
            SettingsTab::Transcription => {
                let content = self.render_transcription(&p, cx);
                super::app::page_scroll("scroll-settings-transcription", content)
            }
            SettingsTab::Captures => {
                let content = self.render_captures_settings(&p, cx);
                super::app::page_scroll("scroll-settings-captures", content)
            }
            SettingsTab::Storage => {
                let content = self.render_storage(&p, cx);
                super::app::page_scroll("scroll-settings-storage", content)
            }
            SettingsTab::System => {
                let content = self.render_system(&p, cx);
                super::app::page_scroll("scroll-settings-system", content)
            }
            SettingsTab::About => {
                let content = self.render_about(&p, cx);
                super::app::page_scroll("scroll-settings-about", content)
            }
        };

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .child(tab_row)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .child(body),
            )
    }
}
