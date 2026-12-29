#[cfg(not(target_os = "windows"))]
use std::io::Write;
use std::process::Command;
#[cfg(not(target_os = "windows"))]
use std::process::Stdio;

#[cfg(target_os = "windows")]
use std::ffi::c_void;
#[cfg(target_os = "windows")]
use windows::core::PCWSTR;
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{GlobalFree, HANDLE};
#[cfg(target_os = "windows")]
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Input::KeyboardAndMouse::{
    keybd_event, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VK_CONTROL, VK_V,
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
pub fn copy_to_clipboard(text: &str) {
    unsafe {
        let mut attempts = 0;
        while OpenClipboard(None).is_err() {
            attempts += 1;
            if attempts > 10 {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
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

/// Copy `text` and paste it into the target window. Returns `true` only when
/// the paste shortcut was actually sent to the intended window; the text is
/// always left on the clipboard either way.
#[cfg(target_os = "windows")]
pub fn paste_text(text: &str, target_hwnd: isize) -> bool {
    copy_to_clipboard(text);
    if target_hwnd == 0 || belongs_to_current_process(target_hwnd) {
        return false;
    }
    unsafe {
        let hwnd = windows::Win32::Foundation::HWND(target_hwnd as *mut c_void);
        let _ = SetForegroundWindow(hwnd);
    }
    std::thread::sleep(std::time::Duration::from_millis(80));
    // If focus moved elsewhere while transcribing, never type into the wrong app.
    if get_foreground_window() != target_hwnd {
        return false;
    }
    unsafe {
        let down = KEYBD_EVENT_FLAGS(0);
        let up = KEYEVENTF_KEYUP;
        keybd_event(VK_CONTROL.0 as u8, 0, down, 0);
        keybd_event(VK_V.0 as u8, 0, down, 0);
        keybd_event(VK_V.0 as u8, 0, up, 0);
        keybd_event(VK_CONTROL.0 as u8, 0, up, 0);
    }
    true
}

#[cfg(target_os = "macos")]
pub fn paste_text(text: &str, _target_hwnd: isize) -> bool {
    copy_to_clipboard(text);
    Command::new("osascript")
        .args([
            "-e",
            "tell application \"System Events\" to keystroke \"v\" using command down",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn paste_text(text: &str, _target_hwnd: isize) -> bool {
    copy_to_clipboard(text);
    let attempts: &[(&str, &[&str])] = &[
        ("wtype", &["-M", "ctrl", "v", "-m", "ctrl"]),
        ("xdotool", &["key", "--clearmodifiers", "ctrl+v"]),
    ];
    for (program, args) in attempts {
        if Command::new(program)
            .args(*args)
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
