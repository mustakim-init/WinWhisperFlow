use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::paths;

#[derive(Clone, Copy, Debug)]
pub struct CatalogModel {
    pub id: &'static str,
    pub name: &'static str,
    pub note: &'static str,
    pub file: &'static str,
    pub repo: &'static str,
    pub rev: &'static str,
    pub size: u64,
    pub sha256: &'static str,
    /// Model family, as understood by the speech engine: "whisper",
    /// "parakeet", "moonshine", "sensevoice", "canary".
    pub family: &'static str,
}

pub const FAMILY_WHISPER: &str = "whisper";

const MB: u64 = 1024 * 1024;

/// Whisper speech models in the GGUF format used by the native speech engine.
/// Files come from the public handy-computer Hugging Face repositories.
pub static CATALOG: &[CatalogModel] = &[
    CatalogModel {
        id: "tiny",
        name: "Whisper Tiny",
        note: "Fastest. Good for quick notes and slow PCs.",
        file: "whisper-tiny-Q8_0.gguf",
        repo: "handy-computer/whisper-tiny-gguf",
        rev: "6687f30c99641ee265df421e582354adbc8848fc",
        size: 45_981_088,
        sha256: "325b9c7997cd1eff81ef709d55766565e71be696130cc3a3d444713798706834",
        family: FAMILY_WHISPER,
    },
    CatalogModel {
        id: "base",
        name: "Whisper Base",
        note: "Fast, light, and accurate enough for everyday English.",
        file: "whisper-base-Q8_0.gguf",
        repo: "handy-computer/whisper-base-gguf",
        rev: "e0f69524f648720eca44c024d1d0dbb7027d1fa0",
        size: 84_962_880,
        sha256: "81c069428bc8a24551a8169cf31cf09bcfd9d4cf50389ae281323c9aa9648c81",
        family: FAMILY_WHISPER,
    },
    CatalogModel {
        id: "small",
        name: "Whisper Small",
        note: "Best all-round choice. More accurate, a little slower.",
        file: "whisper-small-Q8_0.gguf",
        repo: "handy-computer/whisper-small-gguf",
        rev: "c0214bd34be9296695486f838e0142f900803159",
        size: 269_751_136,
        sha256: "9b9c8811bbcc82a7766f0fb0925614bdacb0923b2cc630daeac17108b655b860",
        family: FAMILY_WHISPER,
    },
    CatalogModel {
        id: "medium",
        name: "Whisper Medium",
        note: "High accuracy for many languages. Needs a fast CPU.",
        file: "whisper-medium-Q8_0.gguf",
        repo: "handy-computer/whisper-medium-gguf",
        rev: "ec78f06fded51aa82cde751678b78f76f78c8b7f",
        size: 831_538_144,
        sha256: "09e6a65e7de377aa5b10bae24608bc6f8ca2ed04b3993ef10d4a02bcd9a82adf",
        family: FAMILY_WHISPER,
    },
    CatalogModel {
        id: "large-v3-turbo",
        name: "Whisper Turbo",
        note: "Very accurate and quick for its size. Needs a fast CPU.",
        file: "whisper-large-v3-turbo-Q8_0.gguf",
        repo: "handy-computer/whisper-large-v3-turbo-gguf",
        rev: "18ada752005f5fddef499256f9a458d0b37a203a",
        size: 886_381_728,
        sha256: "257aa7ec9121c22c167d5e2c49e3e76b4ba0e6e27ebc13074eba0a80f8190220",
        family: FAMILY_WHISPER,
    },
    CatalogModel {
        id: "large-v3",
        name: "Whisper Large V3",
        note: "Maximum accuracy. Best on a fast multi-core CPU.",
        file: "whisper-large-v3-Q8_0.gguf",
        repo: "handy-computer/whisper-large-v3-gguf",
        rev: "e3e29bee6389c7da4a141406f07bb80ddac5337c",
        size: 1_668_741_440,
        sha256: "2fa1a5f179f8a511a53e2108db270aa4af3ce08cd976af4180e2854666bb4ba3",
        family: FAMILY_WHISPER,
    },
    // Other model families from the same handy-computer catalog that Handy uses.
    // All run through the same native speech engine, which picks the family
    // from the file itself; none of these need the Whisper-only options.
    CatalogModel {
        id: "parakeet-110m",
        name: "Parakeet TDT-CTC 110M",
        note: "Tiny English model. Almost instant, even on a slow CPU.",
        file: "parakeet-tdt_ctc-110m-Q8_0.gguf",
        repo: "handy-computer/parakeet-tdt_ctc-110m-gguf",
        rev: "9d66d34f9e1594075c5dd72c90c0f4c321b29f21",
        size: 135_373_280,
        sha256: "7dd44c74a331d788a4e5f8b16913b3feb29ced22cf5613aad0e0f6cd30516296",
        family: "parakeet",
    },
    CatalogModel {
        id: "parakeet-v3",
        name: "Parakeet TDT 0.6B v3",
        note: "Fast and accurate in 25 languages. A strong all-round pick.",
        file: "parakeet-tdt-0.6b-v3-Q8_0.gguf",
        repo: "handy-computer/parakeet-tdt-0.6b-v3-gguf",
        rev: "85ac09ea12fc4b1112fa76810059364bc6adc9de",
        size: 739_508_576,
        sha256: "5859f77944efcd8eafa23a6350731960b2b55b2203df51f319665c807d802cc7",
        family: "parakeet",
    },
    CatalogModel {
        id: "parakeet-en",
        name: "Parakeet Unified English",
        note: "Handy's top pick for English dictation.",
        file: "parakeet-unified-en-0.6b-Q8_0.gguf",
        repo: "handy-computer/parakeet-unified-en-0.6b-gguf",
        rev: "7e948f21b7bdbac698d3318db9d350f1096f3b6c",
        size: 731_357_568,
        sha256: "4b50b6dd862bf6e346929aaf4f5eaacec003bfa3f56462d6c874b41ef2f38795",
        family: "parakeet",
    },
    CatalogModel {
        id: "moonshine-tiny",
        name: "Moonshine Tiny",
        note: "Very small English model. Best for quick notes on slow PCs.",
        file: "moonshine-tiny-Q8_0.gguf",
        repo: "handy-computer/moonshine-tiny-gguf",
        rev: "f5c11906eba3f44cf305eed30feb9cbfb0b4b9d0",
        size: 35_466_912,
        sha256: "2fd348d7b38f97d309cc3ec6848f3f57f537b80244950f07d2637e463f95a3a1",
        family: "moonshine",
    },
    CatalogModel {
        id: "moonshine-base",
        name: "Moonshine Base",
        note: "Small English model. Faster than Whisper Base on most CPUs.",
        file: "moonshine-base-Q8_0.gguf",
        repo: "handy-computer/moonshine-base-gguf",
        rev: "3ef112378a8cf46ac8b278d9bfa2d15c846704b8",
        size: 77_476_480,
        sha256: "7f0027dfd857d310b63a85ef57cadf183da712cc374f85a648f8bc18aaa2efc8",
        family: "moonshine",
    },
    CatalogModel {
        id: "canary-flash",
        name: "Canary 180M Flash",
        note: "Small and fast for English, German, French and Spanish.",
        file: "canary-180m-flash-Q8_0.gguf",
        repo: "handy-computer/canary-180m-flash-gguf",
        rev: "46b86384d1db59108d6e060a0fc00924cb58499f",
        size: 218_447_648,
        sha256: "f942ab746040b531a29ab78ca3afc8dc9564efd8e4c942b5541e53644be9c408",
        family: "canary",
    },
    CatalogModel {
        id: "sensevoice",
        name: "SenseVoice Small",
        note: "Very fast for Chinese, Japanese, Korean and English.",
        file: "SenseVoiceSmall-Q8_0.gguf",
        repo: "handy-computer/SenseVoiceSmall-gguf",
        rev: "4a08b8e900b38a977e32eb08d5d0697d6e72ba04",
        size: 252_684_608,
        sha256: "6c759ee4c9748c9b3f7a5a60ca74f0f7e685fb9d45d1378fce7cfd62f59adf29",
        family: "sensevoice",
    },
];

