use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Profile {
    pub temperature: f64,
    pub no_speech_threshold: f64,
    pub log_prob_threshold: f64,
    pub compression_ratio_threshold: f64,
    pub condition_on_previous_text: bool,
    pub hotwords: Option<String>,
}

impl Default for Profile {
    fn default() -> Self {
        Self::voice_default()
    }
}

impl Profile {
    pub fn voice_default() -> Self {
        Self {
            temperature: 0.0,
            no_speech_threshold: 0.45,
            log_prob_threshold: -0.8,
            compression_ratio_threshold: 2.4,
            condition_on_previous_text: true,
            hotwords: None,
        }
    }

    /// Profile for transcribing music: tolerant of singing and noise so
    /// lyrics are not dropped as "no speech".
    pub fn music_default() -> Self {
        Self {
            temperature: 0.0,
            no_speech_threshold: 0.6,
            log_prob_threshold: -1.0,
            compression_ratio_threshold: 2.4,
            condition_on_previous_text: false,
            hotwords: None,
        }
    }

    pub fn clamp(&mut self) {
        self.temperature = clamp_finite(self.temperature, 0.0, 1.0);
        self.no_speech_threshold = clamp_finite(self.no_speech_threshold, 0.0, 1.0);
        self.log_prob_threshold = clamp_finite(self.log_prob_threshold, -10.0, 0.0);
        self.compression_ratio_threshold = clamp_finite(self.compression_ratio_threshold, 0.0, 10.0);
        self.hotwords = self
            .hotwords
            .take()
            .map(|h| h.trim().to_string())
            .filter(|h| !h.is_empty());
    }

    pub fn apply(&mut self, key: &str, value: &Value) -> bool {
        match key {
            "temperature" => self.temperature = value.as_f64().unwrap_or(self.temperature),
            "no_speech_threshold" => {
                self.no_speech_threshold = value.as_f64().unwrap_or(self.no_speech_threshold)
            }
            "log_prob_threshold" => {
                self.log_prob_threshold = value.as_f64().unwrap_or(self.log_prob_threshold)
            }
            "compression_ratio_threshold" => {
                self.compression_ratio_threshold =
                    value.as_f64().unwrap_or(self.compression_ratio_threshold)
            }
            "condition_on_previous_text" => {
                self.condition_on_previous_text =
                    value.as_bool().unwrap_or(self.condition_on_previous_text)
            }
            "hotwords" => {
                self.hotwords = value
                    .as_str()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            }
            _ => return false,
        }
        self.clamp();
        true
    }

    pub fn to_json(&self) -> Value {
        serde_json::to_value(self).unwrap_or_else(|_| json!({}))
    }
}

fn clamp_finite(v: f64, lo: f64, hi: f64) -> f64 {
    if !v.is_finite() {
        return lo;
    }
    v.clamp(lo, hi)
}

fn clean_chord(value: Option<String>) -> Option<String> {
    value
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty())
}

fn clean_http_url(value: &str) -> String {
    let trimmed = value.trim().trim_end_matches('/');
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        trimmed.to_string()
    } else {
        String::new()
    }
}

/// Clean user word replacements: trim the spoken phrase, collapse whitespace,
/// drop empty/duplicate entries and enforce sane limits.
pub fn sanitize_replacements(list: Vec<Replacement>) -> Vec<Replacement> {
    let mut out: Vec<Replacement> = Vec::new();
    for r in list {
        let heard = r.heard.split_whitespace().collect::<Vec<_>>().join(" ");
        if heard.is_empty() {
            continue;
        }
        let heard: String = heard.chars().take(128).collect();
        let write: String = r.write.replace(['\r', '\n'], " ").chars().take(1000).collect();
        let key = heard.to_lowercase();
        if let Some(existing) = out.iter_mut().find(|e| e.heard.to_lowercase() == key) {
            existing.write = write;
        } else if out.len() < MAX_REPLACEMENTS {
            out.push(Replacement { heard, write });
        }
    }
    out
}

fn parse_chord_value(value: &Value) -> Option<Option<String>> {
    if value.is_null() {
        return Some(None);
    }
    if let Some(arr) = value.as_array() {
        let keys: Vec<String> = arr
            .iter()
            .filter_map(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        return Some(if keys.is_empty() {
            None
        } else {
            Some(keys.join(","))
        });
    }
    if let Some(s) = value.as_str() {
        let trimmed = s.trim();
        return Some(if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        });
    }
    None
}

