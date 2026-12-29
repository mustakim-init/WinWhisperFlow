use parking_lot::Mutex;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

use crate::audio::AudioHandle;
use crate::gpu::{self, HardwareInfo};
use crate::history::{self, HistoryEntry};
use crate::inject;
use crate::media;
use crate::models::{self, DownloadProgress, ModelInfo};
use crate::paths;
use crate::phone_mic::{PhoneAudioJob, PhoneEvent, PhoneMic, PhoneStatus, DEFAULT_PORT};
use crate::platform;
use crate::settings::{self, Profile, Settings};
use crate::sfx;
use crate::stt::{NativeEngine, TranscriptionResult};
use crate::update::{self, UpdateInfo};

const LOG_CAP: usize = 2000;

enum CaptureCmd {
    Start {
        session: u64,
        device_index: i32,
        target: isize,
        level_cb: Arc<dyn Fn(f32) + Send + Sync>,
    },
    Stop {
        session: u64,
    },
    Cancel,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelState {
    pub model_id: Option<String>,
    pub backend: String,
    pub note: String,
    pub loading: bool,
    pub error: Option<String>,
    pub standby: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UpdateSnapshot {
    pub checking: bool,
    pub downloading: bool,
    pub info: Option<UpdateInfo>,
    pub progress: u32,
    pub status: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub enum AppEvent {
    Status { text: String, variant: String },
    Log(String),
    Models(Vec<ModelInfo>),
    ModelState(ModelState),
    /// Vocal separator model installed (true) or missing (false).
    Vocals(bool),
    Download(DownloadProgress),
    Listening { listening: bool, source: String },
    AudioLevel(f32),
    Transcribing(bool),
    Transcription { text: String, meta: String },
    History(Vec<HistoryEntry>),
    FileProgress { status: String, message: String, progress: f64, elapsed: f64, file_name: String },
    FileBusy(bool),
    Phone(PhoneStatus),
    Hardware {
        hardware: HardwareInfo,
        audio_devices: Vec<String>,
        default_audio_device: Option<String>,
    },
    Update(UpdateSnapshot),
    Toast { title: String, message: String, variant: String },
}

pub type EventSink = Arc<dyn Fn(AppEvent) + Send + Sync>;

pub struct AppService {
    settings: Mutex<Settings>,
    settings_rev: AtomicU64,
    history: Mutex<Vec<HistoryEntry>>,
    hardware: Mutex<HardwareInfo>,
    audio_devices: Mutex<Vec<String>>,
    default_audio_device: Mutex<Option<String>>,
    model_state: Mutex<ModelState>,
    last_model_id: Mutex<Option<String>>,
    loading_model: Mutex<Option<String>>,
    last_activity_ms: AtomicU64,
    engine: Mutex<Option<NativeEngine>>,
    transcribe_gate: Mutex<()>,
    load_in_progress: AtomicBool,
    audio: AudioHandle,
    capture_tx: std::sync::mpsc::Sender<CaptureCmd>,
    capture_session: AtomicU64,
    phone: PhoneMic,
    phone_active: Arc<AtomicBool>,
    downloads: Mutex<HashMap<String, Arc<AtomicBool>>>,
    file_busy: AtomicBool,
    file_cancel: Mutex<Option<Arc<AtomicBool>>>,
    logs: Mutex<VecDeque<String>>,
    recording: AtomicBool,
    phone_recording: AtomicBool,
    started_at: Instant,
    last_level_ms: AtomicU64,
    events: EventSink,
    update_state: Mutex<UpdateSnapshot>,
    update_dir: Mutex<Option<PathBuf>>,
}

fn now_clock() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

fn is_tuning_key(key: &str) -> bool {
    matches!(
        key,
        "temperature"
            | "no_speech_threshold"
            | "log_prob_threshold"
            | "compression_ratio_threshold"
            | "condition_on_previous_text"
            | "hotwords"
    )
}

impl AppService {
    pub fn new(events: EventSink) -> Arc<Self> {
        let settings = Settings::load();
        paths::set_models_root(settings.model_dir.as_deref());
        sfx::set_enabled(settings.sfx);

        let loaded_history = history::load();
        let mut logs = VecDeque::new();
        if let Ok(text) = std::fs::read_to_string(paths::log_path()) {
            let all: Vec<&str> = text.lines().collect();
            let skip = all.len().saturating_sub(LOG_CAP);
            for line in &all[skip..] {
                logs.push_back((*line).to_string());
            }
        }

        let phone_active = Arc::new(AtomicBool::new(false));
        let phone_active_events = phone_active.clone();
        let phone_events = events.clone();
        let (phone, phone_rx) = PhoneMic::new(move |ev| match ev {
            PhoneEvent::Status(status) => {
                phone_active_events.store(status.recording, Ordering::SeqCst);
                phone_events(AppEvent::Phone(status));
            }
            PhoneEvent::Log(message) => {
                crate::paths::log_line(&format!("[phone] {message}"));
                phone_events(AppEvent::Log(format!("[{}] [phone] {message}", now_clock())));
            }
            PhoneEvent::Transcription { reply, .. } => {
                let _ = reply.send(Err("unused".into()));
            }
        });
        let (capture_tx, capture_rx) = std::sync::mpsc::channel::<CaptureCmd>();

        let service = Arc::new(Self {
            settings: Mutex::new(settings),
            settings_rev: AtomicU64::new(1),
            history: Mutex::new(loaded_history),
            hardware: Mutex::new(HardwareInfo {
                cpu_name: String::new(),
                cpu_cores: 1,
                cpu_threads: 1,
                total_ram: 0,
                gpus: Vec::new(),
                gpu_build: false,
            }),
            audio_devices: Mutex::new(Vec::new()),
            default_audio_device: Mutex::new(None),
            model_state: Mutex::new(ModelState {
                model_id: None,
                backend: "CPU".into(),
                note: String::new(),
                loading: false,
                error: None,
                standby: false,
            }),
            last_model_id: Mutex::new(None),
            loading_model: Mutex::new(None),
            last_activity_ms: AtomicU64::new(0),
            engine: Mutex::new(None),
            transcribe_gate: Mutex::new(()),
            load_in_progress: AtomicBool::new(false),
            audio: AudioHandle::spawn(),
            capture_tx,
            capture_session: AtomicU64::new(0),
            phone,
            phone_active,
            downloads: Mutex::new(HashMap::new()),
            file_busy: AtomicBool::new(false),
            file_cancel: Mutex::new(None),
            logs: Mutex::new(logs),
            recording: AtomicBool::new(false),
            phone_recording: AtomicBool::new(false),
            started_at: Instant::now(),
            last_level_ms: AtomicU64::new(0),
            events,
            update_state: Mutex::new(UpdateSnapshot::default()),
            update_dir: Mutex::new(None),
        });

        let phone_weak = Arc::downgrade(&service);
        thread::Builder::new()
            .name("wwf-phone-jobs".into())
            .spawn(move || Self::phone_worker(phone_weak, phone_rx))
            .ok();

        let capture_weak = Arc::downgrade(&service);
        thread::Builder::new()
            .name("wwf-capture".into())
            .spawn(move || Self::capture_worker(capture_weak, capture_rx))
            .ok();

        let weak = Arc::downgrade(&service);
        thread::Builder::new()
            .name("wwf-idle-watchdog".into())
            .spawn(move || idle_watchdog(weak))
            .ok();

        service
    }

    fn bump_settings_rev(&self) {
        self.settings_rev.fetch_add(1, Ordering::SeqCst);
    }

    /// Cheap change marker so the UI does not clone the whole settings struct
    /// on every poll tick.
    pub fn settings_revision(&self) -> u64 {
        self.settings_rev.load(Ordering::SeqCst)
    }

    fn touch_activity(&self) {
        let now = self.started_at.elapsed().as_millis() as u64;
        self.last_activity_ms.store(now, Ordering::Relaxed);
    }

    fn reloadable_model(&self) -> Option<String> {
        let id = self.last_model_id.lock().clone()?;
        if models::is_model_downloaded(&id) {
            Some(id)
        } else {
            None
        }
    }

    fn phone_busy(&self) -> bool {
        self.phone_recording.load(Ordering::SeqCst)
            || self.phone_active.load(Ordering::SeqCst)
    }

    fn maybe_unload_idle(self: &Arc<Self>) -> bool {
        let timeout_secs = self.settings.lock().model_unload_secs;
        if timeout_secs == 0 {
            return false;
        }
        if self.recording.load(Ordering::SeqCst)
            || self.phone_busy()
            || self.file_busy.load(Ordering::SeqCst)
            || self.load_in_progress.load(Ordering::SeqCst)
        {
            self.touch_activity();
            return false;
        }
        if self.engine.lock().is_none() {
            return false;
        }
        let elapsed = self.started_at.elapsed().as_millis() as u64;
        let idle_for = elapsed.saturating_sub(self.last_activity_ms.load(Ordering::Relaxed));
        if idle_for < timeout_secs.saturating_mul(1000) {
            return false;
        }
        let _gate = self.transcribe_gate.lock();
        let elapsed = self.started_at.elapsed().as_millis() as u64;
        let idle_for = elapsed.saturating_sub(self.last_activity_ms.load(Ordering::Relaxed));
        if idle_for < timeout_secs.saturating_mul(1000) {
            return false;
        }
        if self.recording.load(Ordering::SeqCst)
            || self.phone_busy()
            || self.file_busy.load(Ordering::SeqCst)
        {
            self.touch_activity();
            return false;
        }
        let unloaded = {
            let mut guard = self.engine.lock();
            guard.take().is_some()
        };
        if !unloaded {
            return false;
        }
        let prev = self.model_state.lock().clone();
        self.set_model_state(ModelState {
            model_id: None,
            backend: prev.backend,
            note: "Resting to save memory.".into(),
            loading: false,
            error: None,
            standby: true,
        });
        self.log(&format!(
            "Model unloaded after {}s idle to free memory (reloads on next use)",
            timeout_secs
        ));
        self.refresh_models();
        true
    }

    pub fn emit(&self, event: AppEvent) {
        (self.events)(event);
    }

    pub fn log(&self, message: &str) {
        crate::paths::log_line(message);
        let line = format!("[{}] {message}", now_clock());
        {
            let mut logs = self.logs.lock();
            if logs.len() >= LOG_CAP {
                logs.pop_front();
            }
            logs.push_back(line.clone());
        }
        self.emit(AppEvent::Log(line));
    }

    pub fn logs(&self) -> Vec<String> {
        self.logs.lock().iter().cloned().collect()
    }

    pub fn clear_logs(&self) {
        self.logs.lock().clear();
        let _ = std::fs::write(paths::log_path(), "");
        self.log("Logs cleared");
    }

    pub fn settings(&self) -> Settings {
        self.settings.lock().clone()
    }

    pub fn history(&self) -> Vec<HistoryEntry> {
        self.history.lock().clone()
    }

    pub fn hardware(&self) -> HardwareInfo {
        self.hardware.lock().clone()
    }

    pub fn audio_devices(&self) -> Vec<String> {
        self.audio_devices.lock().clone()
    }

    pub fn default_audio_device(&self) -> Option<String> {
        self.default_audio_device.lock().clone()
    }

    pub fn model_state(&self) -> ModelState {
        self.model_state.lock().clone()
    }

    pub fn phone_status(&self) -> PhoneStatus {
        self.phone.status()
    }

    pub fn update_snapshot(&self) -> UpdateSnapshot {
        self.update_state.lock().clone()
    }

    pub fn refresh_models(&self) {
        let loaded = self.model_state.lock().model_id.clone();
        let list = models::list_models(loaded.as_deref());
        self.emit(AppEvent::Models(list));
        self.emit(AppEvent::Vocals(models::separator_downloaded()));
    }

    pub fn start(self: &Arc<Self>) {
        let svc = self.clone();
        thread::Builder::new()
            .name("wwf-startup".into())
            .spawn(move || svc.startup_thread())
            .ok();
    }

    fn startup_thread(self: &Arc<Self>) {
        let hardware = gpu::collect_hardware();
        let (devices, default_device) = self.audio.device_info();
        *self.hardware.lock() = hardware.clone();
        *self.audio_devices.lock() = devices.clone();
        *self.default_audio_device.lock() = default_device.clone();
        if !hardware.gpus.is_empty() {
            let names: Vec<String> = hardware
                .gpus
                .iter()
                .map(|g| format!("{} ({})", g.name, g.backend))
                .collect();
            self.log(&format!("GPU acceleration available: {}", names.join(", ")));
        } else if hardware.gpu_build {
            self.log("GPU backend compiled in, but no compatible GPU was found; using CPU");
        } else {
            self.log("This build has no GPU backend; using CPU");
        }
        self.emit(AppEvent::Hardware {
            hardware,
            audio_devices: devices,
            default_audio_device: default_device,
        });
        self.refresh_models();

        match models::best_available() {
            Some(model_id) => {
                let _ = self.load_model_inner(&model_id);
            }
            None => {
                self.log("No model downloaded yet. Open Models to download one.");
                self.emit(AppEvent::Status {
                    text: "No model".into(),
                    variant: "warning".into(),
                });
            }
        }
    }

    pub fn load_model(self: &Arc<Self>, model_id: &str) {
        if self.load_in_progress.swap(true, Ordering::SeqCst) {
            self.emit(AppEvent::Toast {
                title: "Model loading".into(),
                message: "A model is already loading. Please wait.".into(),
                variant: "warning".into(),
            });
            return;
        }
        let svc = self.clone();
        let id = models::normalize_id(model_id);
        let spawned = thread::Builder::new()
            .name("wwf-load-model".into())
            .spawn(move || {
                let _ = svc.load_model_inner(&id);
                svc.load_in_progress.store(false, Ordering::SeqCst);
            });
        if let Err(e) = spawned {
            self.load_in_progress.store(false, Ordering::SeqCst);
            self.log(&format!("Could not start the model loader: {e}"));
            self.emit(AppEvent::Toast {
                title: "Model load failed".into(),
                message: format!("Could not start the model loader: {e}"),
                variant: "error".into(),
            });
        }
    }

    fn set_model_state(&self, state: ModelState) {
        *self.model_state.lock() = state.clone();
        self.emit(AppEvent::ModelState(state));
    }

    fn load_model_inner(self: &Arc<Self>, raw_id: &str) -> Result<(), String> {
        let model_id = models::normalize_id(raw_id);
        if !models::is_model_downloaded(&model_id) {
            return self.report_missing_model(&model_id);
        }
        let _gate = self.transcribe_gate.lock();
        self.load_model_locked(&model_id)
    }

    fn report_missing_model(&self, model_id: &str) -> Result<(), String> {
        let error = format!(
            "{} is not downloaded. Download it from the Models page first.",
            models::display_name(model_id)
        );
        let current = self.model_state.lock().clone();
        self.set_model_state(ModelState {
            error: Some(error.clone()),
            loading: false,
            ..current
        });
        self.emit(AppEvent::Status {
            text: "No model".into(),
            variant: "warning".into(),
        });
        self.emit(AppEvent::Toast {
            title: "Model not ready".into(),
            message: error.clone(),
            variant: "warning".into(),
        });
        self.log(&error);
        self.refresh_models();
        Err(error)
    }

    /// Load a model. The caller must hold `transcribe_gate`.
    fn load_model_locked(self: &Arc<Self>, model_id: &str) -> Result<(), String> {
        if !models::is_model_downloaded(model_id) {
            return self.report_missing_model(model_id);
        }
        let previous_engine = self.engine.lock().take();
        let previous_state = self.model_state.lock().clone();
        let previous_last = self.last_model_id.lock().clone();
        *self.loading_model.lock() = Some(model_id.to_string());
        self.set_model_state(ModelState {
            model_id: previous_state.model_id.clone(),
            backend: "CPU".into(),
            note: String::new(),
            loading: true,
            error: None,
            standby: false,
        });
        self.emit(AppEvent::Status {
            text: "Loading...".into(),
            variant: "warning".into(),
        });
        self.log(&format!("Loading {}...", models::display_name(model_id)));

        let use_gpu = self.settings.lock().gpu_acceleration;
        let load_result = NativeEngine::load(model_id, use_gpu);
        *self.loading_model.lock() = None;

        match load_result {
            Ok(engine) => {
                drop(previous_engine);
                let backend = engine.backend();
                let detail = engine.backend_detail();
                let load_ms = engine.load_ms;
                let fallback = engine.fallback_note.clone();
                let note = models::model_note(model_id);
                *self.engine.lock() = Some(engine);
                *self.last_model_id.lock() = Some(model_id.to_string());
                self.touch_activity();
                self.set_model_state(ModelState {
                    model_id: Some(model_id.to_string()),
                    backend: backend.clone(),
                    note,
                    loading: false,
                    error: None,
                    standby: false,
                });
                self.emit(AppEvent::Status {
                    text: "Ready".into(),
                    variant: "success".into(),
                });
                self.log(&format!(
                    "Loaded {} ({detail}) in {load_ms} ms",
                    models::display_name(model_id)
                ));
                if let Some(reason) = fallback {
                    self.log(&format!("GPU unavailable, running on CPU: {reason}"));
                }
                sfx::model_ready();
                self.refresh_models();
                Ok(())
            }
            Err(error) => {
                sfx::error();
                if let Some(prev) = previous_engine {
                    // Keep the previously working model instead of dropping to "No model".
                    *self.engine.lock() = Some(prev);
                    *self.last_model_id.lock() = previous_last;
                    self.set_model_state(ModelState {
                        model_id: previous_state.model_id,
                        backend: previous_state.backend,
                        note: previous_state.note,
                        loading: false,
                        error: Some(error.clone()),
                        standby: false,
                    });
                    self.log(&format!(
                        "Model load failed: {error} (kept the previous model)"
                    ));
                    self.emit(AppEvent::Status {
                        text: "Ready".into(),
                        variant: "success".into(),
                    });
                    self.emit(AppEvent::Toast {
                        title: "Model load failed".into(),
                        message: error.clone(),
                        variant: "error".into(),
                    });
                    self.refresh_models();
                    return Err(error);
                }
                *self.last_model_id.lock() = None;
                self.set_model_state(ModelState {
                    model_id: None,
                    backend: "CPU".into(),
                    note: String::new(),
                    loading: false,
                    error: Some(error.clone()),
                    standby: false,
                });
                self.log(&format!("Model load failed: {error}"));
                self.emit(AppEvent::Status {
                    text: "Load failed".into(),
                    variant: "error".into(),
                });
                self.emit(AppEvent::Toast {
                    title: "Model load failed".into(),
                    message: error.clone(),
                    variant: "error".into(),
                });
                self.refresh_models();
                Err(error)
            }
        }
    }

    pub fn download_model(self: &Arc<Self>, raw_id: &str) {
        let model_id = models::normalize_id(raw_id);
        if model_id.is_empty() {
            return;
        }
        let is_separator = model_id == models::SEPARATOR_ID;
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut dl = self.downloads.lock();
            if dl.contains_key(&model_id) {
                return;
            }
            dl.insert(model_id.clone(), cancel.clone());
        }
        let label = if is_separator {
            "Vocal Separator (MDX-Net)".to_string()
        } else {
            models::display_name(&model_id)
        };
        self.log(&format!("Downloading {label}..."));
        let svc = self.clone();
        let id_for_thread = model_id.clone();
        let spawned = thread::Builder::new()
            .name("wwf-download".into())
            .spawn(move || {
                let res = if is_separator {
                    models::download_separator(cancel, |p| {
                        let terminal = p.status == "done" || p.status == "error";
                        svc.emit(AppEvent::Download(p));
                        if terminal {
                            svc.refresh_models();
                        }
                    })
                } else {
                    models::download_model(&id_for_thread, cancel, |p| {
                        let terminal = p.status == "done" || p.status == "error";
                        svc.emit(AppEvent::Download(p));
                        if terminal {
                            svc.refresh_models();
                        }
                    })
                };
                svc.downloads.lock().remove(&id_for_thread);
                match res {
                    Ok(()) => {
                        svc.log(&format!("Downloaded {label}"));
                        if is_separator {
                            svc.emit(AppEvent::Toast {
                                title: "Download complete".into(),
                                message: "Vocal Separator is ready. Use the Music tab to transcribe songs.".into(),
                                variant: "success".into(),
                            });
                        } else {
                            svc.emit(AppEvent::Toast {
                                title: "Download complete".into(),
                                message: format!(
                                    "{} is ready. Press Load to use it.",
                                    models::display_name(&id_for_thread)
                                ),
                                variant: "success".into(),
                            });
                            if svc.engine.lock().is_none() && !svc.load_in_progress.load(Ordering::SeqCst) {
                                svc.load_model(&id_for_thread);
                            }
                        }
                    }
                    Err(e) if e == "Download cancelled" => {
                        svc.log("Download cancelled");
                    }
                    Err(e) => {
                        svc.log(&format!("Download failed: {e}"));
                        svc.emit(AppEvent::Toast {
                            title: "Download failed".into(),
                            message: e,
                            variant: "error".into(),
                        });
                    }
                }
                svc.refresh_models();
            });
        if let Err(e) = spawned {
            self.downloads.lock().remove(&model_id);
            self.log(&format!("Download failed: {e}"));
            self.emit(AppEvent::Toast {
                title: "Download failed".into(),
                message: format!("Could not start the download: {e}"),
                variant: "error".into(),
            });
        }
    }

    pub fn cancel_download(&self, raw_id: &str) {
        let model_id = models::normalize_id(raw_id);
        if model_id.is_empty() {
            let all: Vec<Arc<AtomicBool>> = self.downloads.lock().values().cloned().collect();
            for flag in all {
                flag.store(true, Ordering::SeqCst);
            }
            return;
        }
        if let Some(flag) = self.downloads.lock().get(&model_id).cloned() {
            flag.store(true, Ordering::SeqCst);
        }
    }

    pub fn delete_model(self: &Arc<Self>, raw_id: &str) {
        let model_id = models::normalize_id(raw_id);
        if model_id.is_empty() {
            return;
        }
        if self.loading_model.lock().as_deref() == Some(model_id.as_str()) {
            self.emit(AppEvent::Toast {
                title: "Model loading".into(),
                message: "Wait for the model to finish loading before deleting it.".into(),
                variant: "warning".into(),
            });
            return;
        }
        if self.downloads.lock().contains_key(&model_id) {
            self.cancel_download(&model_id);
            return;
        }
        if model_id == models::SEPARATOR_ID {
            models::delete_separator();
            self.log("Deleted Vocal Separator (MDX-Net)");
            self.refresh_models();
            return;
        }
        models::delete_model(&model_id);
        self.log(&format!("Deleted {}", models::display_name(&model_id)));
        let is_loaded = self.model_state.lock().model_id.as_deref() == Some(&model_id)
            || self.last_model_id.lock().as_deref() == Some(&model_id);
        if is_loaded {
            self.engine.lock().take();
            *self.last_model_id.lock() = None;
            self.set_model_state(ModelState {
                model_id: None,
                backend: "CPU".into(),
                note: String::new(),
                loading: false,
                error: None,
                standby: false,
            });
            self.emit(AppEvent::Status {
                text: "No model".into(),
                variant: "warning".into(),
            });
        }
        self.refresh_models();
    }

    /// Ensure a model is loaded. The caller must hold `transcribe_gate`.
    fn ensure_engine_loaded_locked(self: &Arc<Self>) -> Result<(), String> {
        if self.engine.lock().is_some() {
            return Ok(());
        }
        let Some(model_id) = self.reloadable_model().or_else(models::best_available) else {
            return Err("No speech model downloaded. Open Models to download one.".into());
        };
        self.log(&format!(
            "Reloading {} for the next transcription...",
            models::display_name(&model_id)
        ));
        self.load_model_locked(&model_id)
    }

    fn transcribe_pcm(
        self: &Arc<Self>,
        pcm: &[f32],
        language_override: Option<String>,
        profile: &Profile,
    ) -> Result<TranscriptionResult, String> {
        self.touch_activity();
        let _gate = self.transcribe_gate.lock();
        self.ensure_engine_loaded_locked()?;
        self.touch_activity();
        let raw_lang = language_override.unwrap_or_else(|| self.settings.lock().language.clone());
        let lang_opt = {
            let v = raw_lang.trim();
            if v.is_empty() || v.eq_ignore_ascii_case("auto") {
                None
            } else {
                Some(v)
            }
        };
        let mut guard = self.engine.lock();
        let Some(engine) = guard.as_mut() else {
            return Err("Model not loaded yet. Download and load a model from Models.".into());
        };
        engine.transcribe(pcm, lang_opt, profile)
    }

    pub fn toggle_listening(self: &Arc<Self>) {
        if self.recording.load(Ordering::SeqCst) {
            self.stop_listening();
            return;
        }
        if self.phone_recording.load(Ordering::SeqCst) {
            self.log("Phone mic is busy transcribing — wait a moment before using desktop mic");
            self.emit(AppEvent::Toast {
                title: "Phone mic busy".into(),
                message: "Wait for the phone transcription to finish, then try again.".into(),
                variant: "warning".into(),
            });
            return;
        }
        if self.model_state.lock().model_id.is_none()
            && self.reloadable_model().is_none()
            && models::best_available().is_none()
        {
            self.log("No model downloaded yet");
            self.emit(AppEvent::Toast {
                title: "Model not ready".into(),
                message: "Download a model from the Models page first.".into(),
                variant: "warning".into(),
            });
            return;
        }
        if self.recording.swap(true, Ordering::SeqCst) {
            return;
        }
        self.touch_activity();
        let target = inject::get_foreground_window();
        let device_index = self.settings.lock().audio_device;
        let svc = self.clone();
        let level_cb: Arc<dyn Fn(f32) + Send + Sync> = Arc::new(move |level: f32| {
            let now_ms = svc.started_at.elapsed().as_millis() as u64;
            let last = svc.last_level_ms.load(Ordering::Relaxed);
            if now_ms.saturating_sub(last) >= 45 {
                svc.last_level_ms.store(now_ms, Ordering::Relaxed);
                svc.emit(AppEvent::AudioLevel(level));
            }
        });
        // The capture worker opens the microphone off the UI / keyboard-hook thread.
        let session = self.capture_session.fetch_add(1, Ordering::SeqCst) + 1;
        if self
            .capture_tx
            .send(CaptureCmd::Start {
                session,
                device_index,
                target,
                level_cb,
            })
            .is_err()
        {
            self.recording.store(false, Ordering::SeqCst);
            self.log("Microphone worker is not running");
            self.emit(AppEvent::Toast {
                title: "Microphone error".into(),
                message: "The microphone worker is not running.".into(),
                variant: "error".into(),
            });
        }
    }

    pub fn stop_listening(self: &Arc<Self>) {
        if !self.recording.swap(false, Ordering::SeqCst) {
            return;
        }
        let session = self.capture_session.load(Ordering::SeqCst);
        let _ = self.capture_tx.send(CaptureCmd::Stop { session });
    }

    pub fn cancel_recording(&self) {
        if self.recording.swap(false, Ordering::SeqCst) {
            // Invalidate any start still waiting in the queue.
            self.capture_session.fetch_add(1, Ordering::SeqCst);
            let _ = self.capture_tx.send(CaptureCmd::Cancel);
        }
    }

    fn capture_worker(weak: std::sync::Weak<Self>, rx: std::sync::mpsc::Receiver<CaptureCmd>) {
        let mut active: Option<(u64, isize)> = None;
        while let Ok(cmd) = rx.recv() {
            let Some(svc) = weak.upgrade() else {
                break;
            };
            match cmd {
                CaptureCmd::Start {
                    session,
                    device_index,
                    target,
                    level_cb,
                } => {
                    // Superseded by a newer start, stop or cancel before the
                    // microphone even opened.
                    if !svc.recording.load(Ordering::SeqCst)
                        || session != svc.capture_session.load(Ordering::SeqCst)
                    {
                        continue;
                    }
                    match svc.audio.start(device_index, level_cb) {
                        Ok(()) => {
                            active = Some((session, target));
                            sfx::record_start();
                            svc.emit(AppEvent::Listening {
                                listening: true,
                                source: "mic".into(),
                            });
                            svc.emit(AppEvent::Status {
                                text: "Listening...".into(),
                                variant: "warning".into(),
                            });
                        }
                        Err(e) => {
                            svc.recording.store(false, Ordering::SeqCst);
                            sfx::error();
                            svc.log(&format!("Microphone error: {e}"));
                            svc.emit(AppEvent::Toast {
                                title: "Microphone error".into(),
                                message: e,
                                variant: "error".into(),
                            });
                            svc.emit(AppEvent::Status {
                                text: "Mic error".into(),
                                variant: "error".into(),
                            });
                        }
                    }
                }
                CaptureCmd::Stop { session } => {
                    let Some((active_session, target)) = active.take() else {
                        continue;
                    };
                    if active_session != session {
                        // A stale stop for an already-superseded session: keep
                        // the newer recording running.
                        active = Some((active_session, target));
                        continue;
                    }
                    let path = svc.audio.stop();
                    sfx::record_stop();
                    svc.emit(AppEvent::AudioLevel(0.0));
                    svc.emit(AppEvent::Listening {
                        listening: false,
                        source: "mic".into(),
                    });
                    match path {
                        Some(wav) => {
                            svc.emit(AppEvent::Transcribing(true));
                            svc.emit(AppEvent::Status {
                                text: "Transcribing...".into(),
                                variant: "warning".into(),
                            });
                            let worker = svc.clone();
                            let spawned = thread::Builder::new()
                                .name("wwf-finalize".into())
                                .spawn(move || worker.finalize_mic(&wav, target));
                            if let Err(e) = spawned {
                                svc.emit(AppEvent::Transcribing(false));
                                svc.log(&format!("Transcription error: {e}"));
                                svc.emit(AppEvent::Status {
                                    text: "Ready".into(),
                                    variant: "success".into(),
                                });
                            }
                        }
                        None => {
                            svc.emit(AppEvent::Status {
                                text: "Ready".into(),
                                variant: "success".into(),
                            });
                        }
                    }
                }
                CaptureCmd::Cancel => {
                    let was_active = active.take().is_some();
                    svc.audio.cancel();
                    if was_active {
                        svc.emit(AppEvent::AudioLevel(0.0));
                        svc.emit(AppEvent::Listening {
                            listening: false,
                            source: "mic".into(),
                        });
                        svc.emit(AppEvent::Status {
                            text: "Ready".into(),
                            variant: "success".into(),
                        });
                    }
                    svc.log("Recording cancelled");
                }
            }
        }
    }

    fn finalize_mic(self: &Arc<Self>, path: &Path, target: isize) {
        let profile = self.settings.lock().active_profile();
        let cancel = AtomicBool::new(false);
        let result = media::decode_to_mono_16k(path, &cancel)
            .and_then(|pcm| self.transcribe_pcm(&pcm, None, &profile));
        match result {
            Ok(res) => {
                self.publish(&res.text, &res.language, res.elapsed_ms, "mic", true, target);
                self.emit(AppEvent::Status {
                    text: "Ready".into(),
                    variant: "success".into(),
                });
            }
            Err(e) => {
                sfx::error();
                self.log(&format!("Transcription error: {e}"));
                self.emit(AppEvent::Status {
                    text: "Error".into(),
                    variant: "error".into(),
                });
                self.emit(AppEvent::Toast {
                    title: "Transcription failed".into(),
                    message: e,
                    variant: "error".into(),
                });
            }
        }
        self.emit(AppEvent::Transcribing(false));
        let _ = std::fs::remove_file(path);
    }

    pub fn publish(
        &self,
        text: &str,
        language: &str,
        elapsed_ms: u64,
        source: &str,
        allow_inject: bool,
        target: isize,
    ) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            if source != "phone" {
                self.log("No speech detected");
            }
            self.emit(AppEvent::Transcription {
                text: String::new(),
                meta: "No speech detected".into(),
            });
            return;
        }
        let timing = if elapsed_ms >= 1000 {
            format!("{:.1}s", elapsed_ms as f64 / 1000.0)
        } else {
            format!("{elapsed_ms} ms")
        };
        let meta = if language.is_empty() {
            timing
        } else {
            format!("{language} · {timing}")
        };
        self.emit(AppEvent::Transcription {
            text: trimmed.to_string(),
            meta,
        });
        // The microphone path already played the "done" sound when recording
        // stopped; file/phone jobs play it when their transcript is ready.
        if source != "mic" {
            sfx::transcription_done();
        }
        let preview: String = trimmed.chars().take(60).collect();
        self.log(&format!("Transcribed in {elapsed_ms} ms: {preview}"));

        let auto_paste = self.settings.lock().auto_paste;
        let mut action = "copied";
        if allow_inject && auto_paste {
            // paste_text copies to the clipboard itself and only sends the
            // paste shortcut when the intended window is still focused.
            if inject::paste_text(trimmed, target) {
                action = "typed";
            }
        } else {
            inject::copy_to_clipboard(trimmed);
        }

        let now = chrono::Local::now();
        let entry = HistoryEntry {
            action: action.into(),
            text: trimmed.to_string(),
            timestamp: now.format("%Y/%m/%d %H:%M").to_string(),
            ts: now.to_rfc3339(),
            source: source.into(),
            language: language.to_string(),
            confidence: 0.0,
        };
        let snapshot = {
            let mut hist = self.history.lock();
            history::add(&mut hist, entry);
            history::save(&hist);
            hist.clone()
        };
        self.emit(AppEvent::History(snapshot));
    }

