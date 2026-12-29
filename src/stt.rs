use std::path::Path;
use std::time::Instant;

use transcribe_cpp::{
    Backend, Device, Model, ModelOptions, RunExtension, RunOptions, Session, SessionOptions,
    WhisperRunOptions,
};

use crate::models;
use crate::settings::Profile;

#[derive(Clone, Debug, Default)]
pub struct TranscriptionResult {
    pub text: String,
    pub language: String,
    pub elapsed_ms: u64,
}

/// CPU threads for the speech engine: physical cores, clamped to a sane range.
pub fn default_cpu_threads() -> u32 {
    let logical = std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(4);
    let physical = crate::gpu::physical_cores().max(1);
    physical.clamp(2, 8).min(logical.max(1))
}

fn gpu_backend(kind: &str) -> Option<Backend> {
    match kind.to_lowercase().as_str() {
        "cuda" => Some(Backend::Cuda),
        "vulkan" => Some(Backend::Vulkan),
        "metal" => Some(Backend::Metal),
        "rocm" => Some(Backend::Rocm),
        _ => None,
    }
}

fn backend_label(kind: &str) -> &'static str {
    match kind.to_lowercase().as_str() {
        "cuda" => "CUDA",
        "vulkan" => "Vulkan",
        "metal" => "Metal",
        "rocm" => "ROCm",
        _ => "CPU",
    }
}

fn backend_order(kind: &str) -> u8 {
    match kind.to_lowercase().as_str() {
        "cuda" => 0,
        "metal" => 1,
        "vulkan" => 2,
        "rocm" => 3,
        _ => 9,
    }
}

fn device_label(dev: &Device) -> String {
    let desc = dev.description.trim();
    if desc.is_empty() {
        dev.name.clone()
    } else {
        desc.to_string()
    }
}

/// Build the engine run options for one model family. Only Whisper accepts
/// the Whisper decode knobs, a language hint and custom words; other families
/// (Parakeet, Moonshine, SenseVoice, Canary) use their own defaults and detect
/// the language themselves.
pub fn build_run_options(model_id: &str, language: Option<&str>, profile: &Profile) -> RunOptions {
    let mut options = RunOptions::default();
    options.language = language
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty() && !l.eq_ignore_ascii_case("auto"));
    if let Some(hotwords) = &profile.hotwords {
        options.vocabulary = hotwords
            .split(',')
            .map(|w| w.trim().to_string())
            .filter(|w| !w.is_empty())
            .collect();
    }
    if models::model_family(model_id) == models::FAMILY_WHISPER {
        let family = WhisperRunOptions {
            temperature: if profile.temperature > 0.0 {
                Some(profile.temperature as f32)
            } else {
                None
            },
            compression_ratio_thold: Some(profile.compression_ratio_threshold as f32),
            logprob_thold: Some(profile.log_prob_threshold as f32),
            no_speech_thold: Some(profile.no_speech_threshold as f32),
            condition_on_prev_tokens: Some(profile.condition_on_previous_text),
            ..Default::default()
        };
        options.family = Some(RunExtension::Whisper(family));
    } else {
        options.language = None;
        options.vocabulary.clear();
    }
    options
}

/// The native speech engine: one loaded speech model and its session.
/// Runs in-process using transcribe.cpp (ggml). Uses the GPU (CUDA, Vulkan or
/// Metal) when available and allowed, and falls back to the CPU automatically.
pub struct NativeEngine {
    model: Model,
    session: Session,
    pub model_id: String,
    pub load_ms: u64,
    /// "CUDA", "Vulkan", "Metal", "ROCm" or "CPU".
    pub backend_label: String,
    /// Name of the GPU in use, when running on one.
    pub device_name: Option<String>,
    /// Set when a GPU was attempted but the CPU was used instead.
    pub fallback_note: Option<String>,
}