/// Recommended default model for a fresh install.
pub const RECOMMENDED_MODEL: &str = "small";

/// Short family label for the Models page.
pub fn family_label(family: &str) -> &'static str {
    match family {
        "parakeet" => "Parakeet",
        "moonshine" => "Moonshine",
        "sensevoice" => "SenseVoice",
        "canary" => "Canary",
        "whisper" => "Whisper",
        _ => "Other",
    }
}

pub fn model_family(id: &str) -> &'static str {
    find(id).map(|m| m.family).unwrap_or(FAMILY_WHISPER)
}

/// Vocal separator (MDX-Net) used by the Music tab to split voice from
/// instruments before transcription. Pure ONNX model, runs on ONNX Runtime.
pub const SEPARATOR_ID: &str = "vocals";
pub const SEPARATOR_FILE: &str = "UVR-MDX-NET-Voc_FT.onnx";
pub const SEPARATOR_URL: &str = "https://huggingface.co/aaatmy/uvr-mdx-net-onnx/resolve/1d1cf7c799e578a6ba1167c6ecbb010fe4c92649/UVR-MDX-NET-Voc_FT.onnx";
pub const SEPARATOR_SIZE: u64 = 66_762_490;
pub const SEPARATOR_SHA256: &str = "534b2070fcc7df514b13ef660dc8cbb328679c2374d04354a5c42bb14ecce111";

