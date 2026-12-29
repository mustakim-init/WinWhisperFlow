use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    div, prelude::*, px, rgb, App, ClickEvent, Context, Div, Entity, FocusHandle,
    Focusable, FontWeight, KeyDownEvent, Keystroke, ScrollHandle, SharedString, Window,
};
use serde_json::{json, Value};

use super::text_input::TextInput;
use super::theme::{palette_of, Palette, ThemeGlobal};
use super::widgets::{self, badge_soft, BtnKind};
use crate::history::HistoryEntry;
use crate::hotkey;
use crate::models::{self, DownloadProgress, ModelInfo};
use crate::overlay::{OverlayMode, OverlayView};
use crate::paths;
use crate::services::{AppEvent, AppService, EventSink, ModelState, UpdateSnapshot};
use crate::settings::{Profile, Settings};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Dictate,
    Captures,
    Models,
    PhoneMic,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DictateTab {
    Voice,
    File,
    Music,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotkeyField {
    Main,
    PasteLast,
    Cancel,
}

impl HotkeyField {
    pub fn setting_key(self) -> &'static str {
        match self {
            HotkeyField::Main => "hotkey_chord",
            HotkeyField::PasteLast => "paste_last_hotkey",
            HotkeyField::Cancel => "cancel_hotkey",
        }
    }

    pub fn is_main(self) -> bool {
        matches!(self, HotkeyField::Main)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Audio,
    Transcription,
    Captures,
    Storage,
    System,
    Logs,
    About,
}

#[derive(Clone, Debug, Default)]
pub struct FileUi {
    pub status: String,
    pub message: String,
    pub progress: f64,
    pub elapsed: f64,
    pub file_name: String,
}

pub struct Toast {
    pub id: u64,
    pub title: String,
    pub message: String,
    pub variant: String,
    pub created: Instant,
}

pub const LANGUAGES: &[(&str, &str)] = &[
    ("auto", "Auto-detect"),
    ("en", "English"),
    ("es", "Spanish"),
    ("fr", "French"),
    ("de", "German"),
    ("it", "Italian"),
    ("pt", "Portuguese"),
    ("nl", "Dutch"),
    ("ru", "Russian"),
    ("uk", "Ukrainian"),
    ("pl", "Polish"),
    ("tr", "Turkish"),
    ("ar", "Arabic"),
    ("hi", "Hindi"),
    ("bn", "Bengali"),
    ("ur", "Urdu"),
    ("zh", "Chinese"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("vi", "Vietnamese"),
    ("id", "Indonesian"),
];

pub fn language_label(code: &str) -> String {
    LANGUAGES
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, l)| l.to_string())
        .unwrap_or_else(|| code.to_string())
}

pub fn hotkey_key_label(name: &str) -> String {
    match name.trim() {
        "ControlLeft" | "ControlRight" | "Control" | "Ctrl" => "Ctrl".into(),
        "AltLeft" | "AltRight" | "Alt" => "Alt".into(),
        "ShiftLeft" | "ShiftRight" | "Shift" => "Shift".into(),
        "MetaLeft" | "MetaRight" | "Meta" | "Win" => "Win".into(),
        "Space" => "Space".into(),
        "Enter" => "Enter".into(),
        "Tab" => "Tab".into(),
        other if other.starts_with("Key") && other.len() == 4 => other[3..].to_uppercase(),
        other if other.starts_with("Digit") => other[5..].to_string(),
        other => other.to_string(),
    }
}

pub fn format_hotkey(csv: Option<&str>) -> String {
    let names: Vec<String> = match csv {
        Some(s) if !s.trim().is_empty() => s
            .split(',')
            .map(|x| x.trim().to_string())
            .filter(|x| !x.is_empty())
            .collect(),
        _ => hotkey::default_chord(),
    };
    let parts: Vec<String> = names.iter().map(|n| hotkey_key_label(n)).collect();
    parts.join(" + ")
}

pub fn source_label(source: &str) -> &'static str {
    match source {
        "mic" => "Mic",
        "phone" => "Phone",
        "file" => "File",
        "test" => "Test",
        _ => "Text",
    }
}

pub fn qr_matrix(text: &str) -> Option<Vec<Vec<bool>>> {
    let code = qrcode::QrCode::with_error_correction_level(text, qrcode::EcLevel::M).ok()?;
    let width = code.width();
    let colors = code.to_colors();
    let mut rows = Vec::with_capacity(width);
    for y in 0..width {
        let mut row = Vec::with_capacity(width);
        for x in 0..width {
            row.push(matches!(colors[y * width + x], qrcode::types::Color::Dark));
        }
        rows.push(row);
    }
    Some(rows)
}

fn chord_from_keystroke(ks: &Keystroke) -> Option<String> {
    let key = ks.key.as_str();
    if matches!(
        key,
        "control" | "ctrl" | "alt" | "shift" | "platform" | "meta" | "win" | "super"
    ) {
        return None;
    }
    let m = &ks.modifiers;
    chord_from_parts(key, m.control, m.alt, m.shift, m.platform)
}

