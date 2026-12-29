use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

static ENABLED: AtomicBool = AtomicBool::new(true);
static SEQ: AtomicU64 = AtomicU64::new(0);

pub fn set_enabled(enabled: bool) {
    ENABLED.store(enabled, Ordering::SeqCst);
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::SeqCst)
}

pub fn play(name: &str) {
    if !enabled() {
        return;
    }
    let Some(path) = crate::paths::asset_dir(&format!("Sfx/{name}.mp3")) else {
        return;
    };
    let id = SEQ.fetch_add(1, Ordering::Relaxed);
    let _ = std::thread::Builder::new()
        .name("wwf-sfx".into())
        .spawn(move || {
            play_file(&path, id);
        });
}

#[cfg(target_os = "windows")]
fn play_file(path: &std::path::Path, id: u64) {
    unsafe {
        play_mp3(path, id);
    }
}

#[cfg(target_os = "macos")]
fn play_file(path: &std::path::Path, _id: u64) {
    let _ = std::process::Command::new("afplay")
        .arg(path)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

#[cfg(all(unix, not(target_os = "macos")))]
fn play_file(path: &std::path::Path, _id: u64) {
    let players: &[(&str, &[&str])] = &[
        ("mpg123", &["-q"]),
        ("paplay", &[]),
        ("ffplay", &["-nodisp", "-autoexit", "-loglevel", "quiet"]),
    ];
    for (program, args) in players {
        if std::process::Command::new(program)
            .args(*args)
            .arg(path)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            return;
        }
    }
}

#[cfg(not(any(target_os = "windows", unix)))]
fn play_file(_path: &std::path::Path, _id: u64) {}

#[cfg(target_os = "windows")]
unsafe fn send(cmd: &str) {
    let wide: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
    let _ = mci_send(wide.as_ptr(), std::ptr::null_mut(), 0, std::ptr::null_mut());
}

#[cfg(target_os = "windows")]
unsafe fn play_mp3(path: &std::path::Path, id: u64) {
    let alias = format!("wwfsfx{id}");
    let s = path.to_string_lossy();
    send(&format!("open \"{s}\" type mpegvideo alias {alias}"));
    send(&format!("play {alias} from 0"));
    std::thread::sleep(std::time::Duration::from_millis(2500));
    send(&format!("close {alias}"));
}

#[cfg(target_os = "windows")]
#[link(name = "winmm")]
extern "system" {
    #[link_name = "mciSendStringW"]
    fn mci_send(
        cmd: *const u16,
        ret: *mut u16,
        ret_len: u32,
        callback: *mut core::ffi::c_void,
    ) -> u32;
}

pub fn record_start() {
    play("Start");
}

pub fn record_stop() {
    play("Done");
}

pub fn transcription_done() {
    play("Done");
}

pub fn model_ready() {
    play("Notification");
}

pub fn error() {
    play("Error");
}
