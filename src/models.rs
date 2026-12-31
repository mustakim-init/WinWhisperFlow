use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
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

fn known_family(s: &str) -> &'static str {
    match s {
        "parakeet" => "parakeet",
        "moonshine" => "moonshine",
        "sensevoice" => "sensevoice",
        "canary" => "canary",
        _ => FAMILY_WHISPER,
    }
}

pub fn model_family(id: &str) -> &'static str {
    if let Some(m) = find(id) {
        return m.family;
    }
    if let Some(c) = find_custom(id) {
        return known_family(&c.family);
    }
    FAMILY_WHISPER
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
    #[serde(default)]
    pub custom: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CustomModel {
    pub id: String,
    pub display_name: String,
    pub family: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelRecommendation {
    pub model_id: &'static str,
    pub reason: String,
    pub alternatives: Vec<&'static str>,
}

/// Language- and memory-aware model suggestion (used on first-run setup and
/// at the top of the Models page).
pub fn recommend_for_language(language: &str, ram_bytes: u64) -> ModelRecommendation {
    let lang = language.trim().to_lowercase();
    let gb = ram_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    let low_ram = ram_bytes > 0 && gb < 6.5;
    match lang.as_str() {
        "en" => {
            if low_ram {
                ModelRecommendation {
                    model_id: "parakeet-110m",
                    reason: "Very small English model that runs almost instantly on computers with less memory.".into(),
                    alternatives: vec!["moonshine-base", "small"],
                }
            } else {
                ModelRecommendation {
                    model_id: "parakeet-en",
                    reason: "Our top pick for English dictation: very fast on CPU and very accurate.".into(),
                    alternatives: vec!["small", "parakeet-110m", "large-v3-turbo"],
                }
            }
        }
        "zh" | "ja" | "ko" => ModelRecommendation {
            model_id: "sensevoice",
            reason: "SenseVoice Small is built for Chinese, Japanese and Korean and is extremely fast.".into(),
            alternatives: vec!["small", "parakeet-v3"],
        },
        "de" | "fr" | "es" => ModelRecommendation {
            model_id: "parakeet-v3",
            reason: "Parakeet v3 understands 25 European languages and runs much faster than similarly accurate Whisper models.".into(),
            alternatives: vec!["canary-flash", "small"],
        },
        "it" | "pt" | "nl" | "ru" | "uk" | "pl" | "vi" | "id" => ModelRecommendation {
            model_id: "parakeet-v3",
            reason: "Parakeet v3 supports this language natively and is fast and accurate on CPU.".into(),
            alternatives: vec!["small", "large-v3-turbo"],
        },
        _ => ModelRecommendation {
            model_id: "small",
            reason: if lang.is_empty() || lang == "auto" {
                "Whisper Small auto-detects the language and gives the best balance of accuracy, speed and size for mixed-language use.".into()
            } else {
                "Whisper Small supports this language and is a great balance of accuracy and speed.".into()
            },
            alternatives: if lang.is_empty() || lang == "auto" {
                vec!["parakeet-v3", "medium"]
            } else {
                vec!["medium", "large-v3-turbo"]
            },
        },
    }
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

#[derive(Clone, Debug, Default)]
pub struct DownloadOptions {
    /// Optional mirror base URL (e.g. https://hf-mirror.com). Empty = huggingface.co.
    pub mirror: String,
    /// Optional HTTP proxy URL. Empty = system/default behavior.
    pub proxy: String,
}

pub fn hf_base_url(mirror: &str) -> String {
    let trimmed = mirror.trim().trim_end_matches('/');
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        trimmed.to_string()
    } else {
        "https://huggingface.co".to_string()
    }
}

pub fn hf_resolve_url(mirror: &str, repo: &str, rev: &str, file: &str) -> String {
    format!("{}/{}/resolve/{}/{}", hf_base_url(mirror), repo, rev, file)
}

fn build_agent(proxy: &str) -> Result<ureq::Agent, String> {
    let mut builder = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(30))
        .timeout_read(Duration::from_secs(60))
        .user_agent("WinWhisperFlow/1.0");
    if !proxy.trim().is_empty() {
        let p = ureq::Proxy::new(proxy.trim()).map_err(|e| format!("Invalid proxy address: {e}"))?;
        builder = builder.proxy(p);
    }
    Ok(builder.build())
}

pub fn find(id: &str) -> Option<&'static CatalogModel> {
    CATALOG.iter().find(|m| m.id == id)
}