pub fn separator_path() -> PathBuf {
    paths::models_root().join(SEPARATOR_FILE)
}

pub fn separator_downloaded() -> bool {
    fs::metadata(separator_path())
        .map(|m| m.len() == SEPARATOR_SIZE)
        .unwrap_or(false)
}

pub fn delete_separator() {
    let _ = fs::remove_file(separator_path());
    let _ = fs::remove_file(separator_part_path());
}

fn separator_part_path() -> PathBuf {
    paths::models_root().join(format!("{SEPARATOR_FILE}.part"))
}

/// Order used to pick the best installed model at startup (largest first).
pub const MODELS_BY_SIZE: [&str; 13] = [
    "large-v3",
    "large-v3-turbo",
    "medium",
    "parakeet-v3",
    "parakeet-en",
    "small",
    "sensevoice",
    "canary-flash",
    "parakeet-110m",
    "base",
    "moonshine-base",
    "tiny",
    "moonshine-tiny",
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub name: String,
    pub display_name: String,
    pub note: String,
    pub size: u64,
    pub downloaded: bool,
    pub loaded: bool,
    pub recommended: bool,
    pub family: String,
    pub family_label: String,
}

#[derive(Clone, Debug)]
pub struct DownloadProgress {
    pub model: String,
    pub composite: String,
    pub downloaded: u64,
    pub total: u64,
    pub status: String,
    pub error: Option<String>,
    pub speed: f64,
}

pub fn find(id: &str) -> Option<&'static CatalogModel> {
    CATALOG.iter().find(|m| m.id == id)
}

pub fn display_name(id: &str) -> String {
    find(id)
        .map(|m| m.name.to_string())
        .unwrap_or_else(|| id.to_string())
}

pub fn model_note(id: &str) -> String {
    find(id).map(|m| m.note.to_string()).unwrap_or_default()
}

/// Accept legacy composite names such as "small-cpu" or "small-dml" and
/// return the plain model id.
pub fn normalize_id(name: &str) -> String {
    let trimmed = name.trim();
    if find(trimmed).is_some() {
        return trimmed.to_string();
    }
    for suffix in ["-cpu", "-cuda", "-dml", "-gpu"] {
        if let Some(base) = trimmed.strip_suffix(suffix) {
            if find(base).is_some() {
                return base.to_string();
            }
        }
    }
    trimmed.to_string()
}

pub fn model_path(id: &str) -> PathBuf {
    paths::models_root().join(format!("{id}.gguf"))
}

pub fn is_model_downloaded(id: &str) -> bool {
    let Some(m) = find(id) else {
        return false;
    };
    fs::metadata(model_path(id))
        .map(|meta| meta.len() == m.size)
        .unwrap_or(false)
}

pub fn estimated_size(id: &str) -> u64 {
    find(id).map(|m| m.size).unwrap_or(0)
}

pub fn model_size(id: &str, downloaded: bool) -> u64 {
    if downloaded {
        let actual = fs::metadata(model_path(id)).map(|m| m.len()).unwrap_or(0);
        if actual > 0 {
            return actual;
        }
    }
    estimated_size(id)
}

pub fn list_models(loaded_model: Option<&str>) -> Vec<ModelInfo> {
    CATALOG
        .iter()
        .map(|m| {
            let downloaded = is_model_downloaded(m.id);
            ModelInfo {
                name: m.id.to_string(),
                display_name: m.name.to_string(),
                note: m.note.to_string(),
                size: model_size(m.id, downloaded),
                downloaded,
                loaded: loaded_model == Some(m.id),
                recommended: m.id == RECOMMENDED_MODEL,
                family: m.family.to_string(),
                family_label: family_label(m.family).to_string(),
            }
        })
        .collect()
}

/// Pick the best model that is already on disk.
pub fn best_available() -> Option<String> {
    if is_model_downloaded(RECOMMENDED_MODEL) {
        return Some(RECOMMENDED_MODEL.to_string());
    }
    for id in MODELS_BY_SIZE {
        if is_model_downloaded(id) {
            return Some(id.to_string());
        }
    }
    None
}

pub fn delete_model(id: &str) {
    let path = model_path(id);
    let _ = fs::remove_file(&path);
    let _ = fs::remove_file(part_path(id));
}