/// One whole-phrase replacement applied to dictated text.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Replacement {
    pub heard: String,
    pub write: String,
}

impl Default for Replacement {
    fn default() -> Self {
        Self {
            heard: String::new(),
            write: String::new(),
        }
    }
}

pub const MAX_REPLACEMENTS: usize = 500;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    pub sfx: bool,
    pub auto_paste: bool,
    pub hotkey_chord: Option<String>,
    /// Run the speech model on the GPU (CUDA / Vulkan) when available.
    pub gpu_acceleration: bool,
    pub audio_device: i32,
    pub language: String,
    pub start_on_boot: bool,
    pub model_dir: Option<String>,
    #[serde(default)]
    pub settings_rev: u32,
    pub temperature: f64,
    pub no_speech_threshold: f64,
    pub log_prob_threshold: f64,
    pub compression_ratio_threshold: f64,
    pub condition_on_previous_text: bool,
    pub hotwords: Option<String>,
    pub voice_profile: Profile,
    #[serde(default = "Profile::music_default")]
    pub music_profile: Profile,
    pub model_unload_secs: u64,
    // --- text cleanup & output ---
    pub cleanup_enabled: bool,
    pub remove_filler_words: bool,
    pub remove_stutters: bool,
    pub spoken_formatting: bool,
    pub fix_casing: bool,
    /// Smart grammar fixing with the local AI text model (simple rules are the fallback).
    pub fix_grammar: bool,
    pub replacements: Vec<Replacement>,
    pub append_trailing_space: bool,
    pub auto_submit: bool,
    /// "plain", "bullets" or "numbered".
    pub output_format: String,
    // --- paste behaviour ---
    /// "ctrl_v" (default) or "shift_insert".
    pub paste_method: String,
    /// Put the previous clipboard text back after pasting instead of keeping
    /// the transcript on the clipboard.
    pub restore_clipboard: bool,
    /// Milliseconds to wait after focusing the target window before pasting.
    pub paste_delay_ms: u64,
    /// Press this key after pasting when `auto_submit` is on: "enter" or "ctrl_enter".
    pub submit_key: String,
    // --- shortcuts ---
    /// "toggle", "hold" (push-to-talk) or "hold_or_toggle".
    pub shortcut_mode: String,
    pub hold_threshold_ms: u64,
    pub paste_last_hotkey: Option<String>,
    pub cancel_hotkey: Option<String>,
    // --- audio capture ---
    pub vad_enabled: bool,
    pub long_form_chunking: bool,
    /// Keep the microphone stream open so recording starts instantly and the
    /// first syllable is not clipped (adds a short pre-roll buffer).
    pub keep_mic_warm: bool,
    // --- onboarding ---
    pub onboarding_completed: bool,
    // --- history ---
    pub history_limit: u64,
    /// 0 = keep forever.
    pub history_retention_days: u64,
    pub keep_recordings: bool,
    // --- model downloads ---
    /// Optional Hugging Face mirror base URL (empty = huggingface.co).
    pub hf_mirror: String,
    /// Optional HTTP proxy URL for model downloads (e.g. http://127.0.0.1:7890).
    pub http_proxy: String,
    /// Width of the navigation sidebar in logical pixels (drag its right edge).
    pub sidebar_width: f64,
}