pub fn custom_models() -> Vec<CustomModel> {
    let Ok(text) = fs::read_to_string(paths::custom_models_path()) else {
        return Vec::new();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

fn save_custom_models(list: &[CustomModel]) -> Result<(), String> {
    let path = paths::custom_models_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Could not create data folder: {e}"))?;
    }
    let json = serde_json::to_string_pretty(list).unwrap_or_else(|_| "[]".into());
    let tmp = path.with_extension(format!("json.{}.tmp", uuid::Uuid::new_v4().simple()));
    fs::write(&tmp, json).map_err(|e| format!("Could not save custom model list: {e}"))?;
    if let Err(e) = fs::rename(&tmp, &path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Could not save custom model list: {e}"));
    }
    Ok(())
}

pub fn find_custom(id: &str) -> Option<CustomModel> {
    custom_models().into_iter().find(|c| c.id == id)
}

pub fn is_custom_id(id: &str) -> bool {
    id.starts_with("custom-")
}

pub fn display_name(id: &str) -> String {
    if let Some(m) = find(id) {
        return m.name.to_string();
    }
    if let Some(c) = find_custom(id) {
        return c.display_name;
    }
    id.to_string()
}

pub fn model_note(id: &str) -> String {
    if let Some(m) = find(id) {
        return m.note.to_string();
    }
    if let Some(c) = find_custom(id) {
        return format!("Imported GGUF · {}", family_label(&c.family));
    }
    String::new()
}

/// Accept legacy composite names such as "small-cpu" or "small-dml" and
/// return the plain model id.
pub fn normalize_id(name: &str) -> String {
    let trimmed = name.trim();
    if find(trimmed).is_some() || is_custom_id(trimmed) {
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
    let path = model_path(id);
    if let Some(m) = find(id) {
        return fs::metadata(&path)
            .map(|meta| meta.len() == m.size)
            .unwrap_or(false);
    }
    if find_custom(id).is_some() {
        return fs::metadata(&path).map(|meta| meta.len() > 0).unwrap_or(false);
    }
    false
}

pub fn estimated_size(id: &str) -> u64 {
    if let Some(m) = find(id) {
        return m.size;
    }
    find_custom(id).map(|c| c.size).unwrap_or(0)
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
    let mut list: Vec<ModelInfo> = CATALOG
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
                custom: false,
            }
        })
        .collect();
    for c in custom_models() {
        let downloaded = is_model_downloaded(&c.id);
        list.push(ModelInfo {
            name: c.id.clone(),
            display_name: c.display_name.clone(),
            note: model_note(&c.id),
            size: model_size(&c.id, downloaded),
            downloaded,
            loaded: loaded_model.as_deref() == Some(c.id.as_str()),
            recommended: false,
            family: known_family(&c.family).to_string(),
            family_label: family_label(&c.family).to_string(),
            custom: true,
        });
    }
    list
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
    custom_models()
        .into_iter()
        .map(|c| c.id)
        .find(|id| is_model_downloaded(id))
}

pub fn delete_model(id: &str) {
    let path = model_path(id);
    let _ = fs::remove_file(&path);
    let _ = fs::remove_file(part_path(id));
    if find_custom(id).is_some() {
        let remaining: Vec<CustomModel> = custom_models().into_iter().filter(|c| c.id != id).collect();
        let _ = save_custom_models(&remaining);
    }
}

fn slugify(text: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
        if out.len() >= 36 {
            break;
        }
    }
    out.trim_matches('-').to_string()
}