/// Turn a key + modifier state into the stored chord format. Only chords with
/// Ctrl, Alt or Win plus a letter, digit, space/enter/tab or F-key are accepted.
pub(crate) fn chord_from_parts(
    key: &str,
    control: bool,
    alt: bool,
    shift: bool,
    platform: bool,
) -> Option<String> {
    if !control && !alt && !platform {
        return None;
    }
    let main = match key {
        "space" => "Space".to_string(),
        "enter" => "Enter".to_string(),
        "tab" => "Tab".to_string(),
        k if k.len() == 1 && k.chars().next().unwrap().is_ascii_alphabetic() => {
            format!("Key{}", k.to_ascii_uppercase())
        }
        k if k.len() == 1 && k.chars().next().unwrap().is_ascii_digit() => {
            format!("Digit{k}")
        }
        k if k.starts_with('f') || k.starts_with('F') => {
            let rest = &k[1..];
            let num: i32 = rest.parse().ok()?;
            if (1..=24).contains(&num) {
                format!("F{num}")
            } else {
                return None;
            }
        }
        _ => return None,
    };
    let mut names: Vec<String> = Vec::new();
    if control {
        names.push("ControlLeft".into());
    }
    if alt {
        names.push("AltLeft".into());
    }
    if shift {
        names.push("ShiftLeft".into());
    }
    if platform {
        names.push("MetaLeft".into());
    }
    names.push(main);
    let vks = hotkey::chord_names_to_vks(&names);
    if vks.len() < 2 {
        return None;
    }
    Some(names.join(","))
}

pub struct AppView {
    pub(crate) svc: Arc<AppService>,
    rx: std::sync::mpsc::Receiver<AppEvent>,
    pub(crate) palette: Palette,
    pub(crate) view: View,
    pub(crate) dictation_tab: DictateTab,
    pub(crate) settings_tab: SettingsTab,
    pub(crate) focus_handle: FocusHandle,
    pub(crate) settings: Settings,
    settings_rev_seen: u64,
    pub(crate) history: Vec<HistoryEntry>,
    pub(crate) models: Vec<ModelInfo>,
    /// Vocal separator model is installed and the Music tab can be used.
    pub(crate) vocals_ready: bool,
    pub(crate) model_state: ModelState,
    pub(crate) downloads: HashMap<String, DownloadProgress>,
    pub(crate) status: String,
    pub(crate) status_variant: String,
    pub(crate) listening: bool,
    pub(crate) audio_level: f32,
    pub(crate) transcribing: bool,
    pub(crate) last_transcription: String,
    pub(crate) last_meta: String,
    pub(crate) file: FileUi,
    pub(crate) file_busy: bool,
    pub(crate) phone: crate::phone_mic::PhoneStatus,
    pub(crate) phone_qr: Option<(String, Vec<Vec<bool>>)>,
    pub(crate) hardware: crate::gpu::HardwareInfo,
    pub(crate) audio_devices: Vec<String>,
    pub(crate) default_audio_device: Option<String>,
    pub(crate) logs: Vec<String>,
    pub(crate) logs_scroll: ScrollHandle,
    pub(crate) captures_scroll: ScrollHandle,
    pub(crate) toasts: Vec<Toast>,
    pub(crate) toast_seq: u64,
    pub(crate) update: UpdateSnapshot,
    pub(crate) tuning_open: bool,
    pub(crate) search_input: Entity<TextInput>,
    pub(crate) search_query: String,
    pub(crate) file_input: Entity<TextInput>,
    pub(crate) hotwords_input: Entity<TextInput>,
    pub(crate) hotwords_last_synced: String,
    /// Editable copy of the latest transcription (inline editing).
    pub(crate) edit_input: Entity<TextInput>,
    pub(crate) edit_last_synced: String,
    pub(crate) selected_capture: Option<String>,
    pub(crate) confirm_delete_model: Option<String>,
    pub(crate) confirm_clear_history: bool,
    pub(crate) hotkey_capture: bool,
    pub(crate) hotkey_capture_field: HotkeyField,
    pub(crate) hotkey_capture_display: String,
    pub(crate) captures_page: usize,
    pub(crate) captures_starred_only: bool,
    pub(crate) editing_capture: bool,
    pub(crate) capture_edit_input: Entity<TextInput>,
    pub(crate) verify_results: HashMap<String, (bool, String)>,
    pub(crate) onboarding_step: usize,
    pub(crate) onboarding_lang: String,
    pub(crate) mic_test_running: bool,
    pub(crate) mic_test_level: f32,
    pub(crate) mic_test_peak: f32,
    pub(crate) mic_test_text: String,
    pub(crate) mic_test_message: String,
    pub(crate) rep_heard_input: Entity<TextInput>,
    pub(crate) rep_write_input: Entity<TextInput>,
    pub(crate) hf_mirror_input: Entity<TextInput>,
    pub(crate) hf_mirror_synced: String,
    pub(crate) http_proxy_input: Entity<TextInput>,
    pub(crate) http_proxy_synced: String,
    pub(crate) update_notes_open: bool,
    pub(crate) overlay: Option<Entity<OverlayView>>,
    pub(crate) overlay_mode: OverlayMode,
    pub(crate) overlay_until: Option<(Instant, OverlayMode)>,
    pub(crate) overlay_frame: u64,
}

impl Focusable for AppView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl AppView {
    pub fn new(cx: &mut Context<Self>, overlay: Option<Entity<OverlayView>>) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        let sink: EventSink = Arc::new(move |ev| {
            let _ = tx.send(ev);
        });
        let svc = AppService::new(sink);
        let settings = svc.settings();
        let palette = Palette::from_theme(&settings.theme);
        cx.set_global(ThemeGlobal(palette));
        super::theme::apply_kit_theme(&palette, cx);

