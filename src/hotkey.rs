use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

#[cfg(target_os = "windows")]
use std::thread;
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, SetWindowsHookExW, UnhookWindowsHookEx, KBDLLHOOKSTRUCT, MSG,
    WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

/// Events delivered to the app from the global keyboard hook.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotkeyAction {
    /// Main shortcut chord pressed down.
    MainDown,
    /// Main shortcut chord released (any key of the chord went up).
    MainUp { held_ms: u64 },
    /// "Paste last dictation" shortcut.
    PasteLast,
    /// "Cancel recording" shortcut (or Escape while recording).
    Cancel,
}

pub type HotkeyCallback = Arc<dyn Fn(HotkeyAction) + Send + Sync>;

#[derive(Clone, Debug, Default)]
pub struct HotkeyConfig {
    pub main: Option<String>,
    pub paste_last: Option<String>,
    pub cancel: Option<String>,
}

struct Bindings {
    main: Vec<i32>,
    paste_last: Vec<i32>,
    cancel: Vec<i32>,
}

impl Bindings {
    fn new() -> Self {
        Self {
            main: chord_names_to_vks(&default_chord()),
            paste_last: Vec::new(),
            cancel: Vec::new(),
        }
    }
}

static BINDINGS: OnceLock<Mutex<Bindings>> = OnceLock::new();
static CALLBACK: OnceLock<HotkeyCallback> = OnceLock::new();
static RECORDING: OnceLock<Arc<AtomicBool>> = OnceLock::new();
static LAST_ACTION: OnceLock<Mutex<(Instant, Instant, Instant)>> = OnceLock::new();
static STARTED: AtomicBool = AtomicBool::new(false);
static TOGGLE_TX: OnceLock<SyncSender<HotkeyAction>> = OnceLock::new();

fn bindings() -> &'static Mutex<Bindings> {
    BINDINGS.get_or_init(|| Mutex::new(Bindings::new()))
}

fn old_instant() -> Instant {
    Instant::now()
        .checked_sub(Duration::from_secs(10))
        .unwrap_or_else(Instant::now)
}

fn last_action() -> &'static Mutex<(Instant, Instant, Instant)> {
    LAST_ACTION.get_or_init(|| Mutex::new((old_instant(), old_instant(), old_instant())))
}

pub fn default_chord() -> Vec<String> {
    vec!["ControlLeft".into(), "AltLeft".into(), "KeyS".into()]
}

pub fn key_name_to_vk(name: &str) -> i32 {
    match name {
        "Control" | "ControlLeft" | "ControlRight" | "Ctrl" => 0x11,
        "Alt" | "AltLeft" | "AltRight" => 0x12,
        "Shift" | "ShiftLeft" | "ShiftRight" => 0x10,
        "Meta" | "MetaLeft" | "MetaRight" | "OSLeft" | "OSRight" | "Win" | "Super" => 0x5B,
        "Space" => 0x20,
        "Enter" => 0x0D,
        "Tab" => 0x09,
        "Escape" => 0x1B,
        "Backspace" => 0x08,
        _ if name.starts_with("Key") && name.len() == 4 => {
            let ch = name.as_bytes()[3];
            if ch.is_ascii_alphabetic() {
                ch.to_ascii_uppercase() as i32
            } else {
                0
            }
        }
        _ if name.starts_with("Digit") && name.len() == 6 => name[5..]
            .parse::<i32>()
            .ok()
            .filter(|d| (0..=9).contains(d))
            .map(|d| 0x30 + d)
            .unwrap_or(0),
        _ if name.starts_with('F') && name.len() <= 3 => name[1..]
            .parse::<i32>()
            .ok()
            .filter(|f| (1..=24).contains(f))
            .map(|f| 0x70 + f - 1)
            .unwrap_or(0),
        _ => 0,
    }
}