/// Import a local `.gguf` speech model into the app's models folder so it can
/// be loaded like any built-in model. Returns the new model entry.
pub fn import_gguf(source: &Path) -> Result<CustomModel, String> {
    if !source.is_file() {
        return Err("That file does not exist.".into());
    }
    let info = crate::gguf::read_info(source)
        .ok_or("That file is not a readable GGUF model.")?;
    let arch = info.architecture.unwrap_or_default();
    let family = crate::gguf::family_from_architecture(&arch).ok_or_else(|| {
        format!("Unsupported model architecture '{arch}'. Supported families: Whisper, Parakeet, Moonshine, SenseVoice, Canary.")
    })?;

    let stem = source
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "model".into());
    let pretty_name: String = info
        .name
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| stem.clone())
        .chars()
        .take(80)
        .collect();
    let base_slug = {
        let s = slugify(&stem);
        if s.is_empty() { slugify(&pretty_name) } else { s }
    };
    let base_slug = if base_slug.is_empty() { "model".into() } else { base_slug };

    let models_dir = paths::models_root();
    fs::create_dir_all(&models_dir).map_err(|e| format!("Could not create models folder: {e}"))?;

    let mut chosen: Option<CustomModel> = None;
    for n in 1..=200 {
        let id = if n == 1 {
            format!("custom-{base_slug}")
        } else {
            format!("custom-{base_slug}-{n}")
        };
        if find_custom(&id).is_some() || model_path(&id).exists() {
            continue;
        }
        let dest = model_path(&id);
        let staging = models_dir.join(format!(".{id}.importing"));
        let copy_result = (|| -> Result<u64, String> {
            fs::copy(source, &staging).map_err(|e| format!("Could not copy model file: {e}"))?;
            let size = fs::metadata(&staging).map(|m| m.len()).unwrap_or(0);
            if size == 0 {
                return Err("The selected file is empty.".into());
            }
            fs::rename(&staging, &dest).map_err(|e| format!("Could not save model file: {e}"))?;
            Ok(size)
        })();
        match copy_result {
            Ok(size) => {
                chosen = Some(CustomModel {
                    id,
                    display_name: pretty_name.clone(),
                    family: family.to_string(),
                    size,
                });
            }
            Err(e) => {
                let _ = fs::remove_file(&staging);
                return Err(e);
            }
        }
        if chosen.is_some() {
            break;
        }
    }
    let entry = chosen.ok_or("Could not find a free name for this model.")?;
    let mut list = custom_models();
    list.push(entry.clone());
    if let Err(e) = save_custom_models(&list) {
        let _ = fs::remove_file(model_path(&entry.id));
        return Err(e);
    }
    Ok(entry)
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

/// Stream a file's SHA-256 without loading it all into memory.
pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("Could not open file: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| format!("Could not read file: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex(&hasher.finalize()))
}

/// Check a downloaded model file for damage. For catalog models this compares
/// size + SHA-256; for custom imports it validates the GGUF header.
pub fn verify_model(id: &str) -> Result<String, String> {
    let path = model_path(id);
    let meta = fs::metadata(&path).map_err(|_| "Model file was not found on disk.".to_string())?;
    if let Some(m) = find(id) {
        if meta.len() != m.size {
            return Err(format!(
                "Size mismatch ({} of {} bytes) — the file is incomplete or damaged. Use Repair to re-download.",
                meta.len(),
                m.size
            ));
        }
        let digest = sha256_file(&path)?;
        if digest != m.sha256 {
            return Err("Checksum mismatch — the file is damaged. Use Repair to download a clean copy.".into());
        }
        return Ok("Verified: size and SHA-256 checksum match the official file.".into());
    }
    if crate::gguf::read_info(&path).is_some() {
        Ok("Verified: valid GGUF model header (custom imports have no official checksum).".into())
    } else {
        Err("File is not a valid GGUF header — it may be corrupted.".into())
    }
}

struct DownloadSpec<'a> {
    id: &'a str,
    url: String,
    dest: PathBuf,
    part: PathBuf,
    size: u64,
    sha256: &'a str,
    already: bool,
}

fn emit_progress<F: FnMut(DownloadProgress)>(
    emit: &mut F,
    id: &str,
    downloaded: u64,
    total: u64,
    status: &str,
    error: Option<String>,
    speed: f64,
) {
    emit(DownloadProgress {
        model: id.to_string(),
        composite: id.to_string(),
        downloaded,
        total,
        status: status.into(),
        error,
        speed,
    });
}

