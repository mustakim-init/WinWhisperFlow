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
            language: "en".into(),
            start_on_boot: false,
            model_dir: None,
            settings_rev: 1,
            temperature: v.temperature,
            no_speech_threshold: v.no_speech_threshold,
            log_prob_threshold: v.log_prob_threshold,
            compression_ratio_threshold: v.compression_ratio_threshold,
            condition_on_previous_text: v.condition_on_previous_text,
            hotwords: v.hotwords,
            voice_profile: Profile::voice_default(),
            music_profile: Profile::music_default(),
            model_unload_secs: 300,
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
        self.hotkey_chord = self
            .hotkey_chord
            .take()
            .map(|c| c.trim().to_string())
            .filter(|c| !c.is_empty());
        self.language = self.language.trim().to_string();
        if self.language.is_empty() {
            self.language = "en".into();
        }
        self.model_dir = self
            .model_dir
            .take()
            .map(|d| d.trim().to_string())
            .filter(|d| !d.is_empty());
        if self.theme != "light" {
            self.theme = "dark".into();
        }
        self.model_unload_secs = self.model_unload_secs.min(86_400);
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
        "hotkey_chord" => {
            if let Some(arr) = value.as_array() {
                let keys: Vec<String> = arr
                    .iter()
                    .filter_map(|v| v.as_str())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                settings.hotkey_chord = if keys.is_empty() {
                    None
                } else {
                    Some(keys.join(","))
                };
            } else if let Some(s) = value.as_str() {
                let trimmed = s.trim();
                settings.hotkey_chord = if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_string())
                };
            } else if value.is_null() {
                settings.hotkey_chord = None;
            } else {
                return false;
            }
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
        assert_eq!(s.settings_rev, 1);
        assert!(s.gpu_acceleration);
        let _ = fs::remove_dir_all(&dir);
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
        assert_eq!(s.language, "en");
        assert_eq!(s.hotwords, None);
        assert_eq!(s.voice_profile.hotwords.as_deref(), Some("hello"));
        assert_eq!(s.hotkey_chord, None);
        assert_eq!(s.model_dir, None);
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