        let search_input = cx.new(|cx| TextInput::new(cx, "Search captures..."));
        let file_input = cx.new(|cx| {
            TextInput::new(cx, "Choose an audio or video file, or paste a path...")
        });
        let hotwords_input = cx.new(|cx| TextInput::new(cx, "Optional words or names to bias..."));
        let initial_hotwords = settings.hotwords.clone().unwrap_or_default();
        hotwords_input.update(cx, |i, cx| i.set_text(&initial_hotwords, cx));
        let edit_input = cx.new(|cx| TextInput::new(cx, "Your transcription appears here. You can edit it."));
        let capture_edit_input = cx.new(|cx| TextInput::new(cx, "Edit capture text..."));
        let rep_heard_input = cx.new(|cx| TextInput::new(cx, "When I say... (e.g. jet hub)"));
        let rep_write_input = cx.new(|cx| TextInput::new(cx, "Write... (e.g. GitHub)"));
        let initial_mirror = settings.hf_mirror.clone();
        let hf_mirror_input = cx.new(|cx| TextInput::new(cx, "Default (https://huggingface.co)"));
        hf_mirror_input.update(cx, |i, cx| i.set_text(&initial_mirror, cx));
        let initial_proxy = settings.http_proxy.clone();
        let http_proxy_input = cx.new(|cx| TextInput::new(cx, "Optional, e.g. http://127.0.0.1:7890"));
        http_proxy_input.update(cx, |i, cx| i.set_text(&initial_proxy, cx));
        let onboarding_lang = settings.language.clone();

        let hk_svc = svc.clone();
        hotkey::install_hotkeys(
            hotkey::HotkeyConfig {
                main: settings.hotkey_chord.clone(),
                paste_last: settings.paste_last_hotkey.clone(),
                cancel: settings.cancel_hotkey.clone(),
            },
            Arc::new(move |action| hk_svc.handle_hotkey_action(action)),
            svc.recording_flag(),
        );

        let view = Self {
            svc: svc.clone(),
            rx,
            palette,
            view: View::Dictate,
            dictation_tab: DictateTab::Voice,
            settings_tab: SettingsTab::General,
            focus_handle: cx.focus_handle(),
            settings: settings.clone(),
            settings_rev_seen: svc.settings_revision(),
            history: svc.history(),
            models: Vec::new(),
            vocals_ready: models::separator_downloaded(),
            model_state: svc.model_state(),
            downloads: HashMap::new(),
            status: "Ready".into(),
            status_variant: "success".into(),
            listening: false,
            audio_level: 0.0,
            transcribing: false,
            last_transcription: String::new(),
            last_meta: String::new(),
            file: FileUi::default(),
            file_busy: false,
            phone: svc.phone_status(),
            phone_qr: None,
            hardware: svc.hardware(),
            audio_devices: svc.audio_devices(),
            default_audio_device: svc.default_audio_device(),
            logs: svc.logs(),
            logs_scroll: ScrollHandle::new(),
            captures_scroll: ScrollHandle::new(),
            toasts: Vec::new(),
            toast_seq: 0,
            update: svc.update_snapshot(),
            tuning_open: false,
            search_input,
            search_query: String::new(),
            file_input,
            hotwords_input,
            hotwords_last_synced: initial_hotwords,
            edit_input,
            edit_last_synced: String::new(),
            selected_capture: None,
            confirm_delete_model: None,
            confirm_clear_history: false,
            hotkey_capture: false,
            hotkey_capture_field: HotkeyField::Main,
            hotkey_capture_display: String::new(),
            captures_page: 0,
            captures_starred_only: false,
            editing_capture: false,
            capture_edit_input,
            verify_results: HashMap::new(),
            onboarding_step: 0,
            onboarding_lang,
            mic_test_running: false,
            mic_test_level: 0.0,
            mic_test_peak: 0.0,
            mic_test_text: String::new(),
            mic_test_message: String::new(),
            rep_heard_input,
            rep_write_input,
            hf_mirror_input,
            hf_mirror_synced: initial_mirror,
            http_proxy_input,
            http_proxy_synced: initial_proxy,
            update_notes_open: false,
            overlay,
            overlay_mode: OverlayMode::Hidden,
            overlay_until: None,
            overlay_frame: 0,
        };

        cx.on_app_quit(|this, _cx| {
            this.svc.shutdown();
            async {}
        })
        .detach();

        let tray_svc = svc.clone();
        crate::tray::start_tray(
            crate::tray::show_main_window,
            move || tray_svc.toggle_listening(),
            crate::tray::request_exit,
        );