/// Download `spec` with resume support. Partial bytes in `.part` are kept on
/// pause, network errors and interruption so the next call continues with an
/// HTTP Range request instead of starting over.
fn fetch_to_with_agent<F: FnMut(DownloadProgress)>(
    agent: &ureq::Agent,
    spec: &DownloadSpec,
    cancel: Arc<AtomicBool>,
    mut emit: F,
) -> Result<(), String> {
    let id = spec.id;
    if spec.already {
        emit_progress(&mut emit, id, spec.size, spec.size, "done", None, 0.0);
        return Ok(());
    }

    let mut resume_from = fs::metadata(&spec.part).map(|m| m.len()).unwrap_or(0);
    if resume_from > spec.size {
        let _ = fs::remove_file(&spec.part);
        resume_from = 0;
    }
    if resume_from == spec.size && resume_from > 0 {
        if sha256_file(&spec.part).map(|d| d == spec.sha256).unwrap_or(false) {
            fs::rename(&spec.part, &spec.dest)
                .map_err(|e| format!("Could not finish saving model: {e}"))?;
            emit_progress(&mut emit, id, spec.size, spec.size, "done", None, 0.0);
            return Ok(());
        }
        let _ = fs::remove_file(&spec.part);
        resume_from = 0;
    }

    emit_progress(
        &mut emit,
        id,
        resume_from,
        spec.size,
        "downloading",
        None,
        0.0,
    );

    let mut retried_range = false;
    loop {
        let mut req = agent.get(&spec.url);
        if resume_from > 0 {
            req = req.set("Range", &format!("bytes={resume_from}-"));
        }
        let resp = match req.call() {
            Ok(r) => r,
            Err(ureq::Error::Status(416, _)) if resume_from > 0 && !retried_range => {
                retried_range = true;
                let _ = fs::remove_file(&spec.part);
                resume_from = 0;
                continue;
            }
            Err(e) => {
                emit_progress(
                    &mut emit,
                    id,
                    resume_from,
                    spec.size,
                    "error",
                    Some(format!("{e}")),
                    0.0,
                );
                return Err(format!(
                    "Download failed: {e}. Partial progress is kept — click Download to resume."
                ));
            }
        };
        let status = resp.status();
        if status != 200 && status != 206 {
            return Err(format!("Download failed (HTTP {status})"));
        }
        let append = resume_from > 0 && status == 206;
        if !append {
            // Server ignored our Range header (or we started at 0): start clean.
            resume_from = 0;
        }

        let file_result = if append {
            OpenOptions::new().append(true).open(&spec.part)
        } else {
            File::create(&spec.part)
        };
        let mut file = match file_result {
            Ok(f) => f,
            Err(e) => return Err(format!("Could not write file: {e}")),
        };
        let mut reader = resp.into_reader();
        let started = Instant::now();
        let mut downloaded = resume_from;
        let mut session_bytes: u64 = 0;
        let mut last_emit = Instant::now();
        let mut buf = vec![0u8; 128 * 1024];

        let outcome: Result<(), String> = loop {
            if cancel.load(Ordering::SeqCst) {
                let _ = file.flush();
                break Err("Download cancelled".into());
            }
            let n = match reader.read(&mut buf) {
                Ok(0) => break Ok(()),
                Ok(n) => n,
                Err(e) => {
                    break Err(format!(
                        "Download interrupted: {e}. Progress is saved — click Download to resume."
                    ));
                }
            };
            if let Err(e) = file.write_all(&buf[..n]) {
                break Err(format!("Could not write model file: {e}"));
            }
            downloaded += n as u64;
            session_bytes += n as u64;
            if downloaded > spec.size {
                break Err("Server sent more data than expected; restart the download.".into());
            }
            if last_emit.elapsed() >= Duration::from_millis(120) || downloaded >= spec.size {
                last_emit = Instant::now();
                let secs = started.elapsed().as_secs_f64().max(0.001);
                emit_progress(
                    &mut emit,
                    id,
                    downloaded,
                    spec.size,
                    "downloading",
                    None,
                    session_bytes as f64 / MB as f64 / secs,
                );
            }
        };
        let _ = file.flush();
        drop(file);

        match outcome {
            Ok(()) => break,
            Err(e) => {
                let saved = fs::metadata(&spec.part).map(|m| m.len()).unwrap_or(0);
                if e == "Download cancelled" {
                    emit_progress(
                        &mut emit,
                        id,
                        saved.min(spec.size),
                        spec.size,
                        "cancelled",
                        None,
                        0.0,
                    );
                    return Err(e);
                }
                emit_progress(
                    &mut emit,
                    id,
                    saved.min(spec.size),
                    spec.size,
                    "error",
                    Some(e.clone()),
                    0.0,
                );
                return Err(e);
            }
        }
    }

    let final_size = fs::metadata(&spec.part).map(|m| m.len()).unwrap_or(0);
    if final_size != spec.size {
        if final_size > spec.size {
            let _ = fs::remove_file(&spec.part);
        }
        let msg = format!(
            "Download incomplete ({} of {} bytes). Partial progress is saved — click Download to resume.",
            final_size, spec.size
        );
        emit_progress(
            &mut emit,
            id,
            final_size.min(spec.size),
            spec.size,
            "error",
            Some(msg.clone()),
            0.0,
        );
        return Err(msg);
    }
    let digest = sha256_file(&spec.part)?;
    if digest != spec.sha256 {
        let _ = fs::remove_file(&spec.part);
        let msg = "Downloaded file failed its checksum (damaged). Click Download to fetch a clean copy."
            .to_string();
        emit_progress(
            &mut emit,
            id,
            spec.size,
            spec.size,
            "error",
            Some(msg.clone()),
            0.0,
        );
        return Err(msg);
    }
    fs::rename(&spec.part, &spec.dest).map_err(|e| format!("Could not finish saving model: {e}"))?;

    emit_progress(&mut emit, id, spec.size, spec.size, "done", None, 0.0);
    Ok(())
}