fn part_path(id: &str) -> PathBuf {
    paths::models_root().join(format!("{id}.gguf.part"))
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(s, "{b:02x}");
    }
    s
}

struct DownloadSpec<'a> {
    id: &'a str,
    url: &'a str,
    dest: PathBuf,
    part: PathBuf,
    size: u64,
    sha256: &'a str,
    already: bool,
}

fn fetch_to<F: FnMut(DownloadProgress)>(spec: &DownloadSpec, cancel: Arc<AtomicBool>, mut emit: F) -> Result<(), String> {
    let id = spec.id;
    if spec.already {
        emit(DownloadProgress {
            model: id.to_string(),
            composite: id.to_string(),
            downloaded: spec.size,
            total: spec.size,
            status: "done".into(),
            error: None,
            speed: 0.0,
        });
        return Ok(());
    }
    let _ = fs::remove_file(&spec.part);
    emit(DownloadProgress {
        model: id.to_string(),
        composite: id.to_string(),
        downloaded: 0,
        total: spec.size,
        status: "downloading".into(),
        error: None,
        speed: 0.0,
    });

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(30))
        .timeout_read(Duration::from_secs(60))
        .user_agent("WinWhisperFlow/1.0")
        .build();
    let resp = agent
        .get(spec.url)
        .call()
        .map_err(|e| format!("Download failed: {e}"))?;
    if resp.status() != 200 {
        return Err(format!("Download failed (HTTP {})", resp.status()));
    }
    let total = resp
        .header("Content-Length")
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(spec.size);
    let mut reader = resp.into_reader();
    let mut file = File::create(&spec.part).map_err(|e| format!("Could not create file: {e}"))?;
    let mut hasher = Sha256::new();
    let started = Instant::now();
    let mut downloaded: u64 = 0;
    let mut last_emit = Instant::now();
    let mut buf = vec![0u8; 128 * 1024];
    loop {
        if cancel.load(Ordering::SeqCst) {
            drop(file);
            let _ = fs::remove_file(&spec.part);
            return Err("Download cancelled".into());
        }
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                drop(file);
                let _ = fs::remove_file(&spec.part);
                return Err(format!("Download interrupted: {e}"));
            }
        };
        hasher.update(&buf[..n]);
        if let Err(e) = file.write_all(&buf[..n]) {
            drop(file);
            let _ = fs::remove_file(&spec.part);
            return Err(format!("Could not write model file: {e}"));
        }
        downloaded += n as u64;
        if last_emit.elapsed() >= Duration::from_millis(120) || downloaded >= total {
            last_emit = Instant::now();
            let secs = started.elapsed().as_secs_f64().max(0.001);
            emit(DownloadProgress {
                model: id.to_string(),
                composite: id.to_string(),
                downloaded,
                total: total.max(downloaded),
                status: "downloading".into(),
                error: None,
                speed: downloaded as f64 / MB as f64 / secs,
            });
        }
    }
    drop(file);

    if downloaded != spec.size {
        let _ = fs::remove_file(&spec.part);
        return Err(format!(
            "Download incomplete ({} of {} bytes). Try again.",
            downloaded, spec.size
        ));
    }
    let digest = hex(&hasher.finalize());
    if digest != spec.sha256 {
        let _ = fs::remove_file(&spec.part);
        return Err("Downloaded file is damaged (checksum mismatch). Try again.".into());
    }
    fs::rename(&spec.part, &spec.dest).map_err(|e| format!("Could not finish saving model: {e}"))?;

    emit(DownloadProgress {
        model: id.to_string(),
        composite: id.to_string(),
        downloaded: spec.size,
        total: spec.size,
        status: "done".into(),
        error: None,
        speed: 0.0,
    });
    Ok(())
}

pub fn download_model<F: FnMut(DownloadProgress)>(
    id: &str,
    cancel: Arc<AtomicBool>,
    emit: F,
) -> Result<(), String> {
    let Some(meta) = find(id) else {
        return Err(format!("Unknown model: {id}"));
    };
    let models_dir = paths::models_root();
    fs::create_dir_all(&models_dir).map_err(|e| format!("Could not create models folder: {e}"))?;
    let url = format!(
        "https://huggingface.co/{}/resolve/{}/{}",
        meta.repo, meta.rev, meta.file
    );
    let spec = DownloadSpec {
        id,
        url: &url,
        dest: model_path(id),
        part: part_path(id),
        size: meta.size,
        sha256: meta.sha256,
        already: is_model_downloaded(id),
    };
    fetch_to(&spec, cancel, emit)
}