        svc.refresh_models();
        svc.start();
        view
    }

    pub fn pump(&mut self, cx: &mut Context<Self>) -> bool {
        let mut changed = false;
        while let Ok(ev) = self.rx.try_recv() {
            // Audio level ticks only affect the visible voice meter; do not
            // re-render the whole page (Captures, Models, Phone...) 20x/second
            // while recording. The floating overlay is a separate view and is
            // updated below on every tick.
            let needs_render = match &ev {
                AppEvent::AudioLevel(_) => {
                    (self.view == View::Dictate && self.dictation_tab == DictateTab::Voice)
                        || self.mic_test_running
                        || (!self.settings.onboarding_completed && self.onboarding_step == 1)
                }
                _ => true,
            };
            self.handle_event(ev, cx);
            if needs_render {
                changed = true;
            }
        }

        let before_toasts = self.toasts.len();
        self.toasts
            .retain(|t| t.created.elapsed() < Duration::from_secs(5));
        if self.toasts.len() != before_toasts {
            changed = true;
        }

        if self.search_input.read(cx).content() != self.search_query.as_str() {
            self.search_query = self.search_input.read(cx).content().to_string();
            self.captures_page = 0;
            changed = true;
        }

        let mirror_content = self.hf_mirror_input.read(cx).content().to_string();
        if mirror_content != self.hf_mirror_synced {
            self.hf_mirror_synced = mirror_content.clone();
            self.svc.set_setting("hf_mirror", &json!(mirror_content));
            self.settings = self.svc.settings();
            self.settings_rev_seen = self.svc.settings_revision();
            changed = true;
        }

        let proxy_content = self.http_proxy_input.read(cx).content().to_string();
        if proxy_content != self.http_proxy_synced {
            self.http_proxy_synced = proxy_content.clone();
            self.svc.set_setting("http_proxy", &json!(proxy_content));
            self.settings = self.svc.settings();
            self.settings_rev_seen = self.svc.settings_revision();
            changed = true;
        }

        let hotwords_changed =
            self.hotwords_input.read(cx).content() != self.hotwords_last_synced.as_str();
        if hotwords_changed {
            let content = self.hotwords_input.read(cx).content().to_string();
            self.hotwords_last_synced = content.clone();
            let val = if content.trim().is_empty() {
                Value::Null
            } else {
                Value::String(content)
            };
            self.svc.set_setting("hotwords", &val);
            self.settings = self.svc.settings();
            self.settings_rev_seen = self.svc.settings_revision();
            changed = true;
        }

        // Inline editing: when the latest result box changes, save the edit to Captures.
        if !self.last_transcription.is_empty()
            && self.edit_input.read(cx).content() != self.edit_last_synced.as_str()
        {
            let edited = self.edit_input.read(cx).content().to_string();
            self.edit_last_synced = edited.clone();
            self.last_transcription = edited.clone();
            if !edited.trim().is_empty() {
                self.svc.update_latest_capture(&edited);
            }
            changed = true;
        }

        let latest_rev = self.svc.settings_revision();
        if latest_rev != self.settings_rev_seen {
            self.settings_rev_seen = latest_rev;
            self.settings = self.svc.settings();
            changed = true;
        }

        if let Some((until, _)) = &self.overlay_until {
            if Instant::now() >= *until {
                self.overlay_until = None;
                changed = true;
            }
        }
        self.overlay_frame = self.overlay_frame.wrapping_add(1);
        let next_mode = if self.listening {
            OverlayMode::Listening
        } else if self.transcribing {
            OverlayMode::Transcribing
        } else if let Some((_, mode)) = &self.overlay_until {
            mode.clone()
        } else {
            OverlayMode::Hidden
        };
        if next_mode != self.overlay_mode {
            let hiding = next_mode == OverlayMode::Hidden;
            self.overlay_mode = next_mode.clone();
            crate::tray::set_overlay_visible(!hiding);
            changed = true;
        }
        if let Some(overlay) = self.overlay.clone() {
            let level = self.audio_level;
            let frame = self.overlay_frame;
            overlay.update(cx, |view, cx| {
                view.apply(next_mode, level, frame, cx);
            });
        }

        if changed {
            self.apply_theme(cx);
            cx.notify();
        }
        changed
    }

    fn handle_event(&mut self, ev: AppEvent, cx: &mut Context<Self>) {
        match ev {
            AppEvent::Status { text, variant } => {
                self.status = text;
                self.status_variant = variant;
            }
            AppEvent::Log(line) => {
                self.logs.push(line);
                if self.logs.len() > 2000 {
                    let excess = self.logs.len() - 2000;
                    self.logs.drain(0..excess);
                }
                if self.view == View::Settings && self.settings_tab == SettingsTab::Logs {
                    self.logs_scroll.scroll_to_bottom();
                }
            }
            AppEvent::Models(list) => {
                self.models = list;
            }
            AppEvent::Vocals(ready) => {
                self.vocals_ready = ready;
            }
            AppEvent::ModelState(ms) => {
                self.model_state = ms;
            }
            AppEvent::Download(p) => {
                if p.status == "done" || p.status == "error" || p.status == "cancelled" {
                    self.downloads.remove(&p.composite);
                } else {
                    self.downloads.insert(p.composite.clone(), p);
                }
            }
            AppEvent::Listening { listening, source } => {
                if source == "mic" {
                    self.listening = listening;
                } else if source == "mic_test" {
                    self.mic_test_running = listening;
                    if !listening {
                        self.mic_test_level = 0.0;
                    }
                }
            }
            AppEvent::AudioLevel(level) => {
                self.audio_level = level;
                if self.mic_test_running {
                    self.mic_test_level = level;
                }
            }
            AppEvent::MicTestResult { peak_level, text } => {
                self.mic_test_running = false;
                self.mic_test_level = 0.0;
                self.mic_test_peak = peak_level;
                if peak_level < 0.003 {
                    self.mic_test_message =
                        "We couldn't hear anything. Speak a little louder, move closer to the mic, or pick another microphone.".into();
                    self.mic_test_text.clear();
                } else {
                    self.mic_test_message = format!(
                        "Microphone is working! Peak loudness: {:.0}%.",
                        (peak_level * 100.0).min(100.0)
                    );
                    self.mic_test_text = text.unwrap_or_default();
                }
            }
            AppEvent::ModelVerified {
                model,
                ok,
                message,
            } => {
                self.verify_results.insert(model, (ok, message));
            }
            AppEvent::Transcribing(b) => {
                self.transcribing = b;
            }
            AppEvent::Transcription { text, meta } => {
                if !text.trim().is_empty() {
                    self.overlay_until = Some((
                        Instant::now() + Duration::from_millis(3500),
                        OverlayMode::Done("Transcription ready".into()),
                    ));
                }
                self.last_transcription = text.clone();
                self.last_meta = meta;
                self.edit_last_synced = text.clone();
                self.edit_input
                    .update(cx, |input, cx| input.set_text(&text, cx));
            }
            AppEvent::History(h) => {
                self.history = h;
                if let Some(sel) = &self.selected_capture {
                    let exists = self.history.iter().any(|e| &e.ts == sel);
                    if !exists {
                        self.selected_capture = None;
                        self.editing_capture = false;
                    }
                }
            }
            AppEvent::FileProgress {
                status,
                message,
                progress,
                elapsed,
                file_name,
            } => {
                self.file.status = status;
                self.file.message = message;
                self.file.progress = progress;
                self.file.elapsed = elapsed;
                if !file_name.is_empty() {
                    self.file.file_name = file_name;
                }
            }
            AppEvent::FileBusy(b) => {
                self.file_busy = b;
            }
            AppEvent::Phone(status) => {
                if status.running && !status.url.is_empty() {
                    let need = self
                        .phone_qr
                        .as_ref()
                        .map(|(url, _)| url != &status.url)
                        .unwrap_or(true);
                    if need {
                        if let Some(matrix) = qr_matrix(&status.url) {
                            self.phone_qr = Some((status.url.clone(), matrix));
                        }
                    }
                } else if !status.running {
                    self.phone_qr = None;
                }
                self.phone = status;
            }
            AppEvent::Hardware {
                hardware,
                audio_devices,
                default_audio_device,
            } => {
                self.hardware = hardware;
                self.audio_devices = audio_devices;
                self.default_audio_device = default_audio_device;
            }
            AppEvent::Update(snap) => {
                self.update = snap;
            }
            AppEvent::Toast {
                title,
                message,
                variant,
            } => {
                if variant == "error" && !message.trim().is_empty() {
                    let short: String = message.chars().take(80).collect();
                    self.overlay_until = Some((
                        Instant::now() + Duration::from_millis(5000),
                        OverlayMode::Error(short),
                    ));
                }
                self.toast_seq += 1;
                self.toasts.push(Toast {
                    id: self.toast_seq,
                    title,
                    message,
                    variant,
                    created: Instant::now(),
                });
                if self.toasts.len() > 5 {
                    let excess = self.toasts.len() - 5;
                    self.toasts.drain(0..excess);
                }
            }
        }
        let _ = cx;
    }

    pub fn apply_theme(&mut self, cx: &mut Context<Self>) {
        let next = Palette::from_theme(&self.settings.theme);
        if next != self.palette {
            self.palette = next;
            cx.set_global(ThemeGlobal(next));
            super::theme::apply_kit_theme(&next, cx);
        }
    }

    pub fn reload_settings(&mut self, cx: &mut Context<Self>) {
        self.settings = self.svc.settings();
        self.settings_rev_seen = self.svc.settings_revision();
        let mirror = self.settings.hf_mirror.clone();
        self.hf_mirror_synced = mirror.clone();
        self.hf_mirror_input.update(cx, |i, cx| i.set_text(&mirror, cx));
        let proxy = self.settings.http_proxy.clone();
        self.http_proxy_synced = proxy.clone();
        self.http_proxy_input.update(cx, |i, cx| i.set_text(&proxy, cx));
        self.apply_theme(cx);
        cx.notify();
    }

    pub fn begin_hotkey_capture(&mut self, field: HotkeyField, window: &mut Window, cx: &mut Context<Self>) {
        self.hotkey_capture = true;
        self.hotkey_capture_field = field;
        self.hotkey_capture_display = "Press a key combination...".into();
        hotkey::set_capture_paused(true);
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub fn end_hotkey_capture(&mut self, cx: &mut Context<Self>) {
        self.hotkey_capture = false;
        self.hotkey_capture_display.clear();
        hotkey::set_capture_paused(false);
        cx.notify();
    }

    pub fn set_tuning(&mut self, key: &str, value: Value, cx: &mut Context<Self>) {
        self.svc.set_setting(key, &value);
        self.reload_settings(cx);
    }

    pub fn set_global_setting(&mut self, key: &str, value: Value, cx: &mut Context<Self>) {
        self.svc.set_setting(key, &value);
        self.reload_settings(cx);
    }

    pub fn sync_hotwords(&mut self, cx: &mut Context<Self>) {
        let desired = self.settings.voice_profile.hotwords.clone().unwrap_or_default();
        self.hotwords_last_synced = desired.clone();
        self.hotwords_input.update(cx, |i, cx| i.set_text(&desired, cx));
    }

    fn on_root_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.hotkey_capture {
            return;
        }
        let field = self.hotkey_capture_field;
        let key = event.keystroke.key.as_str();
        if key == "escape" {
            self.end_hotkey_capture(cx);
            return;
        }
        if (key == "backspace" || key == "delete") && !field.is_main() {
            self.end_hotkey_capture(cx);
            self.svc.set_setting(field.setting_key(), &Value::Null);
            self.reload_settings(cx);
            return;
        }
        let m = &event.keystroke.modifiers;
        let mods: Vec<String> = [
            (m.control, "Ctrl"),
            (m.alt, "Alt"),
            (m.shift, "Shift"),
            (m.platform, "Win"),
        ]
        .into_iter()
        .filter(|(on, _)| *on)
        .map(|(_, label)| label.to_string())
        .collect();
        if matches!(
            key,
            "control" | "ctrl" | "alt" | "shift" | "platform" | "meta" | "win" | "super"
        ) {
            self.hotkey_capture_display = if mods.is_empty() {
                "Press a key combination...".into()
            } else {
                format!("{} + ...", mods.join(" + "))
            };
            cx.notify();
            return;
        }
        if let Some(csv) = chord_from_keystroke(&event.keystroke) {
            let overlaps_other = match field {
                HotkeyField::Main => {
                    self.settings.paste_last_hotkey.as_deref() == Some(csv.as_str())
                        || self.settings.cancel_hotkey.as_deref() == Some(csv.as_str())
                }
                HotkeyField::PasteLast => {
                    self.settings.hotkey_chord.as_deref() == Some(csv.as_str())
                        || self.settings.cancel_hotkey.as_deref() == Some(csv.as_str())
                }
                HotkeyField::Cancel => {
                    self.settings.hotkey_chord.as_deref() == Some(csv.as_str())
                        || self.settings.paste_last_hotkey.as_deref() == Some(csv.as_str())
                }
            };
            self.end_hotkey_capture(cx);
            self.svc.set_setting(field.setting_key(), &json!(csv));
            self.reload_settings(cx);
            if overlaps_other {
                self.push_local_toast(
                    "Shortcuts overlap",
                    "Two shortcuts use the same keys. One of them may not trigger — pick a different combination.",
                    "warning",
                    cx,
                );
            }
        } else {
            self.hotkey_capture_display = "Use Ctrl, Alt, or Win with a letter, digit, or F-key".into();
            cx.notify();
        }
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> Div {
        let p = self.palette;
        let nav_items = [
            (View::Dictate, super::icons::MIC, "Dictate"),
            (View::Captures, super::icons::HISTORY, "Captures"),
            (View::PhoneMic, super::icons::PHONE, "Phone"),
            (View::Models, super::icons::LAYERS, "Models"),
            (View::Settings, super::icons::SETTINGS, "Settings"),
        ];
        let mut nav = div()
            .flex()
            .flex_col()
            .items_start()
            .w(px(214.))
            .h_full()
            .flex_none()
            .bg(rgb(p.sidebar))
            .pt_4()
            .px(px(10.))
            .gap(px(2.));
        let logo = div()
            .flex()
            .items_center()
            .gap(px(9.))
            .px(px(8.))
            .mb_5()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(24.))
                    .rounded(px(7.))
                    .bg(rgb(p.accent))
                    .text_color(rgb(p.accent_fg))
                    .text_size(px(13.))
                    .font_weight(FontWeight::BOLD)
                    .child("W"),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.fg))
                    .child("WinWhisperFlow"),
            );
        nav = nav.child(logo);
        for (target, glyph, label) in nav_items {
            let active = self.view == target;
            let bg = if active {
                p.row_selected()
            } else {
                rgb(p.card).opacity(0.0)
            };
            let hover_bg = rgb(p.bg_hover());
            let glyph_color = if active { p.fg } else { p.muted_fg };
            let label_color = if active { p.fg } else { p.muted_fg };
            let item = div()
                .id(SharedString::from(format!("nav-{label}")))
                .flex()
                .items_center()
                .gap(px(10.))
                .w_full()
                .h(px(34.))
                .px(px(10.))
                .rounded(px(8.))
                .bg(bg)
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .child(super::icons::icon(glyph, 16.0, glyph_color))
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .text_color(rgb(label_color))
                        .font_weight(if active {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .child(label),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.view = target;
                    cx.notify();
                }));
            nav = nav.child(item);
        }
        nav = nav.child(div().flex_1());
        let dot_color = if self.model_state.loading {
            p.warning
        } else if self.model_state.model_id.is_some() {
            p.success
        } else if self.model_state.standby {
            p.muted_fg
        } else {
            p.muted_fg
        };
        let status_text = if self.model_state.loading {
            "Loading model".to_string()
        } else if let Some(id) = &self.model_state.model_id {
            format!("{} ready", models::display_name(id))
        } else if self.model_state.standby {
            "Resting to save memory".to_string()
        } else {
            "No model loaded".to_string()
        };
        nav.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .w_full()
                .px(px(10.))
                .pb_4()
                .pt_2()
                .child(div().size(px(7.)).rounded_full().bg(rgb(dot_color)))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(rgb(p.muted_fg))
                        .child(status_text)
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis(),
                ),
        )
    }

    fn view_meta(&self) -> (&'static str, &'static str) {
        match self.view {
            View::Dictate => (
                "Dictate",
                "Speak, and your words appear in any app. Everything stays on this PC.",
            ),
            View::Captures => (
                "Captures",
                "Every transcription is saved here. Copy, review, or remove them.",
            ),
            View::Models => (
                "Models",
                "Choose the speech model. Bigger models are more accurate but slower.",
            ),
            View::PhoneMic => (
                "Phone Mic",
                "Use your phone as a wireless microphone for this PC.",
            ),
            View::Settings => (
                "Settings",
                "Tune how WinWhisperFlow looks, listens, and behaves.",
            ),
        }
    }

    fn render_header(&self) -> Div {
        let p = self.palette;
        let (heading, sub) = self.view_meta();
        let model_label = match &self.model_state.model_id {
            Some(id) if self.model_state.loading => format!("Loading {}...", models::display_name(id)),
            Some(id) => models::display_name(id),
            None if self.model_state.loading => "Loading...".into(),
            None if self.model_state.standby => "Resting".into(),
            None => "No model".into(),
        };
        let backend_label = if self.model_state.backend.is_empty() {
            "Rust"
        } else {
            self.model_state.backend.as_str()
        };
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .h(px(64.))
            .px(px(24.))
            .flex_none()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .flex_1()
                    .min_w(px(0.))
                    .child(widgets::title(heading, &p))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .line_height(px(17.))
                            .text_color(rgb(p.muted_fg))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(sub),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_none()
                    .child(badge_soft(
                        format!("{backend_label} · {model_label}"),
                        if self.model_state.model_id.is_some() || self.model_state.loading {
                            p.accent
                        } else {
                            p.muted_fg
                        },
                    ))
                    .child(widgets::status_pill(
                        self.status.clone(),
                        &self.status_variant,
                        &p,
                    )),
            )
    }

    fn render_update_banner(&self, cx: &mut Context<Self>) -> Option<Div> {
        let p = self.palette;
        let st = &self.update;
        let status = st.status.as_str();
        if status.is_empty() || status == "up_to_date" {
            return None;
        }
        if status == "available" {
            let info = st.info.clone()?;
            let version = info.version.clone();
            return Some(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .px_6()
                    .py_2()
                    .flex_none()
                    .bg(rgb(p.accent).opacity(0.14))
                    .border_b_1()
                    .border_color(rgb(p.accent).opacity(0.35))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .flex_1()
                            .min_w(px(0.))
                            .child(widgets::badge_soft("Update", p.accent))
                            .child(widgets::text(
                                format!("Version {version} is available to download."),
                                12.5,
                                p.fg,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                widgets::small_btn(
                                    "update-download",
                                    "Download update",
                                    BtnKind::Primary,
                                    &p,
                                    cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.svc.download_update();
                                        cx.notify();
                                    }),
                                ),
                            )
                            .child(widgets::small_btn(
                                "update-notes-toggle",
                                "What's new",
                                BtnKind::Ghost,
                                &p,
                                cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.update_notes_open = !this.update_notes_open;
                                    cx.notify();
                                }),
                            )),
                    ),
            );
        }
        if status == "downloading" {
            return Some(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_6()
                    .py_2()
                    .flex_none()
                    .bg(rgb(p.card))
                    .border_b_1()
                    .border_color(rgb(p.border))
                    .child(widgets::text(
                        format!("Downloading update... {}%", st.progress),
                        12.5,
                        p.fg,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .max_w(px(260.))
                            .child(widgets::progress_bar(st.progress as f32 / 100.0, &p)),
                    ),
            );
        }
        if status == "ready" {
            return Some(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .px_6()
                    .py_2()
                    .flex_none()
                    .bg(rgb(p.success).opacity(0.14))
                    .border_b_1()
                    .border_color(rgb(p.success).opacity(0.35))
                    .child(widgets::text(
                        "Update downloaded. Restart to finish installing.",
                        12.5,
                        p.fg,
                    ))
                    .child(widgets::small_btn(
                        "update-apply",
                        "Restart & update",
                        BtnKind::Success,
                        &p,
                        cx.listener(|this, _: &ClickEvent, _, _cx| {
                            this.svc.apply_update();
                        }),
                    )),
            );
        }
        if status == "error" {
            let err = st.error.clone().unwrap_or_else(|| "Update failed.".into());
            return Some(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .px_6()
                    .py_2()
                    .flex_none()
                    .bg(rgb(p.destructive).opacity(0.12))
                    .border_b_1()
                    .border_color(rgb(p.destructive).opacity(0.35))
                    .child(widgets::text(format!("Update failed: {err}"), 12.5, p.fg))
                    .child(widgets::small_btn(
                        "update-retry",
                        "Try again",
                        BtnKind::Secondary,
                        &p,
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.svc.check_for_updates();
                            cx.notify();
                        }),
                    )),
            );
        }
        None
    }

    fn render_overlay(&self, _cx: &mut Context<Self>) -> Option<Div> {
        None
    }

    fn render_toasts(&self, p: &Palette) -> Option<Div> {
        if self.toasts.is_empty() {
            return None;
        }
        let mut col = div()
            .flex()
            .flex_col()
            .gap_2()
            .items_end();
        for toast in &self.toasts {
            let color = p.variant_hex(&toast.variant);
            col = col.child(
                div()
                    .flex()
                    .items_start()
                    .gap_3()
                    .w(px(340.))
                    .p_4()
                    .rounded(px(18.))
                    .bg(p.glass_strong())
                    .border_1()
                    .border_color(rgb(color).opacity(0.5))
                    .shadow_lg()
                    .child(
                        div()
                            .w(px(4.))
                            .h_full()
                            .min_h(px(34.))
                            .rounded_full()
                            .bg(rgb(color)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .flex_1()
                            .min_w(px(0.))
                            .child(
                                widgets::text(toast.title.clone(), 13.0, p.fg)
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(widgets::text(toast.message.clone(), 12.0, p.muted_fg)),
                    ),
            );
        }
        Some(
            div()
                .absolute()
                .bottom(px(20.))
                .right(px(20.))
                .flex()
                .flex_col()
                .items_end()
                .child(col),
        )
    }

    fn render_body(&mut self, cx: &mut Context<Self>) -> Div {
        let content = match self.view {
            View::Dictate => self.render_dictate(cx),
            View::Captures => self.render_captures(cx),
            View::Models => self.render_models(cx),
            View::PhoneMic => self.render_phone(cx),
            View::Settings => self.render_settings(cx),
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_hidden()
            .child(content)
    }
}

impl Render for AppView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette_of(cx);
        self.palette = p;
        let sidebar = self.render_sidebar(cx);
        let header = self.render_header();
        let banner = self.render_update_banner(cx);
        let body = self.render_body(cx);
        let overlay = self.render_overlay(cx);
        let toasts = self.render_toasts(&p);

        let mut main = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .child(header);
        if let Some(b) = banner {
            main = main.child(b);
        }
        main = main.child(body);
        if self.update_notes_open {
            if let Some(info) = &self.update.info {
                let notes = if info.notes.trim().is_empty() {
                    "No release notes provided.".to_string()
                } else {
                    info.notes.clone()
                };
                let notes_panel = div()
                    .id("update-notes-panel")
                    .absolute()
                    .top(px(64.))
                    .right(px(24.))
                    .w(px(380.))
                    .max_h(px(300.))
                    .overflow_y_scroll()
                    .p_4()
                    .rounded(px(18.))
                    .bg(p.glass_strong())
                    .border_1()
                    .border_color(p.glass_border())
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(widgets::bold(
                                format!("What's new in {}", info.version),
                                13.5,
                                p.fg,
                            ))
                            .child(widgets::small_btn(
                                "update-notes-close",
                                "Close",
                                BtnKind::Ghost,
                                &p,
                                cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.update_notes_open = false;
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(widgets::text(notes, 12.0, p.muted_fg));
                main = main.child(notes_panel);
            }
        }

        let panel = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .mt(px(10.))
            .mr(px(10.))
            .mb(px(10.))
            .rounded(px(14.))
            .bg(rgb(p.bg))
            .border_1()
            .border_color(rgb(p.border))
            .overflow_hidden()
            .child(main);

        let mut root = div()
            .id("app-root")
            .track_focus(&self.focus_handle)
            .key_context("AppRoot")
            .on_key_down(cx.listener(Self::on_root_key_down))
            .relative()
            .flex()
            .size_full()
            .bg(rgb(p.sidebar))
            .text_color(rgb(p.fg))
            .overflow_hidden()
            .child(sidebar)
            .child(panel);
        if let Some(o) = overlay {
            root = root.child(o);
        }
        if !self.settings.onboarding_completed {
            root = root.child(self.render_onboarding(cx));
        }
        if let Some(t) = toasts {
            root = root.child(t);
        }
        root
    }
}

pub fn page_scroll(id: &'static str, content: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .w_full()
        .child(
            div()
                .id(id)
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .overflow_y_scroll()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(14.))
                        .px(px(24.))
                        .py(px(16.))
                        .w_full()
                        .max_w(px(960.))
                        .child(content),
                ),
        )
}