fn fetch_to<F: FnMut(DownloadProgress)>(
    spec: &DownloadSpec,
    cancel: Arc<AtomicBool>,
    opts: &DownloadOptions,
    emit: F,
) -> Result<(), String> {
    let agent = build_agent(&opts.proxy)?;
    fetch_to_with_agent(&agent, spec, cancel, emit)
}

pub fn download_model<F: FnMut(DownloadProgress)>(
    id: &str,
    cancel: Arc<AtomicBool>,
    emit: F,
) -> Result<(), String> {
    download_model_with_options(id, cancel, &DownloadOptions::default(), emit)
}

pub fn download_model_with_options<F: FnMut(DownloadProgress)>(
    id: &str,
    cancel: Arc<AtomicBool>,
    opts: &DownloadOptions,
    emit: F,
) -> Result<(), String> {
    let Some(meta) = find(id) else {
        return Err(format!("Unknown model: {id}"));
    };
    let models_dir = paths::models_root();
    fs::create_dir_all(&models_dir).map_err(|e| format!("Could not create models folder: {e}"))?;
    let url = hf_resolve_url(&opts.mirror, meta.repo, meta.rev, meta.file);
    let spec = DownloadSpec {
        id,
        url,
        dest: model_path(id),
        part: part_path(id),
        size: meta.size,
        sha256: meta.sha256,
        already: is_model_downloaded(id),
    };
    fetch_to(&spec, cancel, opts, emit)
}

/// Download any verified file with resume support. Used for app tools (the
/// local AI text engine) that are not part of the speech model catalog.
#[allow(clippy::too_many_arguments)]
pub fn download_file_with_options<F: FnMut(DownloadProgress)>(
    id: &str,
    url: &str,
    dest: &Path,
    size: u64,
    sha256: &str,
    cancel: Arc<AtomicBool>,
    opts: &DownloadOptions,
    emit: F,
) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Could not create folder: {e}"))?;
    }
    let file_name = dest
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| id.to_string());
    let part = dest.with_file_name(format!("{file_name}.part"));
    let already = fs::metadata(dest)
        .map(|m| m.len() == size)
        .unwrap_or(false);
    let spec = DownloadSpec {
        id,
        url: url.to_string(),
        dest: dest.to_path_buf(),
        part,
        size,
        sha256,
        already,
    };
    fetch_to(&spec, cancel, opts, emit)
}

/// Download the vocal separator model (MDX-Net, ONNX).
pub fn download_separator<F: FnMut(DownloadProgress)>(
    cancel: Arc<AtomicBool>,
    emit: F,
) -> Result<(), String> {
    download_separator_with_options(cancel, &DownloadOptions::default(), emit)
}