impl Default for Settings {
    fn default() -> Self {
        let v = Profile::voice_default();
        Self {
            theme: "dark".into(),
            sfx: true,
            auto_paste: true,
            hotkey_chord: None,
            gpu_acceleration: true,
            audio_device: -1,
            language: "auto".into(),
            start_on_boot: false,
            model_dir: None,
            settings_rev: 2,
            temperature: v.temperature,
            no_speech_threshold: v.no_speech_threshold,
            log_prob_threshold: v.log_prob_threshold,
            compression_ratio_threshold: v.compression_ratio_threshold,
            condition_on_previous_text: v.condition_on_previous_text,
            hotwords: v.hotwords,
            voice_profile: Profile::voice_default(),
            music_profile: Profile::music_default(),
            model_unload_secs: 300,
            cleanup_enabled: true,
            remove_filler_words: true,
            remove_stutters: true,
            spoken_formatting: false,
            fix_casing: true,
            fix_grammar: true,
            replacements: Vec::new(),
            append_trailing_space: false,
            auto_submit: false,
            output_format: "plain".into(),
            paste_method: "ctrl_v".into(),
            restore_clipboard: false,
            paste_delay_ms: 80,
            submit_key: "enter".into(),
            shortcut_mode: "toggle".into(),
            hold_threshold_ms: 300,
            paste_last_hotkey: Some("ControlLeft,AltLeft,KeyV".into()),
            cancel_hotkey: None,
            vad_enabled: true,
            long_form_chunking: true,
            keep_mic_warm: false,
            onboarding_completed: false,
            history_limit: 200,
            history_retention_days: 0,
            keep_recordings: false,
            hf_mirror: String::new(),
            http_proxy: String::new(),
            sidebar_width: 214.0,
        }
    }
}

impl Settings {
    pub fn load_from(path: &Path) -> Self {
        let Ok(text) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut s: Settings = serde_json::from_str(&text).unwrap_or_default();
        // Rev 0 stored a raw list position (0 = first device, often a virtual
        // cable). Rev 1 uses -1 for "System default microphone".
        if s.settings_rev == 0 {
            s.audio_device = -1;
            s.settings_rev = 1;
        }
        // Rev 2 adds the first-run onboarding. Existing installs already know
        // the app, so only fresh installs (no settings file) see the wizard.
        if s.settings_rev < 2 {
            s.onboarding_completed = true;
            s.settings_rev = 2;
        }
        s.sanitize();
        s
    }

    pub fn load() -> Self {
        Self::load_from(&crate::paths::settings_path())
    }

