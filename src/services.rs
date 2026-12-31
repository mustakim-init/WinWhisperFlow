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
use crate::hotkey::{self, HotkeyAction};
use crate::inject;
use crate::media;
use crate::models::{self, DownloadProgress, ModelInfo};
use crate::paths;
use crate::phone_mic::{PhoneAudioJob, PhoneEvent, PhoneMic, PhoneStatus, DEFAULT_PORT};
use crate::platform;
use crate::settings::{self, Profile, Settings};
use crate::sfx;
use crate::stt::{NativeEngine, TranscriptionResult};
use crate::text_cleanup;
use crate::update::{self, UpdateInfo};

const LOG_CAP: usize = 2000;

enum CaptureCmd {
    Start {
        session: u64,
        device_index: i32,
        target: isize,
        warm: bool,
        is_test: bool,
        level_cb: Arc<dyn Fn(f32) + Send + Sync>,
    },
    Stop {
        session: u64,
    },
    Cancel,
    SetWarm {
        enabled: bool,
        device_index: i32,
    },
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
    /// Result of a microphone test recording (never pasted or saved to Captures).
    MicTestResult { peak_level: f32, text: Option<String> },
    ModelVerified { model: String, ok: bool, message: String },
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
    recording: Arc<AtomicBool>,
    hold_active: AtomicBool,
    cancel_transcribe: Mutex<Option<Arc<AtomicBool>>>,
    verifying: Mutex<std::collections::HashSet<String>>,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutEvent {
    Press,
    Release(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutStep {
    None,
    Start,
    Stop,
    Toggle,
}

/// Pure decision table for the three shortcut modes:
/// - `toggle`: press toggles recording, release does nothing.
/// - `hold` (push-to-talk): press starts, release stops (if we started it).
/// - `hold_or_toggle`: press starts; release stops only when held for at least
///   `threshold_ms` (otherwise it becomes a toggled-on recording). Pressing
///   again while recording stops.
pub fn shortcut_decision(
    mode: &str,
    ev: ShortcutEvent,
    recording: bool,
    threshold_ms: u64,
    hold_active: bool,
) -> (ShortcutStep, bool) {
    match mode {
        "hold" => match ev {
            ShortcutEvent::Press => {
                if recording {
                    (ShortcutStep::None, false)
                } else {
                    (ShortcutStep::Start, true)
                }
            }
            ShortcutEvent::Release(_) => {
                if hold_active && recording {
                    (ShortcutStep::Stop, false)
                } else {
                    (ShortcutStep::None, false)
                }
            }
        },
        "hold_or_toggle" => match ev {
            ShortcutEvent::Press => {
                if recording {
                    (ShortcutStep::Stop, false)
                } else {
                    (ShortcutStep::Start, true)
                }
            }
            ShortcutEvent::Release(held_ms) => {
                if hold_active && recording && held_ms >= threshold_ms {
                    (ShortcutStep::Stop, false)
                } else {
                    (ShortcutStep::None, false)
                }
            }
        },
        _ => match ev {
            ShortcutEvent::Press => (ShortcutStep::Toggle, false),
            ShortcutEvent::Release(_) => (ShortcutStep::None, false),
        },
    }
}

/// Remove saved recording files that no capture references any more.
/// Only ever touches `.wav` files directly inside our own recordings folder.
fn cleanup_orphan_recordings(entries: &[HistoryEntry]) {
    let dir = paths::recordings_dir();
    let Ok(read_dir) = std::fs::read_dir(&dir) else {
        return;
    };
    for item in read_dir.flatten() {
        let p = item.path();
        if p.parent() != Some(dir.as_path()) {
            continue;
        }
        if p.extension().and_then(|s| s.to_str()) != Some("wav") {
            continue;
        }
        let text_path = p.to_string_lossy().to_string();
        let referenced = entries
            .iter()
            .any(|e| e.audio_path.as_deref() == Some(text_path.as_str()));
        if !referenced {
            let _ = std::fs::remove_file(&p);
        }
    }
}

fn remove_recording_file_safely(audio_path: Option<&str>) {
    if let Some(p) = audio_path {
        let path = Path::new(p);
        if path.parent() == Some(paths::recordings_dir().as_path()) {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn save_recording_copy(src: &Path) -> Option<String> {
    let dir = paths::recordings_dir();
    std::fs::create_dir_all(&dir).ok()?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let dest = dir.join(format!("{stamp}-{}.wav", uuid::Uuid::new_v4().simple()));
    std::fs::copy(src, &dest).ok()?;
    Some(dest.to_string_lossy().to_string())
}

impl AppService {
    pub fn new(events: EventSink) -> Arc<Self> {
        let settings = Settings::load();
        paths::set_models_root(settings.model_dir.as_deref());
        sfx::set_enabled(settings.sfx);

        let loaded_history = history::load_with(
            &paths::history_path(),
            settings.history_limit as usize,
            settings.history_retention_days,
        );
        cleanup_orphan_recordings(&loaded_history);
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
            recording: Arc::new(AtomicBool::new(false)),
            hold_active: AtomicBool::new(false),
            cancel_transcribe: Mutex::new(None),
            verifying: Mutex::new(std::collections::HashSet::new()),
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
        let smart_wanted = {
            let s = self.settings.lock();
            crate::smart::needed(&s)
        };
        if smart_wanted && !crate::smart::ready() {
            self.download_smart_model();
        }

        let (warm_on, mic_index) = {
            let s = self.settings.lock();
            (s.keep_mic_warm, s.audio_device)
        };
        if warm_on {
            let _ = self.capture_tx.send(CaptureCmd::SetWarm {
                enabled: true,
                device_index: mic_index,
            });
        }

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
        let opts = {
            let s = self.settings.lock();
            models::DownloadOptions {
                mirror: s.hf_mirror.clone(),
                proxy: s.http_proxy.clone(),
            }
        };
        let svc = self.clone();
        let id_for_thread = model_id.clone();
        let spawned = thread::Builder::new()
            .name("wwf-download".into())
            .spawn(move || {
                let res = if is_separator {
                    models::download_separator_with_options(cancel, &opts, |p| {
                        let terminal =
                            p.status == "done" || p.status == "error" || p.status == "cancelled";
                        svc.emit(AppEvent::Download(p));
                        if terminal {
                            svc.refresh_models();
                        }
                    })
                } else {
                    models::download_model_with_options(&id_for_thread, cancel, &opts, |p| {
                        let terminal =
                            p.status == "done" || p.status == "error" || p.status == "cancelled";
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
                        svc.log("Download paused (progress saved — click Download to resume)");
                        svc.emit(AppEvent::Toast {
                            title: "Download paused".into(),
                            message: "Partial progress is saved. Click Download again to continue from where you stopped.".into(),
                            variant: "info".into(),
                        });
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

    pub fn download_smart_model(self: &Arc<Self>) {
        if cfg!(test) || crate::smart::ready() {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut dl = self.downloads.lock();
            if dl.contains_key(crate::smart::SMART_ID) {
                return;
            }
            dl.insert(crate::smart::SMART_ID.to_string(), cancel.clone());
        }
        let opts = {
            let s = self.settings.lock();
            models::DownloadOptions {
                mirror: s.hf_mirror.clone(),
                proxy: s.http_proxy.clone(),
            }
        };
        self.log("Downloading smart text model (runs only on this PC)...");
        let svc = self.clone();
        let spawned = thread::Builder::new()
            .name("wwf-smart-download".into())
            .spawn(move || {
                let res = crate::smart::download(cancel, &opts, |p| svc.emit(AppEvent::Download(p)));
                svc.downloads.lock().remove(crate::smart::SMART_ID);
                match res {
                    Ok(()) => {
                        svc.log("Smart text model ready (grammar, spoken commands and lists run on this PC)");
                        svc.emit(AppEvent::Toast {
                            title: "Smart text ready".into(),
                            message: "Grammar fixing, spoken commands and list formatting now use the local AI model on this PC.".into(),
                            variant: "success".into(),
                        });
                    }
                    Err(e) if e == "Download cancelled" => {
                        svc.log("Smart text model download paused (click Download smart model to resume)");
                    }
                    Err(e) => {
                        svc.log(&format!("Smart text model download failed: {e}"));
                        svc.emit(AppEvent::Toast {
                            title: "Smart model download failed".into(),
                            message: e,
                            variant: "error".into(),
                        });
                    }
                }
            });
        if let Err(e) = spawned {
            self.downloads.lock().remove(crate::smart::SMART_ID);
            self.log(&format!("Smart text model download failed: {e}"));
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
        // Unload first: on Windows a memory-mapped model file cannot be deleted
        // while the engine still has it open.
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
        models::delete_model(&model_id);
        if models::model_path(&model_id).exists() {
            self.log(&format!(
                "Could not remove {} from disk (file in use)",
                models::display_name(&model_id)
            ));
            self.emit(AppEvent::Toast {
                title: "Could not delete file".into(),
                message: "The model file is still in use by another program. Close it and try again.".into(),
                variant: "error".into(),
            });
        } else {
            self.log(&format!("Deleted {}", models::display_name(&model_id)));
        }
        self.refresh_models();
    }

    /// Verify a model file's checksum off the UI thread and report the result.
    pub fn verify_model(self: &Arc<Self>, raw_id: &str) {
        let model_id = models::normalize_id(raw_id);
        if model_id.is_empty() || !self.verifying.lock().insert(model_id.clone()) {
            return;
        }
        self.log(&format!("Verifying {}...", models::display_name(&model_id)));
        let svc = self.clone();
        thread::Builder::new()
            .name("wwf-verify-model".into())
            .spawn(move || {
                let res = models::verify_model(&model_id);
                svc.verifying.lock().remove(&model_id);
                match res {
                    Ok(msg) => {
                        svc.log(&format!("{}: {msg}", models::display_name(&model_id)));
                        svc.emit(AppEvent::ModelVerified {
                            model: model_id.clone(),
                            ok: true,
                            message: msg.clone(),
                        });
                        svc.emit(AppEvent::Toast {
                            title: "Model verified".into(),
                            message: format!("{}: {msg}", models::display_name(&model_id)),
                            variant: "success".into(),
                        });
                    }
                    Err(msg) => {
                        svc.log(&format!("Verification failed for {}: {msg}", models::display_name(&model_id)));
                        svc.emit(AppEvent::ModelVerified {
                            model: model_id.clone(),
                            ok: false,
                            message: msg.clone(),
                        });
                        svc.emit(AppEvent::Toast {
                            title: "Model check failed".into(),
                            message: msg,
                            variant: "warning".into(),
                        });
                    }
                }
            })
            .ok();
    }

    /// Re-download a damaged catalog model from scratch (unloads it first so
    /// Windows releases the file).
    pub fn repair_model(self: &Arc<Self>, raw_id: &str) {
        let model_id = models::normalize_id(raw_id);
        if models::find(&model_id).is_none() {
            self.emit(AppEvent::Toast {
                title: "Cannot repair automatically".into(),
                message: "Only built-in models can be re-downloaded. Re-import your GGUF file instead.".into(),
                variant: "warning".into(),
            });
            return;
        }
        if self.downloads.lock().contains_key(&model_id) {
            return;
        }
        let svc = self.clone();
        thread::Builder::new()
            .name("wwf-repair-model".into())
            .spawn(move || {
                {
                    let _gate = svc.transcribe_gate.lock();
                    svc.engine.lock().take();
                }
                if svc.model_state.lock().model_id.as_deref() == Some(model_id.as_str()) {
                    *svc.last_model_id.lock() = None;
                    svc.set_model_state(ModelState {
                        model_id: None,
                        backend: "CPU".into(),
                        note: String::new(),
                        loading: false,
                        error: None,
                        standby: false,
                    });
                }
                models::delete_model(&model_id);
                if models::model_path(&model_id).exists() {
                    svc.emit(AppEvent::Toast {
                        title: "Repair failed".into(),
                        message: "Could not remove the damaged file. Restart the app and try again.".into(),
                        variant: "error".into(),
                    });
                    svc.refresh_models();
                    return;
                }
                svc.refresh_models();
                svc.download_model(&model_id);
            })
            .ok();
    }

    /// Open a file picker (off the UI thread) to import a custom `.gguf` model.
    pub fn import_model_dialog(self: &Arc<Self>) {
        let svc = self.clone();
        thread::Builder::new()
            .name("wwf-import-model".into())
            .spawn(move || {
                let picked = rfd::FileDialog::new()
                    .set_title("Choose a GGUF speech model")
                    .add_filter("GGUF speech model", &["gguf"])
                    .pick_file();
                if let Some(path) = picked {
                    let _ = svc.import_model_file(&path);
                }
            })
            .ok();
    }

    pub fn import_model_file(self: &Arc<Self>, path: &Path) -> Result<String, String> {
        match models::import_gguf(path) {
            Ok(entry) => {
                self.log(&format!(
                    "Imported custom model '{}' ({})",
                    entry.display_name,
                    models::family_label(&entry.family)
                ));
                self.refresh_models();
                self.emit(AppEvent::Toast {
                    title: "Model imported".into(),
                    message: format!("{} is ready. Press Load to use it.", entry.display_name),
                    variant: "success".into(),
                });
                Ok(entry.id)
            }
            Err(e) => {
                self.log(&format!("Model import failed: {e}"));
                self.emit(AppEvent::Toast {
                    title: "Import failed".into(),
                    message: e.clone(),
                    variant: "error".into(),
                });
                Err(e)
            }
        }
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

    /// Transcribe PCM with optional VAD trimming/pause shortening and
    /// pause-aligned long-form chunking. The model stays loaded and holds the
    /// gate for all chunks of one utterance so they run back-to-back.
    #[allow(clippy::too_many_arguments)]
    fn transcribe_pcm_opts(
        self: &Arc<Self>,
        pcm: &[f32],
        language_override: Option<String>,
        profile: &Profile,
        use_vad: bool,
        chunk_long: bool,
        cancel: Option<&AtomicBool>,
    ) -> Result<TranscriptionResult, String> {
        self.touch_activity();
        let raw_lang = language_override.unwrap_or_else(|| self.settings.lock().language.clone());
        let lang_opt = {
            let v = raw_lang.trim();
            if v.is_empty() || v.eq_ignore_ascii_case("auto") {
                None
            } else {
                Some(v.to_string())
            }
        };
        let chunks = crate::vad::prepare_audio(pcm, use_vad, chunk_long);
        if chunks.is_empty() {
            // No speech energy found — skip loading/running the model entirely.
            return Ok(TranscriptionResult {
                text: String::new(),
                language: String::new(),
                elapsed_ms: 0,
            });
        }

        let _gate = self.transcribe_gate.lock();
        self.ensure_engine_loaded_locked()?;
        self.touch_activity();
        let mut guard = self.engine.lock();
        let Some(engine) = guard.as_mut() else {
            return Err("Model not loaded yet. Download and load a model from Models.".into());
        };

        let started = Instant::now();
        let total = chunks.len();
        let mut full_text = String::new();
        let mut detected_lang: Option<String> = None;
        let mut success_count = 0usize;
        let mut last_err: Option<String> = None;

        for (i, chunk) in chunks.iter().enumerate() {
            if cancel.map(|c| c.load(Ordering::SeqCst)).unwrap_or(false) {
                return Err("Cancelled".into());
            }
            match engine.transcribe(chunk, lang_opt.as_deref(), profile) {
                Ok(res) => {
                    success_count += 1;
                    let piece = res.text.trim();
                    if !piece.is_empty() {
                        if !full_text.is_empty() {
                            full_text.push(' ');
                        }
                        full_text.push_str(piece);
                    }
                    if detected_lang.is_none() && !res.language.is_empty() {
                        detected_lang = Some(res.language.clone());
                    }
                }
                Err(e) => {
                    last_err = Some(e.clone());
                    self.log(&format!("Part {} of {total} failed: {e}", i + 1));
                }
            }
            if total > 1 && i + 1 < total {
                self.log(&format!("Long recording: finished part {} of {total}...", i + 1));
            }
        }

        if success_count == 0 {
            if let Some(err) = last_err {
                return Err(err);
            }
        }
        let fallback_lang = if lang_opt.is_none() || raw_lang.trim().eq_ignore_ascii_case("auto") {
            String::new()
        } else {
            raw_lang
        };
        Ok(TranscriptionResult {
            text: full_text,
            language: detected_lang.unwrap_or(fallback_lang),
            elapsed_ms: started.elapsed().as_millis() as u64,
        })
    }

    pub fn recording_flag(&self) -> Arc<AtomicBool> {
        self.recording.clone()
    }

    pub fn handle_hotkey_action(self: &Arc<Self>, action: HotkeyAction) {
        match action {
            HotkeyAction::MainDown => self.apply_shortcut_event(ShortcutEvent::Press),
            HotkeyAction::MainUp { held_ms } => {
                self.apply_shortcut_event(ShortcutEvent::Release(held_ms))
            }
            HotkeyAction::PasteLast => self.paste_last(),
            HotkeyAction::Cancel => {
                self.cancel_recording();
                if self.file_busy.load(Ordering::SeqCst) {
                    self.cancel_file_transcribe();
                }
            }
        }
    }

    fn apply_shortcut_event(self: &Arc<Self>, ev: ShortcutEvent) {
        let (mode, threshold) = {
            let s = self.settings.lock();
            (s.shortcut_mode.clone(), s.hold_threshold_ms)
        };
        let recording = self.recording.load(Ordering::SeqCst);
        let hold_active = self.hold_active.load(Ordering::SeqCst);
        let (step, next_hold) = shortcut_decision(&mode, ev, recording, threshold, hold_active);
        self.hold_active.store(next_hold, Ordering::SeqCst);
        match step {
            ShortcutStep::None => {}
            ShortcutStep::Toggle => self.toggle_listening(),
            ShortcutStep::Start => {
                if !self.recording.load(Ordering::SeqCst) {
                    self.toggle_listening();
                }
            }
            ShortcutStep::Stop => self.stop_listening(),
        }
    }

    /// Re-paste the most recent capture into whichever app is focused right now.
    pub fn paste_last(&self) {
        let text = self.history.lock().first().map(|e| e.text.clone());
        let Some(text) = text else {
            self.emit(AppEvent::Toast {
                title: "Nothing to paste yet".into(),
                message: "Dictate something first, then press your Paste Last shortcut.".into(),
                variant: "info".into(),
            });
            return;
        };
        let target = inject::get_foreground_window();
        let (method, restore, delay) = {
            let s = self.settings.lock();
            (s.paste_method.clone(), s.restore_clipboard, s.paste_delay_ms)
        };
        thread::Builder::new()
            .name("wwf-paste-last".into())
            .spawn(move || {
                let ok = inject::paste_text(&text, target, &method, restore, delay, None);
                crate::paths::log_line(if ok {
                    "[hotkey] pasted last capture"
                } else {
                    "[hotkey] copied last capture to clipboard (could not focus target app)"
                });
            })
            .ok();
    }

    pub fn toggle_listening(self: &Arc<Self>) {
        if self.recording.load(Ordering::SeqCst) {
            self.stop_listening();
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
        self.begin_mic_capture(false);
    }

    /// Start a microphone test recording. Works even before any model is
    /// downloaded; the result is shown only in the UI, never pasted or saved.
    pub fn start_mic_test(self: &Arc<Self>) {
        if self.recording.load(Ordering::SeqCst) {
            self.emit(AppEvent::Toast {
                title: "Microphone busy".into(),
                message: "Finish your current recording before testing the microphone.".into(),
                variant: "warning".into(),
            });
            return;
        }
        self.begin_mic_capture(true);
    }

    pub fn stop_mic_test(self: &Arc<Self>) {
        self.stop_listening();
    }

    fn begin_mic_capture(self: &Arc<Self>, is_test: bool) {
        if self.phone_recording.load(Ordering::SeqCst) {
            self.log("Phone mic is busy transcribing — wait a moment before using desktop mic");
            self.emit(AppEvent::Toast {
                title: "Phone mic busy".into(),
                message: "Wait for the phone transcription to finish, then try again.".into(),
                variant: "warning".into(),
            });
            return;
        }
        if self.recording.swap(true, Ordering::SeqCst) {
            return;
        }
        self.hold_active.store(false, Ordering::SeqCst);
        self.touch_activity();
        let target = if is_test { 0 } else { inject::get_foreground_window() };
        let (device_index, warm) = {
            let s = self.settings.lock();
            (s.audio_device, s.keep_mic_warm)
        };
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
                warm,
                is_test,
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
        self.hold_active.store(false, Ordering::SeqCst);
        let session = self.capture_session.load(Ordering::SeqCst);
        let _ = self.capture_tx.send(CaptureCmd::Stop { session });
    }

    pub fn cancel_recording(&self) {
        if let Some(flag) = self.cancel_transcribe.lock().as_ref() {
            flag.store(true, Ordering::SeqCst);
        }
        if self.recording.swap(false, Ordering::SeqCst) {
            self.hold_active.store(false, Ordering::SeqCst);
            // Invalidate any start still waiting in the queue.
            self.capture_session.fetch_add(1, Ordering::SeqCst);
            let _ = self.capture_tx.send(CaptureCmd::Cancel);
        }
    }

    fn capture_worker(weak: std::sync::Weak<Self>, rx: std::sync::mpsc::Receiver<CaptureCmd>) {
        // (session, paste target, is_mic_test)
        let mut active: Option<(u64, isize, bool)> = None;
        while let Ok(cmd) = rx.recv() {
            let Some(svc) = weak.upgrade() else {
                break;
            };
            match cmd {
                CaptureCmd::SetWarm { enabled, device_index } => {
                    svc.audio.set_warm(enabled, device_index);
                }
                CaptureCmd::Start {
                    session,
                    device_index,
                    target,
                    warm,
                    is_test,
                    level_cb,
                } => {
                    // Superseded by a newer start, stop or cancel before the
                    // microphone even opened.
                    if !svc.recording.load(Ordering::SeqCst)
                        || session != svc.capture_session.load(Ordering::SeqCst)
                    {
                        continue;
                    }
                    match svc.audio.start_mode(device_index, warm, level_cb) {
                        Ok(()) => {
                            active = Some((session, target, is_test));
                            sfx::record_start();
                            let source = if is_test { "mic_test" } else { "mic" };
                            svc.emit(AppEvent::Listening {
                                listening: true,
                                source: source.into(),
                            });
                            svc.emit(AppEvent::Status {
                                text: if is_test { "Testing mic..." } else { "Listening..." }.into(),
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
                            if is_test {
                                svc.emit(AppEvent::Listening {
                                    listening: false,
                                    source: "mic_test".into(),
                                });
                            }
                        }
                    }
                }
                CaptureCmd::Stop { session } => {
                    let Some((active_session, target, is_test)) = active.take() else {
                        continue;
                    };
                    if active_session != session {
                        // A stale stop for an already-superseded session: keep
                        // the newer recording running.
                        active = Some((active_session, target, is_test));
                        continue;
                    }
                    let path = svc.audio.stop();
                    sfx::record_stop();
                    svc.emit(AppEvent::AudioLevel(0.0));
                    let source = if is_test { "mic_test" } else { "mic" };
                    svc.emit(AppEvent::Listening {
                        listening: false,
                        source: source.into(),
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
                                .spawn(move || worker.finalize_mic(&wav, target, is_test));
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
                            if is_test {
                                svc.emit(AppEvent::MicTestResult {
                                    peak_level: 0.0,
                                    text: None,
                                });
                            }
                            svc.emit(AppEvent::Status {
                                text: "Ready".into(),
                                variant: "success".into(),
                            });
                        }
                    }
                }
                CaptureCmd::Cancel => {
                    let cancelled_source = active
                        .take()
                        .map(|(_, _, is_test)| if is_test { "mic_test" } else { "mic" });
                    svc.audio.cancel();
                    if let Some(source) = cancelled_source {
                        svc.emit(AppEvent::AudioLevel(0.0));
                        svc.emit(AppEvent::Listening {
                            listening: false,
                            source: source.into(),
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

    fn finalize_mic(self: &Arc<Self>, path: &Path, target: isize, is_test: bool) {
        let s = self.settings.lock().clone();
        let profile = s.active_profile();
        let decode_cancel = AtomicBool::new(false);

        if is_test {
            let mut peak: f32 = 0.0;
            let mut heard: Option<String> = None;
            if let Ok(pcm) = media::decode_to_mono_16k(path, &decode_cancel) {
                peak = pcm.iter().fold(0.0f32, |m, &v| m.max(v.abs()));
                if peak >= 0.003 {
                    let model_ready = self.engine.lock().is_some()
                        || self.reloadable_model().is_some()
                        || models::best_available().is_some();
                    if model_ready {
                        if let Ok(res) = self.transcribe_pcm_opts(&pcm, None, &profile, true, false, None) {
                            if !res.text.trim().is_empty() {
                                heard = Some(text_cleanup::process(&res.text, &res.language, &s));
                            }
                        }
                    }
                }
            }
            self.emit(AppEvent::MicTestResult {
                peak_level: peak,
                text: heard,
            });
            self.emit(AppEvent::Status {
                text: "Ready".into(),
                variant: "success".into(),
            });
            self.emit(AppEvent::Transcribing(false));
            let _ = std::fs::remove_file(path);
            return;
        }

        let cancel_flag = Arc::new(AtomicBool::new(false));
        *self.cancel_transcribe.lock() = Some(cancel_flag.clone());
        let result = media::decode_to_mono_16k(path, &decode_cancel).and_then(|pcm| {
            self.transcribe_pcm_opts(
                &pcm,
                None,
                &profile,
                s.vad_enabled,
                s.long_form_chunking,
                Some(&cancel_flag),
            )
        });
        *self.cancel_transcribe.lock() = None;

        match result {
            Ok(res) => {
                let has_speech = !res.text.trim().is_empty();
                let audio_copy = if s.keep_recordings && has_speech {
                    save_recording_copy(path)
                } else {
                    None
                };
                self.publish(
                    &res.text,
                    &res.language,
                    res.elapsed_ms,
                    "mic",
                    true,
                    target,
                    audio_copy,
                );
                self.emit(AppEvent::Status {
                    text: "Ready".into(),
                    variant: "success".into(),
                });
            }
            Err(e) if e == "Cancelled" => {
                self.log("Transcription cancelled");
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

    /// Clean up dictated text, paste/copy it according to settings and record
    /// it in Captures. Returns the cleaned text.
    #[allow(clippy::too_many_arguments)]
    pub fn publish(
        &self,
        text: &str,
        language: &str,
        elapsed_ms: u64,
        source: &str,
        allow_inject: bool,
        target: isize,
        audio_path: Option<String>,
    ) -> String {
        let settings = self.settings.lock().clone();
        let use_smart = settings.cleanup_enabled
            && crate::smart::needed(&settings)
            && crate::smart::ready();
        if use_smart {
            self.emit(AppEvent::Status {
                text: "Improving text...".into(),
                variant: "warning".into(),
            });
        }
        let processed = text_cleanup::process(text, language, &settings);
        if use_smart {
            self.log(&format!(
                "Smart text cleanup in {} ms",
                crate::smart::last_elapsed_ms()
            ));
        }
        if processed.trim().is_empty() {
            remove_recording_file_safely(audio_path.as_deref());
            if source != "phone" {
                self.log("No speech detected");
            }
            self.emit(AppEvent::Transcription {
                text: String::new(),
                meta: "No speech detected".into(),
            });
            return String::new();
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
            text: processed.clone(),
            meta,
        });
        // The microphone path already played the "done" sound when recording
        // stopped; file/phone jobs play it when their transcript is ready.
        if source != "mic" {
            sfx::transcription_done();
        }
        let preview: String = processed.trim().chars().take(60).collect();
        self.log(&format!("Transcribed in {elapsed_ms} ms: {preview}"));

        let auto_paste = settings.auto_paste;
        let mut action = "copied";
        if allow_inject && auto_paste {
            // paste_text copies to the clipboard itself and only sends the
            // paste shortcut when the intended window is still focused.
            let submit = if settings.auto_submit {
                Some(settings.submit_key.as_str())
            } else {
                None
            };
            if inject::paste_text(
                &processed,
                target,
                &settings.paste_method,
                settings.restore_clipboard,
                settings.paste_delay_ms,
                submit,
            ) {
                action = "typed";
            }
        } else {
            inject::copy_to_clipboard(&processed);
        }

        let now = chrono::Local::now();
        let entry = HistoryEntry {
            action: action.into(),
            text: processed.trim_end().to_string(),
            timestamp: now.format("%Y/%m/%d %H:%M").to_string(),
            ts: now.to_rfc3339(),
            source: source.into(),
            language: language.to_string(),
            confidence: 0.0,
            favorite: false,
            audio_path,
        };
        let snapshot = {
            let mut hist = self.history.lock();
            history::add(&mut hist, entry, settings.history_limit as usize);
            history::prune(
                &mut hist,
                settings.history_limit as usize,
                settings.history_retention_days,
                chrono::Utc::now(),
            );
            history::save(&hist);
            hist.clone()
        };
        cleanup_orphan_recordings(&snapshot);
        self.emit(AppEvent::History(snapshot));
        processed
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
                let (profile, use_vad, chunk_long) = {
                    let s = svc.settings.lock();
                    (s.active_profile(), s.vad_enabled, s.long_form_chunking)
                };
                let pcm = media::decode_to_mono_16k(&path, &cancel)?;
                let res =
                    svc.transcribe_pcm_opts(&pcm, None, &profile, use_vad, chunk_long, None)?;
                let text = svc.publish(&res.text, &res.language, res.elapsed_ms, "phone", false, 0, None);
                svc.emit(AppEvent::Status {
                    text: "Ready".into(),
                    variant: "success".into(),
                });
                Ok(text.trim().to_string())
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
            let (use_vad, chunk_long) = {
                let s = self.settings.lock();
                (s.vad_enabled, s.long_form_chunking)
            };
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
            let res = self.transcribe_pcm_opts(
                &pcm,
                None,
                &profile,
                !music && use_vad,
                chunk_long,
                Some(&cancel),
            )?;
            if cancel.load(Ordering::SeqCst) {
                return Err("Cancelled".into());
            }
            self.publish(&res.text, &res.language, res.elapsed_ms, "file", false, 0, None);
            self.emit(AppEvent::Status {
                text: "Ready".into(),
                variant: "success".into(),
            });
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
                            "hotkey_chord" | "paste_last_hotkey" | "cancel_hotkey" => {
                                hotkey::update_bindings(&hotkey::HotkeyConfig {
                                    main: s.hotkey_chord.clone(),
                                    paste_last: s.paste_last_hotkey.clone(),
                                    cancel: s.cancel_hotkey.clone(),
                                });
                                log_message = Some(format!(
                                    "Shortcuts: dictation {}, paste last {}, cancel {}",
                                    hotkey::chord_display(s.hotkey_chord.as_deref()),
                                    hotkey::optional_chord_display(s.paste_last_hotkey.as_deref()),
                                    hotkey::optional_chord_display(s.cancel_hotkey.as_deref())
                                ));
                            }
                            "shortcut_mode" => {
                                log_message = Some(format!(
                                    "Shortcut mode set to {}",
                                    match s.shortcut_mode.as_str() {
                                        "hold" => "hold to talk",
                                        "hold_or_toggle" => "hold or tap",
                                        _ => "toggle (press to start/stop)",
                                    }
                                ));
                            }
                            "auto_paste" => {
                                log_message = Some(format!("Auto-paste set to {}", s.auto_paste));
                            }
                            "language" => {
                                log_message = Some(format!("Language set to {}", s.language));
                            }
                            "audio_device" => {
                                if s.keep_mic_warm && !self.recording.load(Ordering::SeqCst) {
                                    let _ = self.capture_tx.send(CaptureCmd::SetWarm {
                                        enabled: true,
                                        device_index: s.audio_device,
                                    });
                                }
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
                            "keep_mic_warm" => {
                                if !self.recording.load(Ordering::SeqCst) {
                                    let _ = self.capture_tx.send(CaptureCmd::SetWarm {
                                        enabled: s.keep_mic_warm,
                                        device_index: s.audio_device,
                                    });
                                }
                                log_message = Some(format!(
                                    "Warm microphone (pre-roll) set to {}",
                                    s.keep_mic_warm
                                ));
                            }
                            "vad_enabled" => {
                                log_message = Some(format!("Silence trimming (VAD) set to {}", s.vad_enabled));
                            }
                            "long_form_chunking" => {
                                log_message = Some(format!("Long-form chunking set to {}", s.long_form_chunking));
                            }
                            "history_limit" | "history_retention_days" => {
                                let limit = s.history_limit as usize;
                                let days = s.history_retention_days;
                                let snapshot = {
                                    let mut hist = self.history.lock();
                                    history::prune(&mut hist, limit, days, chrono::Utc::now());
                                    history::save(&hist);
                                    hist.clone()
                                };
                                cleanup_orphan_recordings(&snapshot);
                                self.emit(AppEvent::History(snapshot));
                                log_message = Some(format!(
                                    "Captures limit set to {limit} items ({})",
                                    if days == 0 {
                                        "keep forever".to_string()
                                    } else {
                                        format!("max {days} days")
                                    }
                                ));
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
        let smart_wanted = {
            let s = self.settings.lock();
            crate::smart::needed(&s)
        };
        if smart_wanted && !crate::smart::ready() {
            self.download_smart_model();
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
            "recordings" => {
                let dir = paths::recordings_dir();
                let _ = std::fs::create_dir_all(&dir);
                dir
            }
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
        let ts = { self.history.lock().first().map(|e| e.ts.clone()) };
        if let Some(ts) = ts {
            self.update_history_entry(&ts, new_text);
        }
    }

    /// Edit the text of any capture by its timestamp id.
    pub fn update_history_entry(&self, ts: &str, new_text: &str) {
        let trimmed = new_text.trim();
        if trimmed.is_empty() {
            return;
        }
        let snapshot = {
            let mut hist = self.history.lock();
            let Some(entry) = hist.iter_mut().find(|e| e.ts == ts) else {
                return;
            };
            if entry.text == trimmed {
                return;
            }
            entry.text = trimmed.to_string();
            history::save(&hist);
            hist.clone()
        };
        self.emit(AppEvent::History(snapshot));
    }

    pub fn toggle_favorite(&self, ts: &str) {
        let snapshot = {
            let mut hist = self.history.lock();
            let Some(entry) = hist.iter_mut().find(|e| e.ts == ts) else {
                return;
            };
            entry.favorite = !entry.favorite;
            history::save(&hist);
            hist.clone()
        };
        self.emit(AppEvent::History(snapshot));
    }

    pub fn play_recording(&self, path: &str) {
        let p = Path::new(path);
        if p.parent() != Some(paths::recordings_dir().as_path()) || !p.is_file() {
            self.emit(AppEvent::Toast {
                title: "Recording not found".into(),
                message: "That audio file is no longer on disk.".into(),
                variant: "warning".into(),
            });
            return;
        }
        inject::play_file(path);
    }

    pub fn delete_history_entry(&self, ts: &str, text: &str) {
        let (snapshot, audio_to_delete) = {
            let mut hist = self.history.lock();
            let audio = hist
                .iter()
                .find(|e| e.ts == ts && e.text == text)
                .and_then(|e| e.audio_path.clone());
            if history::remove(&mut hist, ts, text) {
                history::save(&hist);
                self.log("Deleted capture");
            } else {
                return;
            }
            (hist.clone(), audio)
        };
        remove_recording_file_safely(audio_to_delete.as_deref());
        self.emit(AppEvent::History(snapshot));
    }

    /// Clear non-favorite captures. Starred captures (and their recordings)
    /// are always kept.
    pub fn clear_history(&self) {
        let (snapshot, removed_audio) = {
            let mut hist = self.history.lock();
            let mut audio: Vec<Option<String>> = Vec::new();
            hist.retain(|e| {
                if e.favorite {
                    true
                } else {
                    audio.push(e.audio_path.clone());
                    false
                }
            });
            history::save(&hist);
            (hist.clone(), audio)
        };
        for a in removed_audio {
            remove_recording_file_safely(a.as_deref());
        }
        cleanup_orphan_recordings(&snapshot);
        self.log("History cleared (favorites kept)");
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
        if let Some(flag) = self.cancel_transcribe.lock().as_ref() {
            flag.store(true, Ordering::SeqCst);
        }
        self.audio.set_warm(false, -1);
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
        crate::smart::shutdown();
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
        sfx::set_enabled(false);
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
            favorite: false,
            audio_path: None,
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

        svc.set_setting("paste_last_hotkey", &json!("ControlLeft,ShiftLeft,KeyP"));
        svc.set_setting("cancel_hotkey", &json!("AltLeft,KeyQ"));
        let (_, pl, cancel) = crate::hotkey::active_bindings();
        assert_eq!(pl, vec![0x10, 0x11, 0x50]);
        assert_eq!(cancel, vec![0x12, 0x51]);
        svc.set_setting("cancel_hotkey", &json!(null));
        assert!(crate::hotkey::active_bindings().2.is_empty());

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
        svc.publish("   \n", "en", 12, "mic", true, 0, None);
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
            history::add(&mut hist, sample_entry("first"), 200);
            history::add(&mut hist, sample_entry("second"), 200);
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
    fn shortcut_modes_decide_correctly() {
        use ShortcutEvent::{Press, Release};
        use ShortcutStep::{None, Start, Stop, Toggle};
        // toggle
        assert_eq!(shortcut_decision("toggle", Press, false, 300, false), (Toggle, false));
        assert_eq!(shortcut_decision("toggle", Press, true, 300, false), (Toggle, false));
        assert_eq!(shortcut_decision("toggle", Release(20), true, 300, false), (None, false));

        // hold (push-to-talk)
        assert_eq!(shortcut_decision("hold", Press, false, 300, false), (Start, true));
        assert_eq!(shortcut_decision("hold", Release(120), true, 300, true), (Stop, false));
        // Started via UI button (not hotkey): releasing hotkey must not stop it.
        assert_eq!(shortcut_decision("hold", Release(500), true, 300, false), (None, false));

        // hold_or_toggle
        // Short tap: starts on press, stays recording on release -> toggled on.
        assert_eq!(shortcut_decision("hold_or_toggle", Press, false, 300, false), (Start, true));
        assert_eq!(shortcut_decision("hold_or_toggle", Release(120), true, 300, true), (None, false));
        // Next press stops the toggled recording.
        assert_eq!(shortcut_decision("hold_or_toggle", Press, true, 300, false), (Stop, false));
        // Long hold: release after threshold stops.
        assert_eq!(shortcut_decision("hold_or_toggle", Release(600), true, 300, true), (Stop, false));
    }

    #[test]
    fn publish_cleans_text_and_honors_trailing_space() {
        let _guard = paths::TEST_ENV_LOCK.lock();
        let dir = std::env::temp_dir().join(format!("wwf-svc-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let (svc, _events) = test_service(&dir);
        svc.set_setting("append_trailing_space", &json!(true));
        let out = svc.publish("um, hello world", "en", 10, "mic", false, 0, None);
        assert_eq!(out, "Hello world ");
        assert_eq!(svc.history()[0].text, "Hello world");

        // Filler-only utterance cleans down to nothing -> no history entry.
        svc.publish("um.", "en", 10, "mic", false, 0, None);
        assert_eq!(svc.history().len(), 1);
        svc.shutdown();
        std::env::remove_var("WINWHISPER_DATA_DIR");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn favorites_survive_clear_and_limit_and_recording_files_cleanup() {
        let _guard = paths::TEST_ENV_LOCK.lock();
        let dir = std::env::temp_dir().join(format!("wwf-svc-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let (svc, _events) = test_service(&dir);

        // Create a real recording file and one outside the recordings folder.
        let rec_dir = paths::recordings_dir();
        std::fs::create_dir_all(&rec_dir).unwrap();
        let wav = rec_dir.join("keepme.wav");
        std::fs::write(&wav, b"RIFF0000").unwrap();
        let outside = dir.join("outside.wav");
        std::fs::write(&outside, b"RIFF0000").unwrap();

        {
            let mut hist = svc.history.lock();
            let mut fav = sample_entry("favorite note");
            fav.favorite = true;
            fav.ts = "ts-fav".into();
            hist.push(fav);

            let mut e1 = sample_entry("note with audio");
            e1.ts = "ts-audio".into();
            e1.audio_path = Some(wav.to_string_lossy().to_string());
            hist.push(e1);

            // Safety check: a path outside recordings_dir must never be deleted.
            let mut evil = sample_entry("evil path");
            evil.ts = "ts-evil".into();
            evil.audio_path = Some(outside.to_string_lossy().to_string());
            hist.push(evil);
            history::save(&hist);
        }

        svc.toggle_favorite("ts-audio");
        assert!(svc.history().iter().find(|e| e.ts == "ts-audio").unwrap().favorite);
        svc.toggle_favorite("ts-audio");
        assert!(!svc.history().iter().find(|e| e.ts == "ts-audio").unwrap().favorite);

        // Editing by ts works for older entries.
        svc.update_history_entry("ts-fav", "edited fav");
        assert!(svc.history().iter().any(|e| e.text == "edited fav"));

        // Delete the entry with audio -> wav deleted.
        let audio_text = svc.history().iter().find(|e| e.ts == "ts-audio").unwrap().text.clone();
        svc.delete_history_entry("ts-audio", &audio_text);
        assert!(!wav.exists());

        // Clear all removes non-favorites, keeps favorites, and never touches outside files.
        svc.clear_history();
        let remaining = svc.history();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].ts, "ts-fav");
        assert!(outside.exists());

        // Retention setting prunes old entries immediately.
        svc.set_setting("history_limit", &json!(10));
        assert_eq!(svc.history().len(), 1, "favorite still kept above limit changes");
        assert!(svc.history()[0].favorite);

        svc.shutdown();
        std::env::remove_var("WINWHISPER_DATA_DIR");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_limit_setting_caps_non_favorites_immediately() {
        let _guard = paths::TEST_ENV_LOCK.lock();
        let dir = std::env::temp_dir().join(format!("wwf-svc-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let (svc, _events) = test_service(&dir);
        {
            let mut hist = svc.history.lock();
            for i in 0..30 {
                history::add(&mut hist, sample_entry(&format!("n{i}")), 200);
            }
            hist.last_mut().unwrap().favorite = true;
            history::save(&hist);
        }
        svc.set_setting("history_limit", &json!(12));
        let h = svc.history();
        assert_eq!(h.len(), 13, "12 non-favorites + 1 favorite");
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