pub fn download_separator_with_options<F: FnMut(DownloadProgress)>(
    cancel: Arc<AtomicBool>,
    opts: &DownloadOptions,
    emit: F,
) -> Result<(), String> {
    let models_dir = paths::models_root();
    fs::create_dir_all(&models_dir).map_err(|e| format!("Could not create models folder: {e}"))?;
    let url = if opts.mirror.trim().is_empty() {
        SEPARATOR_URL.to_string()
    } else {
        // Vocal separator lives in aaatmy/uvr-mdx-net-onnx at a fixed revision.
        SEPARATOR_URL.replacen("https://huggingface.co", &hf_base_url(&opts.mirror), 1)
    };
    let spec = DownloadSpec {
        id: SEPARATOR_ID,
        url,
        dest: separator_path(),
        part: separator_part_path(),
        size: SEPARATOR_SIZE,
        sha256: SEPARATOR_SHA256,
        already: separator_downloaded(),
    };
    fetch_to(&spec, cancel, opts, emit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicUsize;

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
        assert_eq!(normalize_id("custom-my-model"), "custom-my-model");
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
        let _guard = paths::TEST_ENV_LOCK.lock();
        let dir = std::env::temp_dir().join(format!("wwf-list-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        std::env::set_var("WINWHISPER_DATA_DIR", &dir);
        let list = list_models(Some("base"));
        assert_eq!(list.len(), CATALOG.len());
        assert!(list.iter().any(|m| m.recommended && m.name == RECOMMENDED_MODEL));
        assert!(list.iter().any(|m| m.loaded && m.name == "base"));
        std::env::remove_var("WINWHISPER_DATA_DIR");
        let _ = fs::remove_dir_all(&dir);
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
        std::env::set_var("WINWHISPER_DATA_DIR", &dir);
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
        std::env::remove_var("WINWHISPER_DATA_DIR");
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

    #[test]
    fn mirror_urls_and_recommendations() {
        assert_eq!(hf_base_url(""), "https://huggingface.co");
        assert_eq!(hf_base_url("https://hf-mirror.com/"), "https://hf-mirror.com");
        assert_eq!(hf_base_url("garbage"), "https://huggingface.co");
        assert_eq!(
            hf_resolve_url("https://hf-mirror.com", "a/b", "rev1", "m.gguf"),
            "https://hf-mirror.com/a/b/resolve/rev1/m.gguf"
        );

        assert_eq!(recommend_for_language("en", 16 * 1024 * 1024 * 1024).model_id, "parakeet-en");
        assert_eq!(recommend_for_language("EN", 0).model_id, "parakeet-en");
        assert_eq!(recommend_for_language("en", 4 * 1024 * 1024 * 1024).model_id, "parakeet-110m");
        assert_eq!(recommend_for_language("zh", 16 * 1024 * 1024 * 1024).model_id, "sensevoice");
        assert_eq!(recommend_for_language("ja", 0).model_id, "sensevoice");
        assert_eq!(recommend_for_language("de", 0).model_id, "parakeet-v3");
        assert_eq!(recommend_for_language("hi", 0).model_id, "small");
        assert_eq!(recommend_for_language("auto", 0).model_id, "small");
        for lang in ["en", "zh", "de", "fr", "hi", "auto", "xx"] {
            let rec = recommend_for_language(lang, 8 * 1024 * 1024 * 1024);
            assert!(find(rec.model_id).is_some(), "recommended model must exist in catalog");
            for alt in rec.alternatives {
                assert!(find(alt).is_some(), "alternative {alt} must exist in catalog");
            }
        }
    }

    fn put_gguf_str(out: &mut Vec<u8>, s: &str) {
        out.extend_from_slice(&(s.len() as u64).to_le_bytes());
        out.extend_from_slice(s.as_bytes());
    }

    fn write_test_gguf(path: &Path, arch: &str, name: &str) {
        let mut out = Vec::new();
        out.extend_from_slice(b"GGUF");
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&0u64.to_le_bytes());
        out.extend_from_slice(&2u64.to_le_bytes());
        put_gguf_str(&mut out, "general.architecture");
        out.extend_from_slice(&8u32.to_le_bytes());
        put_gguf_str(&mut out, arch);
        put_gguf_str(&mut out, "general.name");
        out.extend_from_slice(&8u32.to_le_bytes());
        put_gguf_str(&mut out, name);
        out.extend_from_slice(&[0u8; 32]);
        fs::write(path, &out).unwrap();
    }

    #[test]
    fn custom_gguf_import_list_and_delete() {
        let _guard = paths::TEST_ENV_LOCK.lock();
        let dir = std::env::temp_dir().join(format!("wwf-custom-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        std::env::set_var("WINWHISPER_DATA_DIR", &dir);
        let models_dir = dir.join("models");
        fs::create_dir_all(&models_dir).unwrap();
        paths::set_models_root(Some(models_dir.to_string_lossy().as_ref()));

        let src = dir.join("My Custom Whisper.gguf");
        write_test_gguf(&src, "whisper", "My Custom Whisper");

        let entry = import_gguf(&src).unwrap();
        assert!(entry.id.starts_with("custom-"));
        assert_eq!(entry.family, "whisper");
        assert_eq!(display_name(&entry.id), "My Custom Whisper");
        assert_eq!(model_family(&entry.id), "whisper");
        assert!(is_model_downloaded(&entry.id));
        assert!(best_available().as_deref() == Some(entry.id.as_str()));
        let listed = list_models(None);
        let row = listed.iter().find(|m| m.name == entry.id).expect("custom model listed");
        assert!(row.downloaded && row.custom);

        // Importing again creates a distinct id without overwriting.
        let entry2 = import_gguf(&src).unwrap();
        assert_ne!(entry.id, entry2.id);

        // Bad files and unsupported architectures are rejected.
        let bad = dir.join("bad.gguf");
        fs::write(&bad, b"not a gguf").unwrap();
        assert!(import_gguf(&bad).is_err());
        let llama = dir.join("llama.gguf");
        write_test_gguf(&llama, "llama", "Llama");
        assert!(import_gguf(&llama).is_err());

        delete_model(&entry.id);
        assert!(!model_path(&entry.id).exists());
        assert!(find_custom(&entry.id).is_none());

        paths::set_models_root(None);
        std::env::remove_var("WINWHISPER_DATA_DIR");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn download_resumes_partial_file_with_range_request() {
        let payload: Vec<u8> = (0..300_000usize).map(|i| ((i * 37) % 251) as u8).collect();
        let digest = hex(&Sha256::digest(&payload));
        let dir = std::env::temp_dir().join(format!("wwf-dl-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_server = hits.clone();
        let served_payload = payload.clone();
        let server = std::thread::spawn(move || {
            for stream in listener.incoming().take(2) {
                let mut stream = stream.unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut range_start: Option<usize> = None;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if line.to_lowercase().starts_with("range:") {
                        if let Some(bytes_part) = line.split_whitespace().nth(1) {
                            if let Some(start) = bytes_part.strip_prefix("bytes=").and_then(|s| s.strip_suffix('-')) {
                                range_start = start.parse::<usize>().ok();
                            }
                        }
                    }
                }
                let conn = hits_server.fetch_add(1, Ordering::SeqCst);
                let start = range_start.unwrap_or(0);
                if conn == 0 {
                    // First connection: serve only half and close abruptly.
                    let half = served_payload.len() / 2;
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        served_payload.len()
                    );
                    use std::io::Write as _;
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(&served_payload[..half]);
                    let _ = stream.flush();
                } else {
                    assert!(start > 0, "second request must resume with a Range header, got {start}");
                    let body = &served_payload[start..];
                    let head = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nConnection: close\r\n\r\n",
                        body.len(),
                        start,
                        served_payload.len() - 1,
                        served_payload.len()
                    );
                    use std::io::Write as _;
                    stream.write_all(head.as_bytes()).unwrap();
                    stream.write_all(body).unwrap();
                    stream.flush().unwrap();
                }
            }
        });

        let url = format!("http://{addr}/model.gguf");
        let dest = dir.join("model.gguf");
        let part = dir.join("model.gguf.part");
        let spec = DownloadSpec {
            id: "test",
            url,
            dest: dest.clone(),
            part: part.clone(),
            size: payload.len() as u64,
            sha256: &digest,
            already: false,
        };
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(5))
            .timeout_read(Duration::from_secs(5))
            .build();

        let first = fetch_to_with_agent(&agent, &spec, Arc::new(AtomicBool::new(false)), |_| {});
        assert!(first.is_err(), "first transfer was cut short");
        assert!(!dest.exists());
        let partial = fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
        assert!(partial > 0 && partial < payload.len() as u64, "partial bytes kept: {partial}");

        fetch_to_with_agent(&agent, &spec, Arc::new(AtomicBool::new(false)), |_| {})
            .expect("resume completes");
        server.join().unwrap();
        assert_eq!(fs::read(&dest).unwrap(), payload);
        assert!(!part.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn verify_detects_size_mismatch() {
        let _guard = paths::TEST_ENV_LOCK.lock();
        let dir = std::env::temp_dir().join(format!("wwf-verify-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        std::env::set_var("WINWHISPER_DATA_DIR", &dir);
        paths::set_models_root(Some(dir.to_string_lossy().as_ref()));
        fs::write(model_path("tiny"), b"too short").unwrap();
        assert!(verify_model("tiny").is_err());
        assert!(verify_model("tiny").unwrap_err().contains("Size mismatch"));
        paths::set_models_root(None);
        std::env::remove_var("WINWHISPER_DATA_DIR");
        let _ = fs::remove_dir_all(&dir);
    }
}
