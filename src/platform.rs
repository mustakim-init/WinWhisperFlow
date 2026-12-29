//! Small OS-specific helpers. Everything here has a Windows implementation and
//! a portable fallback so the rest of the app can stay platform-agnostic.

use std::process::Command;

/// Build a `Command` that never flashes a console window on Windows.
pub fn hidden_command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd
}

#[cfg(target_os = "windows")]
pub fn set_start_on_boot(enabled: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("Could not find the app path: {e}"))?;
    let key = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    if enabled {
        let value = format!("\"{}\"", exe.display());
        let status = hidden_command("reg.exe")
            .args([
                "add",
                key,
                "/v",
                "WinWhisperFlow",
                "/t",
                "REG_SZ",
                "/d",
                &value,
                "/f",
            ])
            .status()
            .map_err(|e| format!("Could not update startup settings: {e}"))?;
        if !status.success() {
            return Err("Could not enable start with Windows.".into());
        }
    } else {
        // Deleting a value that is already missing is fine.
        let _ = hidden_command("reg.exe")
            .args(["delete", key, "/v", "WinWhisperFlow", "/f"])
            .status();
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn set_start_on_boot(enabled: bool) -> Result<(), String> {
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| "Could not find your home folder.".to_string())?;
    let dir = home.join("Library").join("LaunchAgents");
    let plist = dir.join("com.winwhisperflow.app.plist");
    if !enabled {
        if plist.exists() {
            std::fs::remove_file(&plist).map_err(|e| format!("Could not update startup settings: {e}"))?;
        }
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| format!("Could not find the app path: {e}"))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not update startup settings: {e}"))?;
    let exe_xml = exe
        .to_string_lossy()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let body = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\">\n<dict>\n\
  <key>Label</key><string>com.winwhisperflow.app</string>\n\
  <key>ProgramArguments</key>\n  <array>\n    <string>{exe_xml}</string>\n    <string>--minimized</string>\n  </array>\n\
  <key>RunAtLoad</key><true/>\n\
</dict>\n</plist>\n"
    );
    std::fs::write(&plist, body).map_err(|e| format!("Could not update startup settings: {e}"))
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn set_start_on_boot(enabled: bool) -> Result<(), String> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))
        .ok_or_else(|| "Could not find your config folder.".to_string())?;
    let dir = config.join("autostart");
    let desktop = dir.join("winwhisperflow.desktop");
    if !enabled {
        if desktop.exists() {
            std::fs::remove_file(&desktop).map_err(|e| format!("Could not update startup settings: {e}"))?;
        }
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| format!("Could not find the app path: {e}"))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not update startup settings: {e}"))?;
    let quoted = exe
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('$', "\\$")
        .replace('`', "\\`");
    let body = format!(
        "[Desktop Entry]\nType=Application\nName=WinWhisperFlow\nExec=\"{quoted}\" --minimized\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
    );
    std::fs::write(&desktop, body).map_err(|e| format!("Could not update startup settings: {e}"))
}

#[cfg(not(any(target_os = "windows", unix)))]
pub fn set_start_on_boot(_enabled: bool) -> Result<(), String> {
    Err("Start on boot is not supported on this platform.".into())
}

#[cfg(target_os = "windows")]
pub fn acquire_single_instance() -> bool {
    use std::sync::OnceLock;
    static HANDLE: OnceLock<usize> = OnceLock::new();
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(
            lp_mutex_attributes: *mut core::ffi::c_void,
            initial_owner: i32,
            name: *const u16,
        ) -> *mut core::ffi::c_void;
        fn GetLastError() -> u32;
        fn CloseHandle(handle: *mut core::ffi::c_void) -> i32;
    }
    const ERROR_ALREADY_EXISTS: u32 = 183;
    let name: Vec<u16> = "Local\\WinWhisperFlow-SingleInstance\0".encode_utf16().collect();
    unsafe {
        let handle = CreateMutexW(std::ptr::null_mut(), 0, name.as_ptr());
        let already = GetLastError() == ERROR_ALREADY_EXISTS;
        if handle.is_null() {
            return !already;
        }
        if already {
            let _ = CloseHandle(handle);
            false
        } else {
            let _ = HANDLE.set(handle as usize);
            true
        }
    }
}

#[cfg(unix)]
fn unix_lock_path() -> std::path::PathBuf {
    std::env::temp_dir().join("winwhisperflow.lock")
}

#[cfg(unix)]
fn unix_lock_owner_alive(path: &std::path::Path) -> bool {
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };
    let Ok(pid) = text.trim().parse::<u32>() else {
        return false;
    };
    if pid == std::process::id() {
        return false;
    }
    Command::new("kill")
        .arg("-0")
        .arg(pid.to_string())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(unix)]
pub fn acquire_single_instance() -> bool {
    use std::io::Write;
    use std::sync::OnceLock;
    static LOCK: OnceLock<std::fs::File> = OnceLock::new();
    let path = unix_lock_path();
    for _ in 0..2 {
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                let _ = writeln!(file, "{}", std::process::id());
                let _ = LOCK.set(file);
                return true;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if unix_lock_owner_alive(&path) {
                    return false;
                }
                let _ = std::fs::remove_file(&path);
            }
            Err(_) => return true,
        }
    }
    false
}

#[cfg(not(any(target_os = "windows", unix)))]
pub fn acquire_single_instance() -> bool {
    true
}

pub fn signal_existing_instance() {
    #[cfg(target_os = "windows")]
    crate::tray::signal_show();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_command_runs() {
        let status = hidden_command("cmd")
            .args(["/C", "exit 0"])
            .status();
        if cfg!(target_os = "windows") {
            assert!(status.unwrap().success());
        }
    }
}