    fn phone_worker(weak: std::sync::Weak<Self>, mut rx: mpsc::UnboundedReceiver<PhoneAudioJob>) {
        while let Some(job) = rx.blocking_recv() {
            let path = PathBuf::from(&job.wav_path);
            let Some(svc) = weak.upgrade() else {
                let _ = std::fs::remove_file(&path);
                break;
            };
            svc.touch_activity();
            svc.phone_recording.store(true, Ordering::SeqCst);
            svc.emit(AppEvent::Status {
                text: "Transcribing...".into(),
                variant: "warning".into(),
            });
            let cancel = AtomicBool::new(false);
            let result = (|| -> Result<String, String> {
                let profile = svc.settings.lock().active_profile();
                let pcm = media::decode_to_mono_16k(&path, &cancel)?;
                let res = svc.transcribe_pcm(&pcm, None, &profile)?;
                let text = res.text.trim().to_string();
                svc.publish(&text, &res.language, res.elapsed_ms, "phone", false, 0);
                svc.emit(AppEvent::Status {
                    text: "Ready".into(),
                    variant: "success".into(),
                });
                Ok(text)
            })();
            if let Err(e) = &result {
                sfx::error();
                svc.log(&format!("Phone mic error: {e}"));
                svc.emit(AppEvent::Status {
                    text: "Ready".into(),
                    variant: "error".into(),
                });
            }
            svc.phone_recording.store(false, Ordering::SeqCst);
            let _ = job.reply.send(result);
            let _ = std::fs::remove_file(&path);
        }
    }

