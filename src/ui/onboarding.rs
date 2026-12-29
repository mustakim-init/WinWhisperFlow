use gpui::{div, prelude::*, px, rgb, ClickEvent, Context, Div, FontWeight};
use serde_json::json;

use super::app::{format_hotkey, AppView};
use super::theme::Palette;
use super::widgets::{self, badge_soft, BtnKind};
use crate::models;
use crate::paths;

pub const ONBOARDING_LANGUAGES: &[(&str, &str)] = &[
    ("en", "English"),
    ("auto", "Auto-detect"),
    ("es", "Spanish"),
    ("fr", "French"),
    ("de", "German"),
    ("it", "Italian"),
    ("pt", "Portuguese"),
    ("hi", "Hindi"),
    ("ar", "Arabic"),
    ("ru", "Russian"),
    ("zh", "Chinese"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("bn", "Bengali"),
    ("ur", "Urdu"),
];

impl AppView {
    fn finish_onboarding(&mut self, cx: &mut Context<Self>) {
        self.mic_test_running = false;
        self.svc.cancel_recording();
        self.listening = false;
        self.set_global_setting("onboarding_completed", json!(true), cx);
        self.view = super::app::View::Dictate;
        cx.notify();
    }

    fn onboarding_footer(
        &mut self,
        step: usize,
        next_label: &'static str,
        next_enabled: bool,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut left = div().flex().items_center().gap_2();
        if step > 0 {
            left = left.child(widgets::small_btn(
                "onb-back",
                "Back",
                BtnKind::Ghost,
                p,
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if this.onboarding_step > 0 {
                        this.onboarding_step -= 1;
                        cx.notify();
                    }
                }),
            ));
        } else {
            left = left.child(widgets::small_btn(
                "onb-skip",
                "Skip setup",
                BtnKind::Ghost,
                p,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.finish_onboarding(cx);
                }),
            ));
        }

        let mut right = div().flex().items_center().gap_2();
        if step == 1 && self.mic_test_running {
            right = right.child(widgets::small_btn(
                "onb-stop-mic-test",
                "Stop test",
                BtnKind::Secondary,
                p,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.svc.stop_mic_test();
                    this.mic_test_running = false;
                    cx.notify();
                }),
            ));
        }
        if next_enabled {
            right = right.child(widgets::btn(
                format!("onb-next-{step}"),
                next_label,
                BtnKind::Primary,
                p,
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if this.onboarding_step < 3 {
                        this.onboarding_step += 1;
                        cx.notify();
                    } else {
                        this.finish_onboarding(cx);
                    }
                }),
            ));
        } else {
            right = right.child(widgets::text("Pick a language to continue", 12.0, p.muted_fg));
        }

        div()
            .flex()
            .items_center()
            .justify_between()
            .w_full()
            .pt_3()
            .child(left)
            .child(right)
    }

    pub fn render_onboarding(&mut self, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let p = self.palette;
        let step = self.onboarding_step.min(3);

        let dots = div().flex().items_center().gap_2();
        let mut dots = dots;
        for i in 0..4 {
            let active = i == step;
            let done = i < step;
            dots = dots.child(
                div()
                    .h(px(6.))
                    .w(px(if active { 26. } else { 10. }))
                    .rounded_full()
                    .bg(rgb(if active || done { p.accent } else { p.border })),
            );
        }

        let body = match step {
            0 => self.render_onb_welcome(&p),
            1 => self.render_onb_mic(&p, cx),
            2 => self.render_onb_model(&p, cx),
            _ => self.render_onb_ready(&p, cx),
        };

        let next_label = match step {
            0 => "Get started",
            1 => "Next: language & model",
            2 => "Next",
            _ => "Start dictating",
        };

        let card = widgets::card(&p)
            .w(px(740.))
            .max_w(px(900.))
            .p_6()
            .gap_4()
            .shadow_lg()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        widgets::text(format!("Step {} of 4", step + 1), 12.0, p.muted_fg)
                            .font_weight(FontWeight::MEDIUM),
                    )
                    .child(dots),
            )
            .child(body)
            .child(widgets::divider(&p))
            .child(self.onboarding_footer(step, next_label, true, &p, cx));

        div()
            .id("onboarding-overlay")
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .w_full()
            .h_full()
            .bg(rgb(p.sidebar))
            .flex()
            .items_center()
            .justify_center()
            .child(card)
    }

    fn render_onb_welcome(&self, p: &Palette) -> Div {
        let bullet = |title: &'static str, desc: &'static str| {
            div()
                .flex()
                .items_start()
                .gap_3()
                .child(div().size(px(8.)).mt(px(7.)).rounded_full().bg(rgb(p.accent)).flex_none())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(widgets::bold(title, 13.5, p.fg))
                        .child(widgets::text(desc, 12.5, p.muted_fg)),
                )
        };
        div()
            .flex()
            .flex_col()
            .gap_4()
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
                            .size(px(48.))
                            .rounded_lg()
                            .bg(rgb(p.accent))
                            .text_size(px(24.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(p.accent_fg))
                            .child("W"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(widgets::title("Welcome to WinWhisperFlow", p))
                            .child(widgets::text(
                                "Speak into any app. Everything stays on this computer.",
                                13.0,
                                p.muted_fg,
                            )),
                    ),
            )
            .child(bullet(
                "Dictate anywhere",
                "Press a shortcut in any app and talk — your words appear at the cursor.",
            ))
            .child(bullet(
                "100% private and offline",
                "Speech recognition runs locally on your processor or graphics card. Nothing is uploaded.",
            ))
            .child(bullet(
                "Quick 3-step setup",
                "Check your microphone, choose your language, and get a speech model.",
            ))
    }

    fn render_onb_mic(&mut self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let selected = self.settings.audio_device;
        let devices = self.audio_devices.clone();
        let default_name = self
            .default_audio_device
            .clone()
            .unwrap_or_else(|| "System default microphone".into());
        let mut options: Vec<(i32, String)> = vec![(-1, format!("System default ({default_name})"))];
        for (i, name) in devices.iter().enumerate() {
            options.push((i as i32, name.clone()));
        }
        let pos = options.iter().position(|(v, _)| *v == selected).unwrap_or(0);
        let current_name = options
            .get(pos)
            .map(|(_, n)| n.clone())
            .unwrap_or_else(|| default_name.clone());

        let make_arrow = |id: &'static str, label: &'static str, delta: i32, p: &Palette, cx: &mut Context<Self>| {
            let len = options.len().max(1) as i32;
            let next_idx = (pos as i32 + delta).rem_euclid(len) as usize;
            let next_val = options.get(next_idx).map(|(v, _)| *v).unwrap_or(-1);
            let _ = len;
            widgets::icon_btn(
                id,
                label,
                BtnKind::Secondary,
                p,
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.set_global_setting("audio_device", json!(next_val), cx);
                }),
            )
        };

        let level = self.mic_test_level.clamp(0.0, 1.0);
        let mut status_card = widgets::card_tight(p)
            .child(widgets::progress_bar(level, p))
            .child(widgets::text(
                if self.mic_test_running {
                    "Listening... speak normally for a few seconds, then press Stop test (or Enter on the button).".to_string()
                } else if !self.mic_test_message.is_empty() {
                    self.mic_test_message.clone()
                } else {
                    "Press \"Test microphone\" below and say a short sentence.".to_string()
                },
                12.5,
                p.muted_fg,
            ));

        if !self.mic_test_text.is_empty() {
            status_card = status_card.child(widgets::kv(
                "Heard",
                self.mic_test_text.clone(),
                p,
            ));
        }

        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(widgets::title("Check your microphone", p))
            .child(widgets::text(
                "Make sure WinWhisperFlow hears your voice. Test recordings are never saved or pasted anywhere.",
                12.5,
                p.muted_fg,
            ))
            .child(widgets::row_setting(
                "Microphone",
                "Choose the input device to test and use for dictation.",
                p,
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(make_arrow("onb-mic-prev", "<", -1, p, cx))
                    .child(
                        div()
                            .w(px(260.))
                            .flex()
                            .justify_center()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(p.fg))
                            .child(current_name),
                    )
                    .child(make_arrow("onb-mic-next", ">", 1, p, cx)),
            ))
            .child(status_card)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when(!self.mic_test_running, |d| {
                        d.child(widgets::btn(
                            "onb-mic-test-start",
                            "Test microphone",
                            BtnKind::Primary,
                            p,
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.mic_test_message.clear();
                                this.mic_test_text.clear();
                                this.mic_test_peak = 0.0;
                                this.mic_test_running = true;
                                this.svc.start_mic_test();
                                cx.notify();
                            }),
                        ))
                    }),
            )
    }

    fn render_onb_model(&mut self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let mut lang_grid = div().flex().flex_wrap().gap_2();
        for (code, label) in ONBOARDING_LANGUAGES {
            let active = self.onboarding_lang == *code;
            let bg = if active { p.accent } else { p.secondary };
            let fg = if active { p.accent_fg } else { p.fg };
            lang_grid = lang_grid.child(
                div()
                    .id(format!("onb-lang-{code}"))
                    .w(px(108.))
                    .h(px(32.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .bg(rgb(bg))
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(fg))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.onboarding_lang = (*code).to_string();
                        this.set_global_setting("language", json!(code), cx);
                    }))
                    .child(*label),
            );
        }

        let rec = models::recommend_for_language(&self.onboarding_lang, self.hardware.total_ram);
        let rec_name = models::display_name(rec.model_id);
        let rec_size = paths::format_bytes(models::estimated_size(rec.model_id));
        let alt_names: Vec<String> = rec.alternatives.iter().map(|id| models::display_name(id)).collect();

        let mut model_card = widgets::card_tight(p)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(widgets::bold(format!("Recommended: {rec_name}"), 14.0, p.fg))
                    .child(badge_soft(rec_size, p.muted_fg)),
            )
            .child(widgets::text(rec.reason.clone(), 12.5, p.muted_fg));

        if let Some(dl) = self.downloads.get(rec.model_id) {
            let pct = if dl.total > 0 {
                (dl.downloaded as f64 / dl.total as f64 * 100.0).min(100.0)
            } else {
                0.0
            };
            model_card = model_card
                .child(widgets::progress_bar((pct / 100.0) as f32, p))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(widgets::text(
                            format!("Downloading... {pct:.0}% ({} / {})", paths::format_bytes(dl.downloaded), paths::format_bytes(dl.total)),
                            12.0,
                            p.muted_fg,
                        ))
                        .child(widgets::small_btn(
                            "onb-dl-pause",
                            "Pause",
                            BtnKind::Ghost,
                            p,
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.svc.cancel_download("");
                                cx.notify();
                            }),
                        )),
                );
        } else {
            let downloaded = self
                .models
                .iter()
                .find(|m| m.name == rec.model_id)
                .map(|m| m.downloaded)
                .unwrap_or(false);
            let loaded = self.model_state.model_id.as_deref() == Some(rec.model_id);
            if loaded {
                model_card = model_card.child(badge_soft("Loaded and ready", p.success));
            } else if downloaded {
                let id_load = rec.model_id.to_string();
                model_card = model_card
                    .child(badge_soft("Already downloaded", p.accent))
                    .child(widgets::small_btn(
                        "onb-load-rec",
                        "Load this model now",
                        BtnKind::Primary,
                        p,
                        cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.svc.load_model(&id_load);
                            cx.notify();
                        }),
                    ));
            } else {
                let id_dl = rec.model_id.to_string();
                model_card = model_card.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(widgets::btn(
                            "onb-download-rec",
                            "Download recommended model",
                            BtnKind::Primary,
                            p,
                            cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.svc.download_model(&id_dl);
                                cx.notify();
                            }),
                        ))
                        .child(widgets::text(
                            "You can also keep going and download it later.",
                            12.0,
                            p.muted_fg,
                        )),
                );
            }
        }

        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(widgets::title("Language & speech model", p))
            .child(widgets::text(
                "Which language will you speak most? This picks the best model and improves accuracy.",
                12.5,
                p.muted_fg,
            ))
            .child(lang_grid)
            .child(model_card)
            .child(widgets::text(
                format!("Also good options: {}", alt_names.join(" · ")),
                11.5,
                p.muted_fg,
            ))
    }

    fn render_onb_ready(&self, p: &Palette, _cx: &mut Context<Self>) -> Div {
        let mode_label = match self.settings.shortcut_mode.as_str() {
            "hold" => "hold to talk",
            "hold_or_toggle" => "tap to start, or hold",
            _ => "press to start, press to stop",
        };
        let cancel_extra = crate::hotkey::optional_chord_display(self.settings.cancel_hotkey.as_deref());
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(widgets::title("You're all set!", p))
            .child(widgets::text(
                "Here is how to dictate once setup finishes:",
                12.5,
                p.muted_fg,
            ))
            .child(
                widgets::card_tight(p)
                    .child(widgets::kv(
                        "Start / stop dictation",
                        format!("{} ({mode_label})", format_hotkey(self.settings.hotkey_chord.as_deref())),
                        p,
                    ))
                    .child(widgets::kv(
                        "Paste last dictation",
                        crate::hotkey::optional_chord_display(self.settings.paste_last_hotkey.as_deref()),
                        p,
                    ))
                    .child(widgets::kv(
                        "Cancel recording",
                        if cancel_extra == "Not set" { "Esc while recording".into() } else { format!("Esc, or {cancel_extra}") },
                        p,
                    )),
            )
            .child(widgets::text(
                "Tip: filler words like \"um\" and \"uh\" are removed automatically in English. You can enable spoken punctuation (\"comma\", \"new line\"), custom word replacements, push-to-talk and more in Settings.",
                12.5,
                p.muted_fg,
            ))
    }
}
