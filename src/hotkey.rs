use parking_lot::Mutex;
use std::collections::HashSet;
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
    WH_KEYBOARD_LL, WM_KEYDOWN, WM_SYSKEYDOWN,
};

static CHORD: OnceLock<Mutex<HashSet<i32>>> = OnceLock::new();
static CALLBACK: OnceLock<Arc<dyn Fn() + Send + Sync>> = OnceLock::new();
static LAST_TOGGLE: OnceLock<Mutex<Instant>> = OnceLock::new();
static STARTED: AtomicBool = AtomicBool::new(false);
/// Low-level keyboard hooks must return in a few milliseconds or Windows
/// removes them. The hook only pushes into this queue; a worker thread runs
/// the (blocking) callback.
static TOGGLE_TX: OnceLock<SyncSender<()>> = OnceLock::new();

fn chord() -> &'static Mutex<HashSet<i32>> {
    CHORD.get_or_init(|| Mutex::new(default_chord_vks()))
}

fn last_toggle() -> &'static Mutex<Instant> {
    LAST_TOGGLE.get_or_init(|| {
        Mutex::new(
            Instant::now()
                .checked_sub(Duration::from_secs(10))
                .unwrap_or_else(Instant::now),
        )
    })
}

pub fn default_chord() -> Vec<String> {
    vec!["ControlLeft".into(), "AltLeft".into(), "KeyS".into()]
}

fn default_chord_vks() -> HashSet<i32> {
    chord_names_to_vks(&default_chord()).into_iter().collect()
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

pub fn default_chord_string() -> String {
    default_chord().join(",")
}

pub fn key_name_label(name: &str) -> String {
    match name.trim() {
        "ControlLeft" | "ControlRight" | "Control" | "Ctrl" => "Ctrl".into(),
        "AltLeft" | "AltRight" | "Alt" => "Alt".into(),
        "ShiftLeft" | "ShiftRight" | "Shift" => "Shift".into(),
        "MetaLeft" | "MetaRight" | "Meta" | "Win" | "Super" => "Win".into(),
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

/// Replace the active chord. An empty or invalid chord falls back to the
/// default so the hotkey can never end up permanently disabled.
pub fn update_chord_from_csv(csv: &str) {
    let names: Vec<String> = csv
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let vks = chord_names_to_vks(&names);
    if vks.is_empty() {
        *chord().lock() = default_chord_vks();
        return;
    }
    *chord().lock() = vks.into_iter().collect();
}

pub fn update_chord_names(names: &[String]) {
    let vks = chord_names_to_vks(names);
    if vks.is_empty() {
        *chord().lock() = default_chord_vks();
        return;
    }
    *chord().lock() = vks.into_iter().collect();
}

/// Currently active chord key codes, sorted (for diagnostics and tests).
pub fn active_chord_vks() -> Vec<i32> {
    let mut vks: Vec<i32> = chord().lock().iter().copied().collect();
    vks.sort_unstable();
    vks
}

#[cfg(target_os = "windows")]
extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && (wparam.0 as u32 == WM_KEYDOWN || wparam.0 as u32 == WM_SYSKEYDOWN) {
        unsafe {
            let info = *(lparam.0 as *const KBDLLHOOKSTRUCT);
            let vk = info.vkCode as i32;
            let all_down = {
                let keys = chord().lock();
                if keys.is_empty() || !keys.contains(&vk) {
                    false
                } else {
                    keys.iter()
                        .all(|&k| k == vk || (GetAsyncKeyState(k) as u16 & 0x8000) != 0)
                }
            };
            if all_down {
                let mut last = last_toggle().lock();
                if last.elapsed() >= Duration::from_millis(350) {
                    *last = Instant::now();
                    drop(last);
                    if let Some(tx) = TOGGLE_TX.get() {
                        let _ = tx.try_send(());
                    }
                    return LRESULT(1);
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

#[cfg(target_os = "windows")]
pub fn install_hotkey(csv: Option<&str>, callback: Arc<dyn Fn() + Send + Sync>) {
    update_chord_from_csv(csv.unwrap_or(""));
    if CALLBACK.set(callback).is_err() {
        return;
    }
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let (tx, rx) = std::sync::mpsc::sync_channel::<()>(8);
    let _ = TOGGLE_TX.set(tx);
    let dispatched = CALLBACK.get().cloned();
    thread::Builder::new()
        .name("wwf-hotkey-dispatch".into())
        .spawn(move || {
            while rx.recv().is_ok() {
                if let Some(cb) = &dispatched {
                    cb();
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
pub fn install_hotkey(csv: Option<&str>, _callback: Arc<dyn Fn() + Send + Sync>) {
    update_chord_from_csv(csv.unwrap_or(""));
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
        assert_eq!(
            *chord().lock(),
            [0x10, 0x41].into_iter().collect::<HashSet<i32>>()
        );
        update_chord_from_csv("");
        assert_eq!(*chord().lock(), default_chord_vks());
        update_chord_from_csv("not-a-key");
        assert_eq!(*chord().lock(), default_chord_vks());
        update_chord_from_csv("ControlLeft,AltLeft,KeyS");
        assert_eq!(chord_display(Some("")), "Ctrl + Alt + S");
        assert_eq!(chord_display(Some("ControlLeft,ShiftLeft,KeyA")), "Ctrl + Shift + A");
    }
}