impl NativeEngine {
    pub fn load(model_id: &str, use_gpu: bool) -> Result<Self, String> {
        let id = models::normalize_id(model_id);
        let path = models::model_path(&id);
        if !path.is_file() {
            return Err(format!(
                "{} is not downloaded. Download it from the Models page first.",
                models::display_name(&id)
            ));
        }
        let started = Instant::now();
        let session_options = SessionOptions {
            n_threads: default_cpu_threads() as i32,
            ..Default::default()
        };

        let mut fallback_note: Option<String> = None;
        if use_gpu {
            let mut gpu_devices: Vec<Device> = transcribe_cpp::devices()
                .into_iter()
                .filter(|d| gpu_backend(&d.kind).is_some())
                .collect();
            gpu_devices.sort_by_key(|d| backend_order(&d.kind));
            for dev in gpu_devices {
                let Some(backend) = gpu_backend(&dev.kind) else {
                    continue;
                };
                let label = backend_label(&dev.kind);
                let name = device_label(&dev);
                match Model::load_with(
                    &path,
                    &ModelOptions {
                        backend,
                        device: Some(dev),
                        ..Default::default()
                    },
                ) {
                    Ok(model) => match model.session_with(&session_options) {
                        Ok(session) => {
                            return Ok(Self {
                                model,
                                session,
                                model_id: id,
                                load_ms: started.elapsed().as_millis() as u64,
                                backend_label: label.to_string(),
                                device_name: Some(name),
                                fallback_note: None,
                            });
                        }
                        Err(e) => {
                            eprintln!("[stt] {label} session on {name} failed: {e}; trying next option");
                            fallback_note = Some(format!("{label} could not start ({e})"));
                        }
                    },
                    Err(e) => {
                        eprintln!("[stt] {label} model load on {name} failed: {e}; trying next option");
                        fallback_note = Some(format!("{label} could not load the model ({e})"));
                    }
                }
            }
        }

        let model = Model::load_with(
            &path,
            &ModelOptions {
                backend: Backend::Cpu,
                ..Default::default()
            },
        )
        .map_err(|e| format!("Could not load the speech model: {e}"))?;
        let session = model
            .session_with(&session_options)
            .map_err(|e| format!("Could not start the speech engine: {e}"))?;
        Ok(Self {
            model,
            session,
            model_id: id,
            load_ms: started.elapsed().as_millis() as u64,
            backend_label: "CPU".to_string(),
            device_name: None,
            fallback_note,
        })
    }

    /// Backend label such as "Vulkan", "CUDA", "Metal" or "CPU".
    pub fn backend(&self) -> String {
        self.backend_label.clone()
    }

    /// Full label: "Vulkan · Radeon RX 580" or "CPU".
    pub fn backend_detail(&self) -> String {
        match &self.device_name {
            Some(name) => format!("{} · {}", self.backend_label, name),
            None => self.backend_label.clone(),
        }
    }

    pub fn transcribe(
        &mut self,
        pcm: &[f32],
        language: Option<&str>,
        profile: &Profile,
    ) -> Result<TranscriptionResult, String> {
        if pcm.is_empty() {
            return Ok(TranscriptionResult::default());
        }
        let options = build_run_options(&self.model_id, language, profile);
        let started = Instant::now();
        let result = self
            .session
            .run(pcm, &options)
            .map_err(|e| format!("Transcription failed: {e}"))?;
        let language = result
            .language
            .unwrap_or_else(|| options.language.clone().unwrap_or_default());
        Ok(TranscriptionResult {
            text: result.text.trim().to_string(),
            language,
            elapsed_ms: started.elapsed().as_millis() as u64,
        })
    }
}

/// True when the engine library is built into this executable.
pub fn engine_available() -> bool {
    true
}

pub fn is_model_file(path: &Path) -> bool {
    path.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_threads_is_sane() {
        let t = default_cpu_threads();
        assert!((1..=8).contains(&t));
    }

    #[test]
    fn whisper_gets_decode_options_and_hotwords() {
        let profile = Profile {
            temperature: 0.2,
            hotwords: Some("WinWhisper, Rust, , Tokio".into()),
            ..Profile::voice_default()
        };
        let options = build_run_options("small", Some(" en "), &profile);
        assert_eq!(options.language.as_deref(), Some("en"));
        assert_eq!(options.vocabulary, vec!["WinWhisper", "Rust", "Tokio"]);
        match options.family {
            Some(RunExtension::Whisper(w)) => {
                assert_eq!(w.temperature, Some(0.2));
                assert_eq!(w.condition_on_prev_tokens, Some(true));
            }
            _ => panic!("expected whisper options"),
        }
    }

    #[test]
    fn whisper_auto_language_is_none() {
        let profile = Profile::voice_default();
        let options = build_run_options("tiny", Some("auto"), &profile);
        assert!(options.language.is_none());
        assert!(matches!(options.family, Some(RunExtension::Whisper(_))));
    }

    #[test]
    fn non_whisper_models_ignore_whisper_only_options() {
        let profile = Profile {
            hotwords: Some("alpha,beta".into()),
            ..Profile::voice_default()
        };
        let options = build_run_options("moonshine-tiny", Some("en"), &profile);
        assert!(options.language.is_none());
        assert!(options.vocabulary.is_empty());
        assert!(options.family.is_none());
    }
}