pub fn chord_names_to_vks(names: &[String]) -> Vec<i32> {
    let mut out: Vec<i32> = names
        .iter()
        .map(|n| key_name_to_vk(n.trim()))
        .filter(|&v| v > 0)
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

pub fn csv_to_vks(csv: Option<&str>, fallback_to_default: bool) -> Vec<i32> {
    let names: Vec<String> = csv
        .unwrap_or("")
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let vks = chord_names_to_vks(&names);
    if vks.is_empty() && fallback_to_default {
        chord_names_to_vks(&default_chord())
    } else {
        vks
    }
}

pub fn default_chord_string() -> String {
    default_chord().join(",")
}

pub fn key_name_label(name: &str) -> String {
    match name.trim() {
        "ControlLeft" | "ControlRight" | "Control" | "Ctrl" => "Ctrl".into(),
        "AltLeft" | "AltRight" | "Alt" => "Alt".into(),
        "ShiftLeft" | "ShiftRight" | "Shift" => "Shift".into(),
        "MetaLeft" | "MetaRight" | "Meta" | "Win" | "Super" => "Win".into(),
        "Escape" => "Esc".into(),
        other if other.starts_with("Key") && other.len() == 4 => other[3..].to_uppercase(),
        other if other.starts_with("Digit") => other[5..].to_string(),
        other => other.to_string(),
    }
}

pub fn chord_display(csv: Option<&str>) -> String {
    let mut names: Vec<String> = csv
        .unwrap_or("")
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if names.is_empty() {
        names = default_chord();
    }
    let parts: Vec<String> = names.iter().map(|n| key_name_label(n)).collect();
    parts.join(" + ")
}

/// Display a shortcut that may be unset (for optional extra shortcuts).
pub fn optional_chord_display(csv: Option<&str>) -> String {
    match csv.map(str::trim) {
        Some(s) if !s.is_empty() => chord_display(Some(s)),
        _ => "Not set".into(),
    }
}

/// Replace the active main chord. An empty or invalid chord falls back to the
/// default so the hotkey can never end up permanently disabled.
#[cfg(test)]
pub fn update_chord_from_csv(csv: &str) {
    let vks = csv_to_vks(Some(csv), true);
    bindings().lock().main = vks;
}

/// Update every shortcut binding at once (main, paste-last, cancel).
pub fn update_bindings(config: &HotkeyConfig) {
    let main = csv_to_vks(config.main.as_deref(), true);
    let paste_last = csv_to_vks(config.paste_last.as_deref(), false);
    let cancel = csv_to_vks(config.cancel.as_deref(), false);
    let mut b = bindings().lock();
    b.main = main;
    b.paste_last = paste_last;
    b.cancel = cancel;
}

/// Currently active main chord key codes, sorted (for diagnostics and tests).
#[cfg(test)]
pub fn active_chord_vks() -> Vec<i32> {
    bindings().lock().main.clone()
}

/// Active (main, paste-last, cancel) key codes (tests / diagnostics).
#[cfg(test)]
pub fn active_bindings() -> (Vec<i32>, Vec<i32>, Vec<i32>) {
    let b = bindings().lock();
    (b.main.clone(), b.paste_last.clone(), b.cancel.clone())
}

static CAPTURE_PAUSED: AtomicBool = AtomicBool::new(false);

/// Temporarily ignore global shortcuts while the user is recording a new
/// shortcut in Settings (so pressing the old shortcut does not start dictation
/// or get swallowed).
pub fn set_capture_paused(paused: bool) {
    CAPTURE_PAUSED.store(paused, Ordering::SeqCst);
    #[cfg(target_os = "windows")]
    if paused {
        let mut state = MAIN_STATE.lock();
        state.down = false;
        state.pressed_at = None;
    }
}

fn send_action(tx: &SyncSender<HotkeyAction>, action: HotkeyAction) {
    let _ = tx.try_send(action);
}

#[cfg(target_os = "windows")]
fn all_down(keys: &[i32], vk: i32) -> bool {
    keys.iter()
        .all(|&k| k == vk || (unsafe { GetAsyncKeyState(k) } as u16 & 0x8000) != 0)
}

#[cfg(target_os = "windows")]
extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && !CAPTURE_PAUSED.load(Ordering::SeqCst) {
        let msg = wparam.0 as u32;
        let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
        if is_down || is_up {
            unsafe {
                let info = *(lparam.0 as *const KBDLLHOOKSTRUCT);
                let vk = info.vkCode as i32;
                if is_down {
                    // Escape cancels an active recording (and is swallowed only then).
                    let recording = RECORDING
                        .get()
                        .map(|f| f.load(Ordering::SeqCst))
                        .unwrap_or(false);
                    if vk == 0x1B && recording {
                        if let Some(tx) = TOGGLE_TX.get() {
                            send_action(tx, HotkeyAction::Cancel);
                        }
                        return LRESULT(1);
                    }
                    let b = bindings().lock();
                    let main_hit = !b.main.is_empty() && b.main.contains(&vk) && all_down(&b.main, vk);
                    let paste_hit =
                        !b.paste_last.is_empty() && b.paste_last.contains(&vk) && all_down(&b.paste_last, vk);
                    let cancel_hit =
                        !b.cancel.is_empty() && b.cancel.contains(&vk) && all_down(&b.cancel, vk);
                    drop(b);
                    if main_hit {
                        let mut state = MAIN_STATE.lock();
                        if !state.down {
                            let mut last = last_action().lock();
                            if last.0.elapsed() >= Duration::from_millis(350) {
                                last.0 = Instant::now();
                                state.down = true;
                                state.pressed_at = Some(Instant::now());
                                drop(last);
                                drop(state);
                                if let Some(tx) = TOGGLE_TX.get() {
                                    send_action(tx, HotkeyAction::MainDown);
                                }
                            }
                        }
                        return LRESULT(1);
                    }
                    if paste_hit {
                        let mut last = last_action().lock();
                        if last.1.elapsed() >= Duration::from_millis(350) {
                            last.1 = Instant::now();
                            drop(last);
                            if let Some(tx) = TOGGLE_TX.get() {
                                send_action(tx, HotkeyAction::PasteLast);
                            }
                        }
                        return LRESULT(1);
                    }
                    if cancel_hit {
                        let mut last = last_action().lock();
                        if last.2.elapsed() >= Duration::from_millis(350) {
                            last.2 = Instant::now();
                            drop(last);
                            if let Some(tx) = TOGGLE_TX.get() {
                                send_action(tx, HotkeyAction::Cancel);
                            }
                        }
                        return LRESULT(1);
                    }
                } else if is_up {
                    let b = bindings().lock();
                    let is_main_key = b.main.contains(&vk);
                    drop(b);
                    if is_main_key {
                        let mut state = MAIN_STATE.lock();
                        if state.down {
                            state.down = false;
                            let held_ms = state
                                .pressed_at
                                .take()
                                .map(|t| t.elapsed().as_millis() as u64)
                                .unwrap_or(0);
                            drop(state);
                            if let Some(tx) = TOGGLE_TX.get() {
                                send_action(tx, HotkeyAction::MainUp { held_ms });
                            }
                        }
                    }
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

#[cfg(target_os = "windows")]
struct MainState {
    down: bool,
    pressed_at: Option<Instant>,
}

#[cfg(target_os = "windows")]
static MAIN_STATE: Mutex<MainState> = Mutex::new(MainState {
    down: false,
    pressed_at: None,
});

#[cfg(target_os = "windows")]
pub fn install_hotkeys(
    config: HotkeyConfig,
    callback: HotkeyCallback,
    recording: Arc<AtomicBool>,
) {
    update_bindings(&config);
    let _ = RECORDING.set(recording);
    if CALLBACK.set(callback).is_err() {
        return;
    }
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let (tx, rx) = std::sync::mpsc::sync_channel::<HotkeyAction>(16);
    let _ = TOGGLE_TX.set(tx);
    let dispatched = CALLBACK.get().cloned();
    thread::Builder::new()
        .name("wwf-hotkey-dispatch".into())
        .spawn(move || {
            while let Ok(action) = rx.recv() {
                if let Some(cb) = &dispatched {
                    cb(action);
                }
            }
        })
        .ok();
    thread::Builder::new()
        .name("wwf-hotkey".into())
        .spawn(|| unsafe {
            let hook = match SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), None, 0) {
                Ok(h) => h,
                Err(e) => {
                    crate::paths::log_line(&format!("[hotkey] failed to install hook: {e}"));
                    return;
                }
            };
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                // low-level hook callback runs inside GetMessage dispatch
            }
            let _ = UnhookWindowsHookEx(hook);
        })
        .ok();
}

#[cfg(not(target_os = "windows"))]
pub fn install_hotkeys(
    config: HotkeyConfig,
    _callback: HotkeyCallback,
    _recording: Arc<AtomicBool>,
) {
    update_bindings(&config);
    crate::paths::log_line(
        "[hotkey] Global keyboard shortcuts are not available on this platform yet; use the microphone button.",
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_names_map_to_vk() {
        assert_eq!(key_name_to_vk("ControlLeft"), 0x11);
        assert_eq!(key_name_to_vk("AltLeft"), 0x12);
        assert_eq!(key_name_to_vk("KeyS"), 0x53);
        assert_eq!(key_name_to_vk("Digit5"), 0x35);
        assert_eq!(key_name_to_vk("F5"), 0x74);
        assert_eq!(key_name_to_vk("F24"), 0x87);
        assert_eq!(key_name_to_vk("F25"), 0);
        assert_eq!(key_name_to_vk("Key1"), 0);
        assert_eq!(key_name_to_vk("DigitX"), 0);
        assert_eq!(key_name_to_vk("Escape"), 0x1B);
        assert_eq!(key_name_to_vk("Nope"), 0);
    }

    #[test]
    fn default_chord_is_ctrl_alt_s() {
        let vks = chord_names_to_vks(&default_chord());
        assert_eq!(vks, vec![0x11, 0x12, 0x53]);
    }

    #[test]
    fn chord_update_dedups_and_resets_to_default() {
        let _guard = crate::paths::TEST_ENV_LOCK.lock();
        update_chord_from_csv("KeyA,KeyA,ShiftLeft");
        assert_eq!(active_chord_vks(), vec![0x10, 0x41]);
        update_chord_from_csv("");
        assert_eq!(active_chord_vks(), vec![0x11, 0x12, 0x53]);
        update_chord_from_csv("not-a-key");
        assert_eq!(active_chord_vks(), vec![0x11, 0x12, 0x53]);
        update_chord_from_csv("ControlLeft,AltLeft,KeyS");
        assert_eq!(chord_display(Some("")), "Ctrl + Alt + S");
        assert_eq!(chord_display(Some("ControlLeft,ShiftLeft,KeyA")), "Ctrl + Shift + A");
        assert_eq!(optional_chord_display(None), "Not set");
        assert_eq!(optional_chord_display(Some("ControlLeft,AltLeft,KeyV")), "Ctrl + Alt + V");
    }

    #[test]
    fn extra_bindings_update_independently() {
        let _guard = crate::paths::TEST_ENV_LOCK.lock();
        update_bindings(&HotkeyConfig {
            main: Some("ControlLeft,AltLeft,KeyS".into()),
            paste_last: Some("ControlLeft,AltLeft,KeyV".into()),
            cancel: Some("ControlLeft,AltLeft,KeyQ".into()),
        });
        let (main, paste_last, cancel) = active_bindings();
        assert_eq!(main, vec![0x11, 0x12, 0x53]);
        assert_eq!(paste_last, vec![0x11, 0x12, 0x56]);
        assert_eq!(cancel, vec![0x11, 0x12, 0x51]);
        update_bindings(&HotkeyConfig {
            main: None,
            paste_last: None,
            cancel: None,
        });
        let (main, paste_last, cancel) = active_bindings();
        assert_eq!(main, vec![0x11, 0x12, 0x53]);
        assert!(paste_last.is_empty());
        assert!(cancel.is_empty());
    }
}