/// Download the vocal separator model (MDX-Net, ONNX).
pub fn download_separator<F: FnMut(DownloadProgress)>(
    cancel: Arc<AtomicBool>,
    emit: F,
) -> Result<(), String> {
    let models_dir = paths::models_root();
    fs::create_dir_all(&models_dir).map_err(|e| format!("Could not create models folder: {e}"))?;
    let spec = DownloadSpec {
        id: SEPARATOR_ID,
        url: SEPARATOR_URL,
        dest: separator_path(),
        part: separator_part_path(),
        size: SEPARATOR_SIZE,
        sha256: SEPARATOR_SHA256,
        already: separator_downloaded(),
    };
    fetch_to(&spec, cancel, emit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_is_sane() {
        assert!(find("tiny").is_some());
        assert!(find("small").is_some());
        assert!(find("small").unwrap().sha256.len() == 64);
        assert!(MODELS_BY_SIZE.iter().all(|id| find(id).is_some()));
        assert!(find(RECOMMENDED_MODEL).is_some());
        let mut seen = std::collections::HashSet::new();
        for id in MODELS_BY_SIZE {
            assert!(seen.insert(id), "duplicate id in MODELS_BY_SIZE: {id}");
        }
        for m in CATALOG {
            assert_eq!(m.sha256.len(), 64, "bad checksum for {}", m.id);
            assert!(m.size > 0);
            assert!(m.repo.starts_with("handy-computer/"));
        }
        assert!(find("small").unwrap().family == FAMILY_WHISPER);
        assert!(find("parakeet-v3").is_some());
        assert!(find("moonshine-tiny").is_some());
    }

    #[test]
    fn legacy_composite_names_still_resolve() {
        assert_eq!(normalize_id("small-cpu"), "small");
        assert_eq!(normalize_id("large-v3-dml"), "large-v3");
        assert_eq!(normalize_id("tiny"), "tiny");
        assert_eq!(display_name("base"), "Whisper Base");
    }

    #[test]
    fn separator_catalog_is_sane() {
        assert_eq!(SEPARATOR_SHA256.len(), 64);
        assert!(SEPARATOR_URL.starts_with("https://"));
        assert_eq!(SEPARATOR_ID, "vocals");
    }

    #[test]
    fn list_reports_recommended_flag() {
        let list = list_models(Some("base"));
        assert_eq!(list.len(), CATALOG.len());
        assert!(list.iter().any(|m| m.recommended && m.name == RECOMMENDED_MODEL));
        assert!(list.iter().any(|m| m.loaded && m.name == "base"));
    }

    #[test]
    fn catalog_sizes_and_order_are_consistent() {
        for pair in MODELS_BY_SIZE.windows(2) {
            let a = find(pair[0]).unwrap().size;
            let b = find(pair[1]).unwrap().size;
            assert!(a >= b, "{} should be at least as large as {}", pair[0], pair[1]);
        }
        assert_eq!(CATALOG.len(), MODELS_BY_SIZE.len());
        for m in CATALOG {
            assert!(MODELS_BY_SIZE.contains(&m.id), "{} missing from size order", m.id);
        }
    }

    #[test]
    fn best_available_prefers_small_then_largest() {
        let _guard = paths::TEST_ENV_LOCK.lock();
        let dir = std::env::temp_dir().join(format!("wwf-models-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        paths::set_models_root(Some(dir.to_string_lossy().as_ref()));
        assert_eq!(best_available(), None);

        let write = |id: &str| {
            let m = find(id).unwrap();
            let f = File::create(model_path(id)).unwrap();
            f.set_len(m.size).unwrap();
        };
        write("tiny");
        assert_eq!(best_available().as_deref(), Some("tiny"));
        write("medium");
        assert_eq!(best_available().as_deref(), Some("medium"));
        write("small");
        assert_eq!(best_available().as_deref(), Some("small"));
        assert!(is_model_downloaded("small"));
        assert!(!is_model_downloaded("base"));

        delete_model("small");
        assert!(!is_model_downloaded("small"));
        assert_eq!(best_available().as_deref(), Some("medium"));

        paths::set_models_root(None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unknown_ids_are_reported() {
        assert!(find("nope").is_none());
        assert_eq!(display_name("nope"), "nope");
        assert_eq!(model_note("nope"), "");
        assert_eq!(estimated_size("nope"), 0);
        assert!(!is_model_downloaded("nope"));
        assert_eq!(normalize_id("tiny-gpu"), "tiny");
        assert_eq!(normalize_id("unknown-cpu"), "unknown-cpu");
    }
}