    pub fn sanitize(&mut self) {
        self.temperature = clamp_finite(self.temperature, 0.0, 1.0);
        self.no_speech_threshold = clamp_finite(self.no_speech_threshold, 0.0, 1.0);
        self.log_prob_threshold = clamp_finite(self.log_prob_threshold, -10.0, 0.0);
        self.compression_ratio_threshold = clamp_finite(self.compression_ratio_threshold, 0.0, 10.0);
        if self.audio_device < -1 {
            self.audio_device = -1;
        }
        self.hotwords = self
            .hotwords
            .take()
            .map(|h| h.trim().to_string())
            .filter(|h| !h.is_empty());
        self.hotkey_chord = clean_chord(self.hotkey_chord.take());
        self.paste_last_hotkey = clean_chord(self.paste_last_hotkey.take());
        self.cancel_hotkey = clean_chord(self.cancel_hotkey.take());
        self.language = self.language.trim().to_string();
        if self.language.is_empty() {
            self.language = "auto".into();
        }
        self.model_dir = self
            .model_dir
            .take()
            .map(|d| d.trim().to_string())
            .filter(|d| !d.is_empty());
        if self.theme != "light" {
            self.theme = "dark".into();
        }
        if self.paste_method != "shift_insert" {
            self.paste_method = "ctrl_v".into();
        }
        if self.submit_key != "ctrl_enter" {
            self.submit_key = "enter".into();
        }
        self.paste_delay_ms = self.paste_delay_ms.min(2000);
        self.hf_mirror = clean_http_url(&self.hf_mirror);
        self.http_proxy = self.http_proxy.trim().to_string();
        if !self.http_proxy.is_empty()
            && !self.http_proxy.starts_with("http://")
            && !self.http_proxy.starts_with("https://")
            && !self.http_proxy.starts_with("socks5://")
            && !self.http_proxy.starts_with("socks5h://")
        {
            self.http_proxy = String::new();
        }
        if !matches!(self.shortcut_mode.as_str(), "hold" | "hold_or_toggle") {
            self.shortcut_mode = "toggle".into();
        }
        self.hold_threshold_ms = self.hold_threshold_ms.clamp(100, 2000);
        self.history_limit = self.history_limit.clamp(10, 5000);
        if self.history_retention_days > 3650 {
            self.history_retention_days = 0;
        }
        self.replacements = sanitize_replacements(std::mem::take(&mut self.replacements));
        if !matches!(self.output_format.as_str(), "bullets" | "numbered") {
            self.output_format = "plain".into();
        }
        self.model_unload_secs = self.model_unload_secs.min(86_400);
        self.sidebar_width = clamp_finite(self.sidebar_width, 176.0, 340.0);
        self.voice_profile.clamp();
        self.music_profile.clamp();
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".into());
        // Unique temp file per write so concurrent saves never clobber each other.
        let tmp = path.with_extension(format!("json.{}.tmp", uuid::Uuid::new_v4().simple()));
        if let Err(e) = fs::write(&tmp, json) {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        if let Err(e) = fs::rename(&tmp, path) {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        Ok(())
    }

    pub fn save(&self) {
        let _ = self.save_to(&crate::paths::settings_path());
    }

    pub fn active_profile(&self) -> Profile {
        Profile {
            temperature: self.temperature,
            no_speech_threshold: self.no_speech_threshold,
            log_prob_threshold: self.log_prob_threshold,
            compression_ratio_threshold: self.compression_ratio_threshold,
            condition_on_previous_text: self.condition_on_previous_text,
            hotwords: self.hotwords.clone(),
        }
    }

    /// Profile used for music/lyric transcription.
    pub fn music_profile(&self) -> Profile {
        self.music_profile.clone()
    }

    pub fn copy_active_into(&mut self, _profile: &str) {
        self.voice_profile = self.active_profile();
    }

    pub fn apply_profile_to_flat(&mut self, _profile: &str) {
        let p = self.voice_profile.clone();
        self.temperature = p.temperature;
        self.no_speech_threshold = p.no_speech_threshold;
        self.log_prob_threshold = p.log_prob_threshold;
        self.compression_ratio_threshold = p.compression_ratio_threshold;
        self.condition_on_previous_text = p.condition_on_previous_text;
        self.hotwords = p.hotwords;
    }

    pub fn flat_json(&self) -> Value {
        json!({
            "theme": self.theme,
            "sfx": self.sfx,
            "auto_paste": self.auto_paste,
            "startup": self.start_on_boot,
            "model_unload_secs": self.model_unload_secs,
            "gpu_acceleration": self.gpu_acceleration,
            "audio_device": self.audio_device,
            "language": self.language,
            "temperature": self.temperature,
            "no_speech_threshold": self.no_speech_threshold,
            "log_prob_threshold": self.log_prob_threshold,
            "compression_ratio_threshold": self.compression_ratio_threshold,
            "condition_on_previous_text": self.condition_on_previous_text,
            "hotwords": self.hotwords,
        })
    }

    pub fn set_profile_values(&mut self, _profile: &str, values: &Value) {
        let Some(obj) = values.as_object() else {
            return;
        };
        for (k, v) in obj {
            self.voice_profile.apply(k, v);
        }
        self.voice_profile.clamp();
    }

    pub fn structured_flat_applies(&self, key: &str, value: &Value, profile: Option<&str>) -> bool {
        matches!(
            key,
            "temperature"
                | "no_speech_threshold"
                | "log_prob_threshold"
                | "compression_ratio_threshold"
                | "condition_on_previous_text"
                | "hotwords"
        ) && {
            let _ = (value, profile);
            true
        }
    }
}

pub fn apply_flat_setting(settings: &mut Settings, key: &str, value: &Value) -> bool {
    match key {
        "temperature" => settings.temperature = value.as_f64().unwrap_or(settings.temperature),
        "no_speech_threshold" => {
            settings.no_speech_threshold = value.as_f64().unwrap_or(settings.no_speech_threshold)
        }
        "log_prob_threshold" => {
            settings.log_prob_threshold = value.as_f64().unwrap_or(settings.log_prob_threshold)
        }
        "compression_ratio_threshold" => {
            settings.compression_ratio_threshold =
                value.as_f64().unwrap_or(settings.compression_ratio_threshold)
        }
        "condition_on_previous_text" => {
            settings.condition_on_previous_text =
                value.as_bool().unwrap_or(settings.condition_on_previous_text)
        }
        "hotwords" => {
            settings.hotwords = value
                .as_str()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        }
        "language" => {
            if let Some(s) = value.as_str() {
                settings.language = s.to_string();
            }
        }
        "auto_paste" => {
            if let Some(b) = value.as_bool() {
                settings.auto_paste = b;
            }
        }
        "sfx" => {
            if let Some(b) = value.as_bool() {
                settings.sfx = b;
            }
        }
        "theme" => {
            if let Some(s) = value.as_str() {
                settings.theme = if s == "light" { "light".into() } else { "dark".into() };
            }
        }
        "start_on_boot" => {
            if let Some(b) = value.as_bool() {
                settings.start_on_boot = b;
            }
        }
        "model_unload_secs" => {
            if let Some(n) = value.as_u64() {
                settings.model_unload_secs = n;
            } else if let Some(n) = value.as_i64() {
                settings.model_unload_secs = n.max(0) as u64;
            }
        }
        "audio_device" => {
            if let Some(i) = value.as_i64() {
                settings.audio_device = i.clamp(-1, 64) as i32;
            }
        }
        "gpu_acceleration" => {
            if let Some(b) = value.as_bool() {
                settings.gpu_acceleration = b;
            }
        }
        "hotkey_chord" => match parse_chord_value(value) {
            Some(v) => settings.hotkey_chord = v,
            None => return false,
        },
        "paste_last_hotkey" => match parse_chord_value(value) {
            Some(v) => settings.paste_last_hotkey = v,
            None => return false,
        },
        "cancel_hotkey" => match parse_chord_value(value) {
            Some(v) => settings.cancel_hotkey = v,
            None => return false,
        },
        "cleanup_enabled" => {
            if let Some(b) = value.as_bool() {
                settings.cleanup_enabled = b;
            }
        }
        "remove_filler_words" => {
            if let Some(b) = value.as_bool() {
                settings.remove_filler_words = b;
            }
        }
        "remove_stutters" => {
            if let Some(b) = value.as_bool() {
                settings.remove_stutters = b;
            }
        }
        "output_format" => {
            if let Some(s) = value.as_str() {
                settings.output_format = match s {
                    "bullets" => "bullets".into(),
                    "numbered" => "numbered".into(),
                    _ => "plain".into(),
                };
            }
        }
        "fix_grammar" => {
            if let Some(b) = value.as_bool() {
                settings.fix_grammar = b;
            }
        }
        "spoken_formatting" => {
            if let Some(b) = value.as_bool() {
                settings.spoken_formatting = b;
            }
        }
        "fix_casing" => {
            if let Some(b) = value.as_bool() {
                settings.fix_casing = b;
            }
        }
        "append_trailing_space" => {
            if let Some(b) = value.as_bool() {
                settings.append_trailing_space = b;
            }
        }
        "auto_submit" => {
            if let Some(b) = value.as_bool() {
                settings.auto_submit = b;
            }
        }
        "paste_method" => {
            if let Some(s) = value.as_str() {
                settings.paste_method = if s == "shift_insert" {
                    "shift_insert".into()
                } else {
                    "ctrl_v".into()
                };
            }
        }
        "restore_clipboard" => {
            if let Some(b) = value.as_bool() {
                settings.restore_clipboard = b;
            }
        }
        "paste_delay_ms" => {
            if let Some(n) = value.as_u64() {
                settings.paste_delay_ms = n;
            }
        }
        "submit_key" => {
            if let Some(s) = value.as_str() {
                settings.submit_key = if s == "ctrl_enter" { "ctrl_enter".into() } else { "enter".into() };
            }
        }
        "hf_mirror" => {
            if let Some(s) = value.as_str() {
                settings.hf_mirror = s.to_string();
            }
        }
        "http_proxy" => {
            if let Some(s) = value.as_str() {
                settings.http_proxy = s.to_string();
            }
        }
        "sidebar_width" => {
            if let Some(n) = value.as_f64() {
                settings.sidebar_width = n;
            }
        }
        "shortcut_mode" => {
            if let Some(s) = value.as_str() {
                settings.shortcut_mode = match s {
                    "hold" => "hold".into(),
                    "hold_or_toggle" => "hold_or_toggle".into(),
                    _ => "toggle".into(),
                };
            }
        }
        "hold_threshold_ms" => {
            if let Some(n) = value.as_u64() {
                settings.hold_threshold_ms = n;
            }
        }
        "vad_enabled" => {
            if let Some(b) = value.as_bool() {
                settings.vad_enabled = b;
            }
        }
        "long_form_chunking" => {
            if let Some(b) = value.as_bool() {
                settings.long_form_chunking = b;
            }
        }
        "keep_mic_warm" => {
            if let Some(b) = value.as_bool() {
                settings.keep_mic_warm = b;
            }
        }
        "onboarding_completed" => {
            if let Some(b) = value.as_bool() {
                settings.onboarding_completed = b;
            }
        }
        "history_limit" => {
            if let Some(n) = value.as_u64() {
                settings.history_limit = n;
            } else if let Some(n) = value.as_i64() {
                settings.history_limit = n.max(0) as u64;
            }
        }
        "history_retention_days" => {
            if let Some(n) = value.as_u64() {
                settings.history_retention_days = n;
            } else if let Some(n) = value.as_i64() {
                settings.history_retention_days = n.max(0) as u64;
            }
        }
        "keep_recordings" => {
            if let Some(b) = value.as_bool() {
                settings.keep_recordings = b;
            }
        }
        "replacements" => {
            let Some(arr) = value.as_array() else {
                return false;
            };
            let mut list = Vec::new();
            for item in arr {
                let Some(obj) = item.as_object() else {
                    continue;
                };
                let heard = obj.get("heard").and_then(|v| v.as_str()).unwrap_or("");
                let write = obj.get("write").and_then(|v| v.as_str()).unwrap_or("");
                list.push(Replacement {
                    heard: heard.to_string(),
                    write: write.to_string(),
                });
            }
            settings.replacements = sanitize_replacements(list);
        }
        _ => return false,
    }
    settings.sanitize();
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_design() {
        let s = Settings::default();
        assert_eq!(s.voice_profile.temperature, 0.0);
        assert!(s.voice_profile.condition_on_previous_text);
        assert_eq!(s.model_unload_secs, 300);
        assert!(s.auto_paste);
    }

    #[test]
    fn cleanup_toggles_apply_and_sanitize() {
        let mut s = Settings::default();
        assert!(s.remove_stutters);
        assert!(s.fix_grammar);
        assert_eq!(s.output_format, "plain");
        assert!(apply_flat_setting(&mut s, "remove_stutters", &json!(false)));
        assert!(apply_flat_setting(&mut s, "fix_grammar", &json!(false)));
        assert!(apply_flat_setting(&mut s, "output_format", &json!("numbered")));
        assert!(apply_flat_setting(&mut s, "cleanup_enabled", &json!(false)));
        s.sanitize();
        assert!(!s.remove_stutters);
        assert!(!s.fix_grammar);
        assert!(!s.cleanup_enabled);
        assert_eq!(s.output_format, "numbered");
        apply_flat_setting(&mut s, "output_format", &json!("weird"));
        assert_eq!(s.output_format, "plain");
    }

    #[test]
    fn old_settings_with_removed_ai_keys_still_load() {
        let dir = std::env::temp_dir().join(format!("wwf-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        fs::write(
            &path,
            r#"{"ai_endpoint":"http://127.0.0.1:11434/v1","ai_api_key":"secret","fix_grammar":false,"settings_rev":2}"#,
        )
        .unwrap();
        let s = Settings::load_from(&path);
        assert!(!s.fix_grammar);
        assert_eq!(s.output_format, "plain");
        let raw = fs::read_to_string(&path).unwrap_or_default();
        let _ = raw;
    }

    #[test]
    fn clamps_out_of_range_values() {
        let mut s = Settings::default();
        apply_flat_setting(&mut s, "temperature", &json!(99));
        apply_flat_setting(&mut s, "log_prob_threshold", &json!(5.0));
        apply_flat_setting(&mut s, "no_speech_threshold", &json!("bad"));
        assert_eq!(s.temperature, 1.0);
        assert_eq!(s.log_prob_threshold, 0.0);
        assert_eq!(s.no_speech_threshold, 0.45);
    }

    #[test]
    fn profile_values_round_trip() {
        let mut s = Settings::default();
        s.set_profile_values("voice", &json!({"temperature": 0.3}));
        assert_eq!(s.voice_profile.temperature, 0.3);
        s.apply_profile_to_flat("voice");
        assert_eq!(s.temperature, 0.3);
    }

    #[test]
    fn rev0_settings_switch_to_system_default_mic() {
        let dir = std::env::temp_dir().join(format!("wwf-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        fs::write(&path, r#"{"audio_device": 0, "settings_rev": 0}"#).unwrap();
        let s = Settings::load_from(&path);
        assert_eq!(s.audio_device, -1);
        assert_eq!(s.settings_rev, 2);
        assert!(s.onboarding_completed, "existing installs skip onboarding");
        assert!(s.gpu_acceleration);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn fresh_install_needs_onboarding() {
        let dir = std::env::temp_dir().join(format!("wwf-test-{}", uuid::Uuid::new_v4()));
        let path = dir.join("settings.json");
        let s = Settings::load_from(&path);
        assert!(!s.onboarding_completed);
        assert_eq!(s.language, "auto");
        assert_eq!(s.settings_rev, 2);
        assert_eq!(s.paste_last_hotkey.as_deref(), Some("ControlLeft,AltLeft,KeyV"));
        assert_eq!(s.shortcut_mode, "toggle");
        assert!(s.cleanup_enabled);
        assert!(s.remove_filler_words);
        assert!(!s.spoken_formatting);
        assert!(s.vad_enabled);
        assert!(s.long_form_chunking);
        assert_eq!(s.history_limit, 200);
    }

    #[test]
    fn old_settings_without_music_profile_get_music_defaults() {
        let dir = std::env::temp_dir().join(format!("wwf-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        fs::write(&path, r#"{"settings_rev": 1, "voice_profile": {}}"#).unwrap();
        let s = Settings::load_from(&path);
        assert_eq!(s.music_profile, Profile::music_default());
        assert!(!s.music_profile.condition_on_previous_text);
        assert_eq!(s.music_profile.no_speech_threshold, 0.6);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_file_falls_back_to_defaults() {
        let dir = std::env::temp_dir().join(format!("wwf-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        fs::write(&path, "{not valid json").unwrap();
        let s = Settings::load_from(&path);
        assert_eq!(s, Settings::default());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_save_and_load() {
        let dir = std::env::temp_dir().join(format!("wwf-test-{}", uuid::Uuid::new_v4()));
        let path = dir.join("settings.json");
        let mut s = Settings::default();
        s.temperature = 0.7;
        s.voice_profile.hotwords = Some("WinWhisper, Rust".into());
        s.save_to(&path).unwrap();
        let loaded = Settings::load_from(&path);
        assert_eq!(loaded.temperature, 0.7);
        assert_eq!(
            loaded.voice_profile.hotwords.as_deref(),
            Some("WinWhisper, Rust")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hotkey_chord_accepts_arrays_strings_and_null() {
        let mut s = Settings::default();
        assert!(apply_flat_setting(&mut s, "hotkey_chord", &json!(["ControlLeft", "KeyK"])));
        assert_eq!(s.hotkey_chord.as_deref(), Some("ControlLeft,KeyK"));
        assert!(apply_flat_setting(&mut s, "hotkey_chord", &json!([])));
        assert_eq!(s.hotkey_chord, None);
        assert!(apply_flat_setting(&mut s, "hotkey_chord", &json!("  ")));
        assert_eq!(s.hotkey_chord, None);
        assert!(apply_flat_setting(&mut s, "hotkey_chord", &json!("ControlLeft,AltLeft,KeyS")));
        assert!(apply_flat_setting(&mut s, "hotkey_chord", &json!(null)));
        assert_eq!(s.hotkey_chord, None);
        assert!(!apply_flat_setting(&mut s, "hotkey_chord", &json!(5)));
    }

    #[test]
    fn sanitize_trims_text_fields() {
        let mut s = Settings::default();
        s.language = "   ".into();
        s.hotwords = Some("   ".into());
        s.voice_profile.hotwords = Some("  hello  ".into());
        s.hotkey_chord = Some("  ".into());
        s.model_dir = Some("  ".into());
        s.sanitize();
        assert_eq!(s.language, "auto");
        assert_eq!(s.hotwords, None);
        assert_eq!(s.voice_profile.hotwords.as_deref(), Some("hello"));
        assert_eq!(s.hotkey_chord, None);
        assert_eq!(s.model_dir, None);
    }

    #[test]
    fn new_behavior_settings_are_normalized() {
        let mut s = Settings::default();
        assert!(apply_flat_setting(&mut s, "shortcut_mode", &json!("hold")));
        assert_eq!(s.shortcut_mode, "hold");
        apply_flat_setting(&mut s, "shortcut_mode", &json!("bogus"));
        assert_eq!(s.shortcut_mode, "toggle");
        apply_flat_setting(&mut s, "hold_threshold_ms", &json!(5));
        assert_eq!(s.hold_threshold_ms, 100);
        apply_flat_setting(&mut s, "hold_threshold_ms", &json!(99999));
        assert_eq!(s.hold_threshold_ms, 2000);
        apply_flat_setting(&mut s, "paste_method", &json!("shift_insert"));
        assert_eq!(s.paste_method, "shift_insert");
        apply_flat_setting(&mut s, "paste_method", &json!("other"));
        assert_eq!(s.paste_method, "ctrl_v");
        apply_flat_setting(&mut s, "history_limit", &json!(3));
        assert_eq!(s.history_limit, 10);
        apply_flat_setting(&mut s, "history_limit", &json!(999999));
        assert_eq!(s.history_limit, 5000);
        assert!(apply_flat_setting(&mut s, "cancel_hotkey", &json!("ControlLeft,KeyQ")));
        assert_eq!(s.cancel_hotkey.as_deref(), Some("ControlLeft,KeyQ"));
        assert!(apply_flat_setting(&mut s, "cancel_hotkey", &json!(null)));
        assert_eq!(s.cancel_hotkey, None);
    }

    #[test]
    fn network_and_submit_settings_are_normalized() {
        let mut s = Settings::default();
        apply_flat_setting(&mut s, "submit_key", &json!("ctrl_enter"));
        assert_eq!(s.submit_key, "ctrl_enter");
        apply_flat_setting(&mut s, "submit_key", &json!("tab"));
        assert_eq!(s.submit_key, "enter");
        apply_flat_setting(&mut s, "paste_delay_ms", &json!(9999));
        assert_eq!(s.paste_delay_ms, 2000);
        apply_flat_setting(&mut s, "hf_mirror", &json!("https://hf-mirror.com/"));
        assert_eq!(s.hf_mirror, "https://hf-mirror.com");
        apply_flat_setting(&mut s, "hf_mirror", &json!("not-a-url"));
        assert_eq!(s.hf_mirror, "");
        apply_flat_setting(&mut s, "http_proxy", &json!("http://127.0.0.1:7890"));
        assert_eq!(s.http_proxy, "http://127.0.0.1:7890");
        apply_flat_setting(&mut s, "http_proxy", &json!("ftp://bad"));
        assert_eq!(s.http_proxy, "");
    }

    #[test]
    fn replacements_are_cleaned_and_deduped() {
        let mut s = Settings::default();
        assert!(apply_flat_setting(
            &mut s,
            "replacements",
            &json!([
                {"heard": "  jet   hub ", "write": "GitHub"},
                {"heard": "", "write": "ignored"},
                {"heard": "Jet Hub", "write": "GitHub.com"},
                {"heard": "um", "write": ""},
                {"heard": "line\nbreak", "write": "a\nb"}
            ])
        ));
        assert_eq!(s.replacements.len(), 3);
        assert_eq!(s.replacements[0].heard, "jet hub");
        assert_eq!(s.replacements[0].write, "GitHub.com");
        assert_eq!(s.replacements[1].heard, "um");
        assert_eq!(s.replacements[1].write, "");
        assert_eq!(s.replacements[2].write, "a b");
    }

    #[test]
    fn concurrent_saves_do_not_collide() {
        let dir = std::env::temp_dir().join(format!("wwf-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let mut handles = Vec::new();
        for i in 0..8 {
            let p = path.clone();
            handles.push(std::thread::spawn(move || {
                let mut s = Settings::default();
                s.temperature = i as f64 / 10.0;
                s.save_to(&p).unwrap();
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        let loaded = Settings::load_from(&path);
        assert!((0.0..=0.7).contains(&loaded.temperature));
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }
}
