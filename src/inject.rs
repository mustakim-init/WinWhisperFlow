#[cfg(not(target_os = "windows"))]
use std::io::Write;
use std::process::Command;
#[cfg(not(target_os = "windows"))]
use std::process::Stdio;
use std::time::Duration;

#[cfg(target_os = "windows")]
use std::ffi::c_void;
#[cfg(target_os = "windows")]
use windows::core::PCWSTR;
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{GlobalFree, HGLOBAL, HANDLE};
#[cfg(target_os = "windows")]
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Input::KeyboardAndMouse::{
    keybd_event, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VK_CONTROL, VK_INSERT, VK_RETURN, VK_SHIFT, VK_V,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow,
};

#[cfg(target_os = "windows")]
const CF_UNICODETEXT: u32 = 13;

#[cfg(target_os = "windows")]
fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(target_os = "windows")]
fn open_clipboard_retry() -> bool {
    unsafe {
        let mut attempts = 0;
        while OpenClipboard(None).is_err() {
            attempts += 1;
            if attempts > 10 {
                return false;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        true
    }
}

#[cfg(target_os = "windows")]
pub fn copy_to_clipboard(text: &str) {
    if cfg!(test) {
        // Never clobber the developer's real clipboard from unit tests.
        let _ = text;
        return;
    }
    if !open_clipboard_retry() {
        return;
    }
    unsafe {
        let wide = to_wide(text);
        let bytes = wide.len() * 2;
        let handle = match GlobalAlloc(GMEM_MOVEABLE, bytes) {
            Ok(h) => h,
            Err(_) => {
                let _ = CloseClipboard();
                return;
            }
        };
        let ptr = GlobalLock(handle);
        if ptr.is_null() {
            let _ = GlobalFree(Some(handle));
            let _ = CloseClipboard();
            return;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, ptr as *mut u8, bytes);
        let _ = GlobalUnlock(handle);
        // Only clear the old clipboard once the new data is ready, so a failed
        // allocation never wipes what the user had copied.
        let _ = EmptyClipboard();
        if SetClipboardData(CF_UNICODETEXT, Some(HANDLE(handle.0 as *mut c_void))).is_err() {
            // Ownership was not transferred, so the memory must be released.
            let _ = GlobalFree(Some(handle));
        }
        let _ = CloseClipboard();
    }
}

#[cfg(not(target_os = "windows"))]
pub fn copy_to_clipboard(text: &str) {
    if cfg!(test) {
        let _ = text;
        return;
    }
    let candidates: &[(&str, &[&str])] = if cfg!(target_os = "macos") {
        &[("pbcopy", &[])]
    } else {
        &[
            ("wl-copy", &[]),
            ("xclip", &["-selection", "clipboard"]),
            ("xsel", &["--clipboard", "--input"]),
        ]
    };
    for (program, args) in candidates {
        let Ok(mut child) = Command::new(program)
            .args(*args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            continue;
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        if child.wait().map(|s| s.success()).unwrap_or(false) {
            return;
        }
    }
}

/// Read plain text currently on the clipboard (used by "restore clipboard").
#[cfg(target_os = "windows")]
pub fn read_clipboard_text() -> Option<String> {
    if !open_clipboard_retry() {
        return None;
    }
    let result = unsafe {
        match GetClipboardData(CF_UNICODETEXT) {
            Ok(h) if !h.0.is_null() => {
                let hglobal = HGLOBAL(h.0);
                let ptr = GlobalLock(hglobal);
                if ptr.is_null() {
                    None
                } else {
                    let wide_ptr = ptr as *const u16;
                    let mut len = 0usize;
                    // Cap at 16M chars to be defensive against bad clipboard data.
                    while len < 16_777_216 && *wide_ptr.add(len) != 0 {
                        len += 1;
                    }
                    let slice = std::slice::from_raw_parts(wide_ptr, len);
                    let text = String::from_utf16_lossy(slice);
                    let _ = GlobalUnlock(hglobal);
                    Some(text)
                }
            }
            _ => None,
        }
    };
    unsafe {
        let _ = CloseClipboard();
    }
    result
}

#[cfg(target_os = "macos")]
pub fn read_clipboard_text() -> Option<String> {
    let out = Command::new("pbpaste").output().ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn read_clipboard_text() -> Option<String> {
    let candidates: &[(&str, &[&str])] = &[
        ("wl-paste", &["--no-newline"]),
        ("xclip", &["-selection", "clipboard", "-o"]),
        ("xsel", &["--clipboard", "--output"]),
    ];
    for (program, args) in candidates {
        if let Ok(out) = Command::new(program)
            .args(*args)
            .stderr(Stdio::null())
            .output()
        {
            if out.status.success() {
                if let Ok(s) = String::from_utf8(out.stdout) {
                    return Some(s);
                }
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
pub fn get_foreground_window() -> isize {
    unsafe {
        let hwnd = GetForegroundWindow();
        hwnd.0 as isize
    }
}

#[cfg(not(target_os = "windows"))]
pub fn get_foreground_window() -> isize {
    0
}

#[cfg(target_os = "windows")]
pub fn belongs_to_current_process(hwnd: isize) -> bool {
    if hwnd == 0 {
        return true;
    }
    unsafe {
        let mut pid = 0u32;
        let hwnd = windows::Win32::Foundation::HWND(hwnd as *mut c_void);
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        pid == std::process::id()
    }
}

#[cfg(not(target_os = "windows"))]
pub fn belongs_to_current_process(hwnd: isize) -> bool {
    hwnd == 0
}

#[cfg(target_os = "windows")]
fn send_combo(modifier_vk: u16, key_vk: u16) {
    unsafe {
        let down = KEYBD_EVENT_FLAGS(0);
        let up = KEYEVENTF_KEYUP;
        if modifier_vk != 0 {
            keybd_event(modifier_vk as u8, 0, down, 0);
        }
        keybd_event(key_vk as u8, 0, down, 0);
        keybd_event(key_vk as u8, 0, up, 0);
        if modifier_vk != 0 {
            keybd_event(modifier_vk as u8, 0, up, 0);
        }
    }
}

#[cfg(target_os = "windows")]
fn send_paste_shortcut(method: &str) {
    if method == "shift_insert" {
        send_combo(VK_SHIFT.0, VK_INSERT.0);
    } else {
        send_combo(VK_CONTROL.0, VK_V.0);
    }
}

#[cfg(target_os = "windows")]
fn send_submit_shortcut(key: &str) {
    if key == "ctrl_enter" {
        send_combo(VK_CONTROL.0, VK_RETURN.0);
    } else {
        send_combo(0, VK_RETURN.0);
    }
}

#[cfg(target_os = "macos")]
fn send_paste_shortcut(method: &str) -> bool {
    let script = if method == "shift_insert" {
        "tell application \"System Events\" to key code 114 using {shift down, command down}"
    } else {
        "tell application \"System Events\" to keystroke \"v\" using command down"
    };
    Command::new("osascript")
        .args(["-e", script])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn send_paste_shortcut(method: &str) -> bool {
    let attempts: Vec<(&str, Vec<&str>)> = if method == "shift_insert" {
        vec![
            ("wtype", vec!["-M", "shift", "-k", "insert", "-m", "shift"]),
            ("xdotool", vec!["key", "--clearmodifiers", "shift+Insert"]),
        ]
    } else {
        vec![
            ("wtype", vec!["-M", "ctrl", "v", "-m", "ctrl"]),
            ("xdotool", vec!["key", "--clearmodifiers", "ctrl+v"]),
        ]
    };
    for (program, args) in attempts {
        if Command::new(program)
            .args(&args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            return true;
        }
    }
    false
}

#[cfg(target_os = "macos")]
fn send_submit_shortcut(key: &str) -> bool {
    let script = if key == "ctrl_enter" {
        "tell application \"System Events\" to keystroke return using control down"
    } else {
        "tell application \"System Events\" to key code 36"
    };
    Command::new("osascript")
        .args(["-e", script])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn send_submit_shortcut(key: &str) -> bool {
    let attempts: Vec<(&str, Vec<&str>)> = if key == "ctrl_enter" {
        vec![
            ("wtype", vec!["-M", "ctrl", "-k", "return", "-m", "ctrl"]),
            ("xdotool", vec!["key", "--clearmodifiers", "ctrl+Return"]),
        ]
    } else {
        vec![
            ("wtype", vec!["-k", "return"]),
            ("xdotool", vec!["key", "--clearmodifiers", "Return"]),
        ]
    };
    for (program, args) in attempts {
        if Command::new(program)
            .args(&args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            return true;
        }
    }
    false
}

/// Copy `text` and paste it into the target window with the chosen method.
/// Returns `true` only when the paste shortcut was actually sent to the
/// intended window.
///
/// - `method`: `"ctrl_v"` or `"shift_insert"`.
/// - `restore_clipboard`: put the previous clipboard text back afterwards.
/// - `delay_ms`: pause after focusing the window before pasting.
/// - `submit`: when `Some("enter")` or `Some("ctrl_enter")`, press that key
///   after the paste (auto-submit). Only runs if the paste was sent.
pub fn paste_text(
    text: &str,
    target_hwnd: isize,
    method: &str,
    restore_clipboard: bool,
    delay_ms: u64,
    submit: Option<&str>,
) -> bool {
    let previous = if restore_clipboard {
        read_clipboard_text()
    } else {
        None
    };
    copy_to_clipboard(text);
    let delay = delay_ms.clamp(10, 2000);

    #[cfg(target_os = "windows")]
    {
        if target_hwnd == 0 || belongs_to_current_process(target_hwnd) {
            return false;
        }
        unsafe {
            let hwnd = windows::Win32::Foundation::HWND(target_hwnd as *mut c_void);
            let _ = SetForegroundWindow(hwnd);
        }
        std::thread::sleep(Duration::from_millis(delay));
        // If focus moved elsewhere while transcribing, never type into the wrong app.
        if get_foreground_window() != target_hwnd {
            return false;
        }
        send_paste_shortcut(method);
        // Give the target app time to read the clipboard before restoring it.
        std::thread::sleep(Duration::from_millis(if restore_clipboard { 180 } else { 120 }));
        if let Some(key) = submit {
            send_submit_shortcut(key);
        }
        if let Some(prev) = previous {
            std::thread::sleep(Duration::from_millis(80));
            copy_to_clipboard(&prev);
        }
        true
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = target_hwnd;
        let _ = delay;
        std::thread::sleep(Duration::from_millis(30));
        let ok = send_paste_shortcut(method);
        std::thread::sleep(Duration::from_millis(150));
        if ok {
            if let Some(key) = submit {
                std::thread::sleep(Duration::from_millis(100));
                send_submit_shortcut(key);
            }
            if let Some(prev) = previous {
                std::thread::sleep(Duration::from_millis(80));
                copy_to_clipboard(&prev);
            }
        }
        ok
    }
}

/// Open a local file with its default application (used to play saved recordings).
pub fn play_file(path: &str) {
    open_url(path);
}

#[cfg(target_os = "windows")]
pub fn open_url(url: &str) {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    unsafe {
        let verb = to_wide("open");
        let file = to_wide(url);
        ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

#[cfg(target_os = "macos")]
pub fn open_url(url: &str) {
    let _ = Command::new("open").arg(url).spawn();
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn open_url(url: &str) {
    let _ = Command::new("xdg-open").arg(url).spawn();
}

#[cfg(target_os = "windows")]
pub fn open_folder(path: &str) {
    let p = std::path::Path::new(path);
    if p.is_file() {
        let _ = Command::new("explorer.exe")
            .arg(format!("/select,\"{}\"", path))
            .spawn();
    } else {
        let _ = Command::new("explorer.exe").arg(path).spawn();
    }
}

#[cfg(target_os = "macos")]
pub fn open_folder(path: &str) {
    let p = std::path::Path::new(path);
    if p.is_file() {
        let _ = Command::new("open").args(["-R", path]).spawn();
    } else {
        let _ = Command::new("open").arg(path).spawn();
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn open_folder(path: &str) {
    let p = std::path::Path::new(path);
    let target = if p.is_file() {
        p.parent().unwrap_or(p)
    } else {
        p
    };
    let _ = Command::new("xdg-open").arg(target).spawn();
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "windows")]
    #[test]
    fn wide_string_is_nul_terminated() {
        let w = super::to_wide("hi");
        assert_eq!(w, vec![b'h' as u16, b'i' as u16, 0]);
    }
}
