use gpui::{div, prelude::*, px, rgb, ClickEvent, Context, Div, FontWeight};
use serde_json::json;

use super::app::{
    format_hotkey, language_cycle_value, language_label, AppView, SettingsTab, LANGUAGES,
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
            "Unload the speech model after this much quiet time. It reloads by itself on next use.",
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
                    "Open WinWhisperFlow automatically when you sign in.",
                    self.settings.start_on_boot,
                    p,
                    cx,
                ))
                .child(widgets::divider(p))
                .child(self.settings_toggle_row(
                    "auto_paste",
                    "Paste into the active app",
                    "After dictation, type the text at your cursor. When off, text goes to the clipboard only.",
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

        let hotkey_value = if self.hotkey_capture {
            self.hotkey_capture_display.clone()
        } else {
            format_hotkey(self.settings.hotkey_chord.as_deref())
        };
        let capturing = self.hotkey_capture;
        let mut hotkey_controls = div().flex().items_center().gap_2();
        if capturing {
            hotkey_controls = hotkey_controls.child(widgets::small_btn(
                "hotkey-cancel",
                "Cancel",
                BtnKind::Ghost,
                p,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.hotkey_capture = false;
                    this.hotkey_capture_display.clear();
                    cx.notify();
                }),
            ));
        } else {
            hotkey_controls = hotkey_controls
                .child(widgets::small_btn(
                    "hotkey-change",
                    "Change hotkey",
                    BtnKind::Secondary,
                    p,
                    cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.hotkey_capture = true;
                        this.hotkey_capture_display = "Press a key combination...".into();
                        window.focus(&this.focus_handle, cx);
                        cx.notify();
                    }),
                ))
                .child(widgets::small_btn(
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
        }
        let mut hotkey_card = widgets::card(p)
            .child(widgets::section_title("Dictation hotkey", p))
            .child(widgets::text(
                "Press this shortcut anywhere to start or stop dictation.",
                12.5,
                p.muted_fg,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .h(px(38.))
                            .px_4()
                            .rounded_md()
                            .bg(rgb(p.secondary))
                            .border_1()
                            .border_color(rgb(if capturing { p.accent } else { p.border }))
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.fg))
                            .child(hotkey_value),
                    )
                    .child(hotkey_controls),
            );
        if capturing {
            hotkey_card = hotkey_card.child(widgets::text(
                "Hold Ctrl, Alt, or Win together with a letter, digit, or F-key. Press Esc to cancel.",
                12.0,
                p.accent,
            ));
        }
        col = col.child(hotkey_card);

        col = col.child(self.render_updates_card(p, cx));

        col = col.child(
            widgets::card(p)
                .child(widgets::section_title("Help and links", p))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .flex_wrap()
                        .child(widgets::small_btn(
                            "link-github",
                            "GitHub project",
                            BtnKind::Secondary,
                            p,
                            cx.listener(|_, _: &ClickEvent, _, _| {
                                crate::inject::open_url(GITHUB_URL);
                            }),
                        ))
                        .child(widgets::small_btn(
                            "link-releases",
                            "Latest release",
                            BtnKind::Secondary,
                            p,
                            cx.listener(|_, _: &ClickEvent, _, _| {
                                crate::inject::open_url(RELEASES_URL);
                            }),
                        ))
                        .child(widgets::small_btn(
                            "link-issues",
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
                    .when(is_sel, |d| d.child(badge_soft("Selected", p.accent))),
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
                            "Choose which microphone WinWhisperFlow listens to when dictating.",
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
                    "Auto-detect works for most languages but can be slower. Choosing your language is more reliable.",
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
                .child(widgets::text(
                    "Try saying a few words in your language to confirm it is picked up correctly.",
                    12.0,
                    p.muted_fg,
                )),
        );

        col = col.child(self.render_tuning(p, cx));

        col = col.child(widgets::text(
            format!("{} languages available. Use the arrows to pick one.", LANGUAGES.len()),
            12.0,
            p.muted_fg,
        ));
        col
    }

    fn render_captures_settings(&mut self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let mut col = div().flex().flex_col().gap_4().w_full();
        col = col.child(
            widgets::card(p)
                .child(widgets::section_title("Captures", p))
                .child(self.settings_toggle_row(
                    "auto_paste",
                    "Paste into the active app",
                    "When off, every dictation is only copied to the clipboard.",
                    self.settings.auto_paste,
                    p,
                    cx,
                ))
                .child(widgets::divider(p))
                .child(widgets::row_setting(
                    "Keep captures",
                    "WinWhisperFlow keeps the latest 100 transcriptions on this PC for quick reuse.",
                    p,
                    badge_soft(format!("{} saved", self.history.len()), p.muted_fg),
                ))
                .child(widgets::divider(p))
                .child(widgets::text(
                    "Audio recordings are deleted right after transcription. Only the text is kept.",
                    12.0,
                    p.muted_fg,
                )),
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
                    "Downloaded speech models are stored here. You can move them to another drive if space is tight.",
                    12.5,
                    p.muted_fg,
                ))
                .child(path_box(models_dir, p))
                .child(models_actions)
                .child(widgets::text(format!("Default: {default_dir}"), 11.5, p.muted_fg)),
        );

        col = col.child(
            widgets::card(p)
                .child(widgets::section_title("App data", p))
                .child(widgets::text(
                    "Settings, captures history, and logs live here. No extra runtime needed.",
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
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(56.))
                        .rounded_lg()
                        .bg(rgb(p.accent))
                        .text_size(px(26.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(p.accent_fg))
                        .child("W"),
                )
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
                        "Fast, private speech-to-text on your computer. Transcribe your voice, audio files, video files, and phone audio without sending anything to the cloud.",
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