    pub fn phone_toggle(self: &Arc<Self>) {
        if self.phone.is_running() {
            self.phone.stop();
        } else if let Err(e) = self.phone.start(DEFAULT_PORT) {
            self.log(&format!("Phone mic failed: {e}"));
            self.emit(AppEvent::Toast {
                title: "Phone mic failed".into(),
                message: e,
                variant: "error".into(),
            });
            self.emit(AppEvent::Phone(self.phone.status()));
        }
    }

    pub fn transcribe_file(self: &Arc<Self>, path: &str) {
        self.transcribe_file_with_mode(path, false);
    }

    /// Transcribe an audio/video file. When `music` is true, vocals are first
    /// separated from the music with MDX-Net and the lyrics profile is used.
    pub fn transcribe_file_with_mode(self: &Arc<Self>, path: &str, music: bool) {
        let p = PathBuf::from(path);
        if music && !models::separator_downloaded() {
            self.emit(AppEvent::FileProgress {
                status: "error".into(),
                message: "The vocal separator is not downloaded. Download it from the Models page.".into(),
                progress: 0.0,
                elapsed: 0.0,
                file_name: String::new(),
            });
            return;
        }
        if !p.is_file() {
            self.emit(AppEvent::FileProgress {
                status: "error".into(),
                message: "File not found.".into(),
                progress: 0.0,
                elapsed: 0.0,
                file_name: String::new(),
            });
            return;
        }
        if self.model_state.lock().model_id.is_none()
            && self.reloadable_model().is_none()
            && models::best_available().is_none()
        {
            self.emit(AppEvent::FileProgress {
                status: "error".into(),
                message: "No model downloaded yet. Open Models to download one.".into(),
                progress: 0.0,
                elapsed: 0.0,
                file_name: String::new(),
            });
            return;
        }
        if self.file_busy.swap(true, Ordering::SeqCst) {
            self.emit(AppEvent::FileProgress {
                status: "error".into(),
                message: "Another file is already being transcribed.".into(),
                progress: 0.0,
                elapsed: 0.0,
                file_name: String::new(),
            });
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        *self.file_cancel.lock() = Some(cancel.clone());
        self.emit(AppEvent::FileBusy(true));
        let svc = self.clone();
        let spawned = thread::Builder::new()
            .name("wwf-file-transcribe".into())
            .spawn(move || svc.transcribe_file_worker(p, cancel, music));
        if let Err(e) = spawned {
            *self.file_cancel.lock() = None;
            self.file_busy.store(false, Ordering::SeqCst);
            self.emit(AppEvent::FileBusy(false));
            let message = format!("Could not start the file transcriber: {e}");
            self.log(&format!("File transcription error: {message}"));
            self.emit(AppEvent::FileProgress {
                status: "error".into(),
                message,
                progress: 0.0,
                elapsed: 0.0,
                file_name: String::new(),
            });
        }
    }

    pub fn cancel_file_transcribe(&self) {
        if let Some(flag) = self.file_cancel.lock().as_ref() {
            flag.store(true, Ordering::SeqCst);
        }
    }

    fn transcribe_file_worker(self: &Arc<Self>, input: PathBuf, cancel: Arc<AtomicBool>, music: bool) {
        let started = Instant::now();
        let file_name = input
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let report = |status: &str, message: String, progress: f64| {
            self.emit(AppEvent::FileProgress {
                status: status.into(),
                message,
                progress,
                elapsed: started.elapsed().as_secs_f64(),
                file_name: file_name.clone(),
            });
        };

        let outcome: Result<(), String> = (|| {
            let pcm;
            let profile;
            if music {
                report("decoding", format!("Decoding {file_name}..."), 6.0);
                let (left, right) = media::decode_to_stereo_44k(&input, &cancel)?;
                if cancel.load(Ordering::SeqCst) {
                    return Err("Cancelled".into());
                }
                report(
                    "separating",
                    "Loading vocal separator...".into(),
                    12.0,
                );
                let mut separator = crate::vocals::VocalSeparator::load(
                    &models::separator_path(),
                    crate::stt::default_cpu_threads() as usize,
                )?;
                let (vl, vr) = crate::vocals::separate(
                    &mut separator,
                    &left,
                    &right,
                    &cancel,
                    &mut |frac| {
                        if !cancel.load(Ordering::SeqCst) {
                            report(
                                "separating",
                                "Separating voice from music...".into(),
                                15.0 + frac as f64 * 50.0,
                            );
                        }
                    },
                )?;
                drop(separator);
                drop(left);
                drop(right);
                if cancel.load(Ordering::SeqCst) {
                    return Err("Cancelled".into());
                }
                pcm = media::stereo_to_mono_16k(&vl, &vr, &cancel)?;
                drop(vl);
                drop(vr);
                profile = self.settings.lock().music_profile();
                report("transcribing", "Transcribing lyrics...".into(), 70.0);
            } else {
                report("decoding", format!("Decoding {file_name}..."), 15.0);
                pcm = media::decode_to_mono_16k(&input, &cancel)?;
                if cancel.load(Ordering::SeqCst) {
                    return Err("Cancelled".into());
                }
                profile = self.settings.lock().active_profile();
                report("transcribing", "Transcribing...".into(), 55.0);
            }
            let res = self.transcribe_pcm(&pcm, None, &profile)?;
            if cancel.load(Ordering::SeqCst) {
                return Err("Cancelled".into());
            }
            self.publish(&res.text, &res.language, res.elapsed_ms, "file", false, 0);
            report("done", "Done".into(), 100.0);
            Ok(())
        })();

        match outcome {
            Ok(()) => {}
            Err(e) if e == "Cancelled" => {
                report("cancelled", "Cancelled".into(), 0.0);
                self.log("File transcription cancelled");
            }
            Err(e) => {
                report("error", e.clone(), 0.0);
                self.log(&format!("File transcription error: {e}"));
                sfx::error();
            }
        }
        *self.file_cancel.lock() = None;
        self.file_busy.store(false, Ordering::SeqCst);
        self.emit(AppEvent::FileBusy(false));
    }

    pub fn set_setting(self: &Arc<Self>, key: &str, value: &Value) {
        let mut log_message: Option<String> = None;
        let mut rescan_models = false;
        let mut reload_model = false;
        {
            let mut s = self.settings.lock();
            if is_tuning_key(key) {
                if settings::apply_flat_setting(&mut s, key, value) {
                    s.copy_active_into("voice");
                }
                s.save();
                self.bump_settings_rev();
                return;
            }
            match key {
                "startup" | "start_on_boot" => {
                    if let Some(b) = value.as_bool() {
                        s.start_on_boot = b;
                        match platform::set_start_on_boot(b) {
                            Ok(()) => {
                                log_message = Some(format!(
                                    "Start on boot {}",
                                    if b { "enabled" } else { "disabled" }
                                ));
                            }
                            Err(e) => {
                                s.start_on_boot = !b;
                                log_message = Some(format!("Start on boot failed: {e}"));
                            }
                        }
                    }
                }
                "model_dir" => {
                    if value.is_null() {
                        s.model_dir = None;
                    } else if let Some(dir) = value.as_str() {
                        s.model_dir = if dir.trim().is_empty() {
                            None
                        } else {
                            Some(dir.to_string())
                        };
                    }
                    paths::set_models_root(s.model_dir.as_deref());
                    rescan_models = true;
                    log_message = Some(format!(
                        "Models folder set to {}",
                        s.model_dir.clone().unwrap_or_else(|| {
                            paths::default_models_root().to_string_lossy().to_string()
                        })
                    ));
                }
                _ => {
                    if settings::apply_flat_setting(&mut s, key, value) {
                        match key {
                            "sfx" => {
                                sfx::set_enabled(s.sfx);
                                log_message = Some(format!("Sound effects set to {}", s.sfx));
                            }
                            "hotkey_chord" => {
                                crate::hotkey::update_chord_from_csv(
                                    s.hotkey_chord.as_deref().unwrap_or(""),
                                );
                                log_message = Some(format!(
                                    "Hotkey set to {}",
                                    crate::hotkey::chord_display(s.hotkey_chord.as_deref())
                                ));
                            }
                            "auto_paste" => {
                                log_message = Some(format!("Auto-paste set to {}", s.auto_paste));
                            }
                            "language" => {
                                log_message = Some(format!("Language set to {}", s.language));
                            }
                            "audio_device" => {
                                log_message = Some(if s.audio_device < 0 {
                                    "Microphone set to System default".to_string()
                                } else if let Some(name) =
                                    self.audio_devices.lock().get(s.audio_device as usize)
                                {
                                    format!("Microphone set to {name}")
                                } else {
                                    format!("Microphone set to device {}", s.audio_device)
                                });
                            }
                            "theme" => {
                                log_message = Some(format!("Theme set to {}", s.theme));
                            }
                            "gpu_acceleration" => {
                                log_message = Some(if s.gpu_acceleration {
                                    "GPU acceleration enabled (CUDA / Vulkan when available)".to_string()
                                } else {
                                    "GPU acceleration disabled; using CPU".to_string()
                                });
                                reload_model = true;
                            }
                            "model_unload_secs" => {
                                self.touch_activity();
                                log_message = Some(if s.model_unload_secs == 0 {
                                    "Model stays loaded while idle".to_string()
                                } else {
                                    format!("Model unloads after {}s idle", s.model_unload_secs)
                                });
                            }
                            _ => {}
                        }
                    }
                }
            }
            s.save();
            self.bump_settings_rev();
        }
        if rescan_models {
            self.refresh_models();
        }
        if let Some(msg) = log_message {
            self.log(&msg);
        }
        if reload_model
            && !self.load_in_progress.load(Ordering::SeqCst)
            && self.engine.lock().is_some()
        {
            if let Some(id) = self.reloadable_model() {
                self.load_model(&id);
            }
        }
    }

    pub fn save_profile(self: &Arc<Self>, values: &Value) {
        {
            let mut s = self.settings.lock();
            s.set_profile_values("voice", values);
            s.apply_profile_to_flat("voice");
            s.save();
            self.bump_settings_rev();
        }
        self.log("Recognition tuning saved");
    }

    pub fn pick_directory(self: &Arc<Self>, purpose: &str) {
        let purpose = purpose.to_string();
        let svc = self.clone();
        thread::Builder::new()
            .name("wwf-pick-dir".into())
            .spawn(move || {
                let title = if purpose == "models" {
                    "Select models storage folder"
                } else {
                    "Select a folder"
                };
                if let Some(dir) = rfd::FileDialog::new().set_title(title).pick_folder() {
                    let text = dir.to_string_lossy().to_string();
                    if purpose == "models" || purpose == "model_dir" {
                        svc.set_setting("model_dir", &json!(text));
                    }
                }
            })
            .ok();
    }

    pub fn open_directory(&self, kind: &str) {
        let target = match kind {
            "models" => paths::models_root(),
            "logs" => paths::log_path(),
            _ => paths::app_data_root(),
        };
        inject::open_folder(&target.to_string_lossy());
    }

    /// Re-enumerate microphones (for example after plugging one in).
    pub fn rescan_audio_devices(self: &Arc<Self>) {
        let svc = self.clone();
        let _ = thread::Builder::new()
            .name("wwf-audio-devices".into())
            .spawn(move || {
                let (devices, default_device) = svc.audio.device_info();
                *svc.audio_devices.lock() = devices.clone();
                *svc.default_audio_device.lock() = default_device.clone();
                svc.emit(AppEvent::Hardware {
                    hardware: svc.hardware(),
                    audio_devices: devices,
                    default_audio_device: default_device,
                });
            });
    }

    pub fn copy_text(&self, text: &str) {
        inject::copy_to_clipboard(text);
        self.log("Copied to clipboard");
    }

    /// Save an inline edit of the newest capture (the latest result box).
    pub fn update_latest_capture(&self, new_text: &str) {
        let trimmed = new_text.trim();
        if trimmed.is_empty() {
            return;
        }
        let snapshot = {
            let mut hist = self.history.lock();
            let Some(first) = hist.first_mut() else {
                return;
            };
            if first.text == trimmed {
                return;
            }
            first.text = trimmed.to_string();
            history::save(&hist);
            hist.clone()
        };
        self.emit(AppEvent::History(snapshot));
    }

    pub fn delete_history_entry(&self, ts: &str, text: &str) {
        let snapshot = {
            let mut hist = self.history.lock();
            if history::remove(&mut hist, ts, text) {
                history::save(&hist);
                self.log("Deleted capture");
            } else {
                return;
            }
            hist.clone()
        };
        self.emit(AppEvent::History(snapshot));
    }

    pub fn clear_history(&self) {
        let snapshot = {
            let mut hist = self.history.lock();
            hist.clear();
            history::save(&hist);
            hist.clone()
        };
        self.log("History cleared");
        self.emit(AppEvent::History(snapshot));
    }

    pub fn check_for_updates(self: &Arc<Self>) {
        {
            let mut st = self.update_state.lock();
            if st.checking || st.downloading {
                return;
            }
            st.checking = true;
            st.error = None;
            st.status = String::new();
            let snap = st.clone();
            drop(st);
            self.emit(AppEvent::Update(snap));
        }
        let svc = self.clone();
        thread::Builder::new()
            .name("wwf-update-check".into())
            .spawn(move || {
                let result = update::check_for_update(update::CURRENT_VERSION);
                let mut st = svc.update_state.lock();
                st.checking = false;
                match result {
                    Ok(Some(info)) => {
                        svc.log(&format!("Update available: {}", info.version));
                        st.info = Some(info);
                        st.status = "available".into();
                    }
                    Ok(None) => {
                        st.info = None;
                        st.status = "up_to_date".into();
                    }
                    Err(e) => {
                        st.error = Some(e);
                        st.status = "error".into();
                    }
                }
                let snap = st.clone();
                drop(st);
                svc.emit(AppEvent::Update(snap));
            })
            .ok();
    }

    pub fn download_update(self: &Arc<Self>) {
        let info = {
            let mut st = self.update_state.lock();
            if st.downloading {
                return;
            }
            let Some(info) = st.info.clone() else {
                return;
            };
            st.downloading = true;
            st.progress = 0;
            st.status = "downloading".into();
            st.error = None;
            let snap = st.clone();
            drop(st);
            self.emit(AppEvent::Update(snap));
            info
        };
        let svc = self.clone();
        thread::Builder::new()
            .name("wwf-update-download".into())
            .spawn(move || {
                let result = update::download_and_extract(&info.download_url, |pct| {
                    let mut st = svc.update_state.lock();
                    st.progress = pct;
                    let snap = st.clone();
                    drop(st);
                    svc.emit(AppEvent::Update(snap));
                });
                let mut st = svc.update_state.lock();
                st.downloading = false;
                match result {
                    Ok(dir) => {
                        *svc.update_dir.lock() = Some(dir);
                        st.progress = 100;
                        st.status = "ready".into();
                        svc.log(&format!(
                            "Update {} downloaded and ready to install",
                            info.version
                        ));
                    }
                    Err(e) => {
                        st.status = "error".into();
                        st.error = Some(e);
                    }
                }
                let snap = st.clone();
                drop(st);
                svc.emit(AppEvent::Update(snap));
            })
            .ok();
    }

    pub fn apply_update(self: &Arc<Self>) {
        let Some(dir) = self.update_dir.lock().clone() else {
            self.emit(AppEvent::Toast {
                title: "Update failed".into(),
                message: "No downloaded update found.".into(),
                variant: "error".into(),
            });
            return;
        };
        let install_dir = update::resolve_install_dir();
        let script = match update::write_updater_script(&install_dir, &dir) {
            Ok(p) => p,
            Err(e) => {
                self.log(&format!("Update apply failed: {e}"));
                self.emit(AppEvent::Toast {
                    title: "Update failed".into(),
                    message: e,
                    variant: "error".into(),
                });
                return;
            }
        };
        let elevate = update::is_under_program_files(&install_dir);
        if let Err(e) = update::launch_updater(&script, elevate) {
            self.log(&format!("Update apply failed: {e}"));
            self.emit(AppEvent::Toast {
                title: "Update failed".into(),
                message: e,
                variant: "error".into(),
            });
            return;
        }
        self.shutdown();
        std::process::exit(0);
    }

    pub fn shutdown(&self) {
        if self.recording.swap(false, Ordering::SeqCst) {
            self.audio.cancel();
        }
        if let Some(flag) = self.file_cancel.lock().as_ref() {
            flag.store(true, Ordering::SeqCst);
        }
        let all: Vec<Arc<AtomicBool>> = self.downloads.lock().values().cloned().collect();
        for flag in all {
            flag.store(true, Ordering::SeqCst);
        }
        self.phone.stop();
        // Do not block app exit on an in-flight transcription; the OS reclaims
        // the model memory when the process ends.
        if let Some(mut engine) = self.engine.try_lock() {
            engine.take();
        }
        let s = self.settings.lock().clone();
        let _ = s.save_to(&paths::settings_path());
    }
}

fn idle_watchdog(weak: std::sync::Weak<AppService>) {
    loop {
        thread::sleep(Duration::from_secs(5));
        let Some(svc) = weak.upgrade() else {
            return;
        };
        svc.maybe_unload_idle();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_service(dir: &Path) -> (Arc<AppService>, Arc<Mutex<Vec<AppEvent>>>) {
        std::env::set_var("WINWHISPER_DATA_DIR", dir);
        let events: Arc<Mutex<Vec<AppEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let ev_clone = events.clone();
        let sink: EventSink = Arc::new(move |ev| {
            ev_clone.lock().push(ev);
        });
        (AppService::new(sink), events)
    }

    fn sample_entry(text: &str) -> HistoryEntry {
        HistoryEntry {
            action: "Typed".into(),
            text: text.into(),
            timestamp: "2026/01/01 10:00".into(),
            ts: format!("ts-{text}"),
            source: "mic".into(),
            language: "en".into(),
            confidence: 0.0,
        }
    }

    #[test]
    fn tuning_key_detection() {
        assert!(is_tuning_key("temperature"));
        assert!(is_tuning_key("hotwords"));
        assert!(!is_tuning_key("language"));
        assert!(!is_tuning_key("model_dir"));
    }

    #[test]
    fn service_settings_flow() {
        let _guard = paths::TEST_ENV_LOCK.lock();
        let dir = std::env::temp_dir().join(format!("wwf-svc-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let (svc, events) = test_service(&dir);
        let rev0 = svc.settings_revision();
        svc.set_setting("temperature", &json!(0.4));
        assert!(svc.settings_revision() > rev0);
        let s = svc.settings();
        assert_eq!(s.temperature, 0.4);
        assert_eq!(s.voice_profile.temperature, 0.4);
        svc.set_setting("model_dir", &json!(dir.to_string_lossy()));
        assert!(svc.settings().model_dir.is_some());
        svc.phone.stop();
        assert!(events.lock().iter().any(|e| matches!(e, AppEvent::Log(_))));
        svc.shutdown();
        paths::set_models_root(None);
        std::env::remove_var("WINWHISPER_DATA_DIR");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hotkey_setting_updates_live_chord_and_resets_to_default() {
        let _guard = paths::TEST_ENV_LOCK.lock();
        let dir = std::env::temp_dir().join(format!("wwf-svc-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let (svc, _events) = test_service(&dir);
        svc.set_setting("hotkey_chord", &json!(["ControlLeft", "KeyK"]));
        assert_eq!(crate::hotkey::active_chord_vks(), vec![0x11, 0x4B]);
        svc.set_setting("hotkey_chord", &json!([]));
        assert_eq!(crate::hotkey::active_chord_vks(), vec![0x11, 0x12, 0x53]);
        svc.set_setting("hotkey_chord", &json!("ControlLeft,AltLeft,KeyS"));
        assert_eq!(crate::hotkey::active_chord_vks(), vec![0x11, 0x12, 0x53]);
        svc.shutdown();
        std::env::remove_var("WINWHISPER_DATA_DIR");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_transcription_emits_no_speech_and_skips_history() {
        let _guard = paths::TEST_ENV_LOCK.lock();
        let dir = std::env::temp_dir().join(format!("wwf-svc-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let (svc, events) = test_service(&dir);
        svc.publish("   \n", "en", 12, "mic", true, 0);
        assert!(svc.history().is_empty());
        assert!(events.lock().iter().any(|e| matches!(
            e,
            AppEvent::Transcription { text, meta } if text.is_empty() && meta == "No speech detected"
        )));
        svc.shutdown();
        std::env::remove_var("WINWHISPER_DATA_DIR");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_edit_delete_and_clear_flow() {
        let _guard = paths::TEST_ENV_LOCK.lock();
        let dir = std::env::temp_dir().join(format!("wwf-svc-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let (svc, events) = test_service(&dir);
        {
            let mut hist = svc.history.lock();
            history::add(&mut hist, sample_entry("first"));
            history::add(&mut hist, sample_entry("second"));
        }
        svc.update_latest_capture("  edited second  ");
        assert_eq!(svc.history()[0].text, "edited second");
        svc.update_latest_capture("   ");
        assert_eq!(svc.history()[0].text, "edited second");
        svc.delete_history_entry("ts-first", "first");
        assert_eq!(svc.history().len(), 1);
        svc.delete_history_entry("ts-nope", "nope");
        assert_eq!(svc.history().len(), 1);
        svc.clear_history();
        assert!(svc.history().is_empty());
        assert!(events.lock().iter().any(|e| matches!(e, AppEvent::History(h) if h.is_empty())));
        svc.shutdown();
        std::env::remove_var("WINWHISPER_DATA_DIR");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_model_error_keeps_active_model_state() {
        let _guard = paths::TEST_ENV_LOCK.lock();
        let dir = std::env::temp_dir().join(format!("wwf-svc-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let (svc, _events) = test_service(&dir);
        svc.set_model_state(ModelState {
            model_id: Some("tiny".into()),
            backend: "Vulkan".into(),
            note: "note".into(),
            loading: false,
            error: None,
            standby: false,
        });
        let err = svc.load_model_inner("not-a-real-model").unwrap_err();
        assert!(err.contains("not downloaded"));
        let st = svc.model_state();
        assert_eq!(st.model_id.as_deref(), Some("tiny"));
        assert_eq!(st.backend, "Vulkan");
        assert!(st.error.is_some());
        assert!(!st.loading);
        svc.shutdown();
        std::env::remove_var("WINWHISPER_DATA_DIR");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
