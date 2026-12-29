use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static MODELS_OVERRIDE: OnceLock<parking_lot::RwLock<Option<PathBuf>>> = OnceLock::new();

/// Serializes tests that mutate process-wide environment variables or the
/// models-folder override.
#[cfg(test)]
pub static TEST_ENV_LOCK: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

fn models_override() -> &'static parking_lot::RwLock<Option<PathBuf>> {
    MODELS_OVERRIDE.get_or_init(|| parking_lot::RwLock::new(None))
}

/// Rotate the log once it grows past this size so startup never has to read a
/// multi-megabyte file and the disk never fills up from logs.
const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;

#[cfg(target_os = "windows")]
fn platform_data_root() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("APPDATA"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("WinWhisperFlow")
}

#[cfg(target_os = "macos")]
fn platform_data_root() -> PathBuf {
    std::env::var_os("HOME")
        .map(|h| {
            PathBuf::from(h)
                .join("Library")
                .join("Application Support")
                .join("WinWhisperFlow")
        })
        .unwrap_or_else(|| std::env::temp_dir().join("WinWhisperFlow"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_data_root() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share")));
    base.map(|b| b.join("WinWhisperFlow"))
        .unwrap_or_else(|| std::env::temp_dir().join("WinWhisperFlow"))
}

#[cfg(not(any(target_os = "windows", unix)))]
fn platform_data_root() -> PathBuf {
    std::env::temp_dir().join("WinWhisperFlow")
}

pub fn app_data_root() -> PathBuf {
    if let Some(dir) = std::env::var_os("WINWHISPER_DATA_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    platform_data_root()
}

pub fn log_path() -> PathBuf {
    app_data_root().join("winwhisper.log")
}

pub fn settings_path() -> PathBuf {
    app_data_root().join("settings.json")
}

pub fn history_path() -> PathBuf {
    app_data_root().join("history.json")
}

pub fn recordings_dir() -> PathBuf {
    app_data_root().join("recordings")
}

pub fn custom_models_path() -> PathBuf {
    app_data_root().join("custom_models.json")
}

pub fn default_models_root() -> PathBuf {
    app_data_root().join("models")
}

pub fn models_root() -> PathBuf {
    if let Some(p) = models_override().read().clone() {
        return p;
    }
    default_models_root()
}

pub fn set_models_root(custom: Option<&str>) {
    let value = custom
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    *models_override().write() = value;
}

pub fn asset_dir(name: &str) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(name));
            if let Some(parent) = dir.parent() {
                candidates.push(parent.join(name));
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join(name));
    }
    // Always return an absolute path so callers that change the working
    // directory or pass the path to another process still find the file.
    candidates.into_iter().find(|p| p.exists()).map(|p| {
        std::fs::canonicalize(&p).unwrap_or(p)
    })
}

fn rotate_log_if_needed(path: &Path) {
    let Ok(meta) = fs::metadata(path) else {
        return;
    };
    if meta.len() < MAX_LOG_BYTES {
        return;
    }
    let backup = path.with_extension("log.old");
    let _ = fs::remove_file(&backup);
    let _ = fs::rename(path, &backup);
}

pub fn log_line(message: &str) {
    let _ = fs::create_dir_all(app_data_root());
    let path = log_path();
    rotate_log_if_needed(&path);
    if let Ok(mut f) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        let _ = writeln!(f, "[{ts}] {message}");
    }
}

pub fn dir_size(path: &Path) -> u64 {
    let mut total = 0u64;
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                total = total.saturating_add(dir_size(&p));
            } else if let Ok(meta) = entry.metadata() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes == 0 {
        return "0 B".into();
    }
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut idx = 0;
    while value >= 1024.0 && idx < units.len() - 1 {
        value /= 1024.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{}{}", bytes, units[idx])
    } else {
        format!("{:.1} {}", value, units[idx])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_byte_sizes() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(512), "512B");
        assert_eq!(format_bytes(1024), "1.0 KB");
        assert_eq!(format_bytes(1024 * 1024), "1.0 MB");
        assert_eq!(format_bytes(3 * 1024 * 1024 * 1024), "3.0 GB");
    }

    #[test]
    fn data_dir_env_override_and_log_rotation() {
        let _guard = TEST_ENV_LOCK.lock();
        let dir = std::env::temp_dir().join(format!("wwf-paths-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        std::env::set_var("WINWHISPER_DATA_DIR", &dir);
        assert_eq!(app_data_root(), dir);
        let log = log_path();
        fs::write(&log, vec![b'x'; MAX_LOG_BYTES as usize + 10]).unwrap();
        log_line("after rotation");
        assert!(!log.exists() || fs::metadata(&log).unwrap().len() < 4096);
        let old = log.with_extension("log.old");
        assert!(old.exists(), "old log should be kept for diagnostics");
        assert!(fs::read_to_string(&log).unwrap().contains("after rotation"));
        std::env::remove_var("WINWHISPER_DATA_DIR");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_model_dir_override_is_ignored() {
        let _guard = TEST_ENV_LOCK.lock();
        set_models_root(Some("   "));
        assert_eq!(models_root(), default_models_root());
        set_models_root(None);
    }
}