pub fn language_cycle_value(current: &str, dir: i32) -> String {
    let idx = LANGUAGES
        .iter()
        .position(|(c, _)| *c == current)
        .unwrap_or(0) as i32;
    let len = LANGUAGES.len() as i32;
    let next = (idx + dir).rem_euclid(len) as usize;
    LANGUAGES[next].0.to_string()
}

pub fn profile_default_json() -> Value {
    serde_json::to_value(Profile::voice_default()).unwrap_or_else(|_| json!({}))
}

pub fn default_models_dir_display() -> String {
    paths::default_models_root().to_string_lossy().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_cycle_wraps_both_ways() {
        assert_eq!(language_cycle_value("auto", -1), LANGUAGES[LANGUAGES.len() - 1].0);
        assert_eq!(language_cycle_value("en", -1), "auto");
        assert_eq!(language_cycle_value("en", 1), "es");
        assert_eq!(language_cycle_value("unknown", 1), "en");
        assert_eq!(language_label("en"), "English");
        assert_eq!(language_label("xx"), "xx");
    }

    #[test]
    fn hotkey_display_falls_back_to_default() {
        assert_eq!(format_hotkey(None), "Ctrl + Alt + S");
        assert_eq!(format_hotkey(Some("  ")), "Ctrl + Alt + S");
        assert_eq!(format_hotkey(Some("ControlLeft,ShiftLeft,KeyK")), "Ctrl + Shift + K");
        assert_eq!(format_hotkey(Some("MetaLeft,Digit5")), "Win + 5");
    }

    #[test]
    fn hotkey_capture_requires_modifier_and_supported_key() {
        assert_eq!(
            chord_from_parts("s", true, true, false, false).as_deref(),
            Some("ControlLeft,AltLeft,KeyS")
        );
        assert_eq!(
            chord_from_parts("F9", true, false, true, false).as_deref(),
            Some("ControlLeft,ShiftLeft,F9")
        );
        assert_eq!(
            chord_from_parts("7", false, true, false, false).as_deref(),
            Some("AltLeft,Digit7")
        );
        assert_eq!(
            chord_from_parts("space", false, false, false, true).as_deref(),
            Some("MetaLeft,Space")
        );
        assert!(chord_from_parts("s", false, false, true, false).is_none());
        assert!(chord_from_parts("escape", true, false, false, false).is_none());
        assert!(chord_from_parts("F25", true, false, false, false).is_none());
        assert!(chord_from_parts("control", true, false, false, false).is_none());
    }

    #[test]
    fn qr_matrix_has_square_shape() {
        let m = qr_matrix("https://192.168.1.5:8766/").unwrap();
        assert!(!m.is_empty());
        assert!(m.iter().all(|row| row.len() == m.len()));
        assert!(m.iter().flatten().any(|&dark| dark));
    }

    #[test]
    fn source_labels_are_human_readable() {
        assert_eq!(source_label("mic"), "Mic");
        assert_eq!(source_label("phone"), "Phone");
        assert_eq!(source_label("file"), "File");
        assert_eq!(source_label("anything-else"), "Text");
    }
}
