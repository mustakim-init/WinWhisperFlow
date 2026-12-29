//! Minimal GGUF header reader: enough to recognize a model's architecture and
//! display name when the user imports a custom model file.

use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

const MAX_METADATA_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GgufInfo {
    pub architecture: Option<String>,
    pub name: Option<String>,
}

fn read_u32<R: Read>(r: &mut R) -> Result<u32, String> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b).map_err(|e| e.to_string())?;
    Ok(u32::from_le_bytes(b))
}

fn read_u64<R: Read>(r: &mut R) -> Result<u64, String> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b).map_err(|e| e.to_string())?;
    Ok(u64::from_le_bytes(b))
}

fn read_string<R: Read>(r: &mut R, budget: &mut usize) -> Result<String, String> {
    let len = read_u64(r)? as usize;
    if len > *budget || len > 1_048_576 {
        return Err("GGUF string is too large".into());
    }
    *budget -= len;
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf).map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&buf).to_string())
}

fn skip_value<R: Read>(r: &mut R, kind: u32, budget: &mut usize) -> Result<(), String> {
    let fixed = match kind {
        0 | 1 | 7 => Some(1),  // u8, i8, bool
        2 | 3 => Some(2),      // u16, i16
        4 | 5 | 6 => Some(4),  // u32, i32, f32
        10 | 11 | 12 => Some(8), // u64, i64, f64
        _ => None,
    };
    if let Some(n) = fixed {
        if n > *budget {
            return Err("GGUF metadata is too large".into());
        }
        *budget -= n;
        let mut b = vec![0u8; n];
        r.read_exact(&mut b).map_err(|e| e.to_string())?;
        return Ok(());
    }
    match kind {
        8 => {
            let _ = read_string(r, budget)?;
            Ok(())
        }
        9 => {
            let elem = read_u32(r)?;
            let count = read_u64(r)?;
            if count > 1_000_000 {
                return Err("GGUF array is too large".into());
            }
            if let Some(n) = match elem {
                0 | 1 | 7 => Some(1usize),
                2 | 3 => Some(2),
                4 | 5 | 6 => Some(4),
                10 | 11 | 12 => Some(8),
                _ => None,
            } {
                let bytes = (count as usize).saturating_mul(n);
                if bytes > *budget {
                    return Err("GGUF metadata is too large".into());
                }
                *budget -= bytes;
                let mut remaining = bytes;
                let mut buf = [0u8; 4096];
                while remaining > 0 {
                    let take = remaining.min(buf.len());
                    r.read_exact(&mut buf[..take]).map_err(|e| e.to_string())?;
                    remaining -= take;
                }
                return Ok(());
            }
            for _ in 0..count {
                skip_value(r, elem, budget)?;
            }
            Ok(())
        }
        other => Err(format!("Unsupported GGUF value type {other}")),
    }
}

/// Read architecture/name metadata from a GGUF file. Returns `None` when the
/// file is not a readable GGUF.
pub fn read_info(path: &Path) -> Option<GgufInfo> {
    let file = File::open(path).ok()?;
    let mut reader = BufReader::new(file);
    let mut magic = [0u8; 4];
    reader.read_exact(&mut magic).ok()?;
    if &magic != b"GGUF" {
        return None;
    }
    let version = read_u32(&mut reader).ok()?;
    if !(1..=3).contains(&version) {
        return None;
    }
    let _tensor_count = read_u64(&mut reader).ok()?;
    let kv_count = read_u64(&mut reader).ok()?;
    if kv_count > 100_000 {
        return None;
    }
    let mut budget = MAX_METADATA_BYTES;
    let mut info = GgufInfo::default();
    for _ in 0..kv_count {
        let key = read_string(&mut reader, &mut budget).ok()?;
        let kind = read_u32(&mut reader).ok()?;
        if kind == 8 {
            let value = read_string(&mut reader, &mut budget).ok()?;
            match key.as_str() {
                "general.architecture" => info.architecture = Some(value),
                "general.name" | "general.basename" => {
                    if info.name.is_none() || key == "general.name" {
                        info.name = Some(value);
                    }
                }
                _ => {}
            }
        } else {
            skip_value(&mut reader, kind, &mut budget).ok()?;
        }
        if info.architecture.is_some() && info.name.is_some() {
            // Keep scanning only while cheap? We already have what we need.
            break;
        }
    }
    Some(info)
}

/// Map a GGUF architecture string to the engine family name used by the app.
pub fn family_from_architecture(arch: &str) -> Option<&'static str> {
    let a = arch.to_lowercase();
    if a.contains("whisper") {
        Some("whisper")
    } else if a.contains("parakeet") || a.contains("tdt") || a.contains("ctc") {
        Some("parakeet")
    } else if a.contains("moonshine") {
        Some("moonshine")
    } else if a.contains("sensevoice") {
        Some("sensevoice")
    } else if a.contains("canary") {
        Some("canary")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn put_str(out: &mut Vec<u8>, s: &str) {
        out.extend_from_slice(&(s.len() as u64).to_le_bytes());
        out.extend_from_slice(s.as_bytes());
    }

    fn kv_str(out: &mut Vec<u8>, key: &str, value: &str) {
        put_str(out, key);
        out.extend_from_slice(&8u32.to_le_bytes());
        put_str(out, value);
    }

    fn gguf(entries: &[(&str, &str)]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"GGUF");
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&0u64.to_le_bytes()); // tensor count
        out.extend_from_slice(&(entries.len() as u64 + 2).to_le_bytes());
        // A numeric entry before the strings, to exercise skipping.
        put_str(&mut out, "general.file_type");
        out.extend_from_slice(&4u32.to_le_bytes());
        out.extend_from_slice(&7u32.to_le_bytes());
        for (k, v) in entries {
            kv_str(&mut out, k, v);
        }
        // An array entry (skipped if encountered).
        put_str(&mut out, "tokenizer.ggml.tokens");
        out.extend_from_slice(&9u32.to_le_bytes());
        out.extend_from_slice(&8u32.to_le_bytes());
        out.extend_from_slice(&2u64.to_le_bytes());
        put_str(&mut out, "a");
        put_str(&mut out, "b");
        out
    }

    #[test]
    fn parses_architecture_and_name() {
        let dir = std::env::temp_dir().join(format!("wwf-gguf-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("model.gguf");
        let mut bytes = gguf(&[
            ("general.architecture", "whisper"),
            ("general.name", "My Whisper Model"),
        ]);
        bytes.extend_from_slice(&[0u8; 16]);
        std::fs::write(&path, &bytes).unwrap();
        let info = read_info(&path).unwrap();
        assert_eq!(info.architecture.as_deref(), Some("whisper"));
        assert_eq!(info.name.as_deref(), Some("My Whisper Model"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_metadata_after_an_array() {
        let dir = std::env::temp_dir().join(format!("wwf-gguf-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("model.gguf");
        let mut out = Vec::new();
        out.extend_from_slice(b"GGUF");
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&0u64.to_le_bytes());
        out.extend_from_slice(&3u64.to_le_bytes());
        put_str(&mut out, "tokenizer.ggml.tokens");
        out.extend_from_slice(&9u32.to_le_bytes());
        out.extend_from_slice(&8u32.to_le_bytes());
        out.extend_from_slice(&2u64.to_le_bytes());
        put_str(&mut out, "a");
        put_str(&mut out, "b");
        kv_str(&mut out, "general.architecture", "parakeet");
        kv_str(&mut out, "general.name", "Parakeet Test");
        std::fs::write(&path, &out).unwrap();
        let info = read_info(&path).unwrap();
        assert_eq!(info.architecture.as_deref(), Some("parakeet"));
        assert_eq!(info.name.as_deref(), Some("Parakeet Test"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_non_gguf_files() {
        let dir = std::env::temp_dir().join(format!("wwf-gguf-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("bad.gguf");
        let mut f = File::create(&path).unwrap();
        f.write_all(b"NOPE0000").unwrap();
        assert!(read_info(&path).is_none());
        assert!(read_info(&dir.join("missing.gguf")).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn family_mapping() {
        assert_eq!(family_from_architecture("whisper"), Some("whisper"));
        assert_eq!(family_from_architecture("Parakeet-TDT"), Some("parakeet"));
        assert_eq!(family_from_architecture("moonshine"), Some("moonshine"));
        assert_eq!(family_from_architecture("sensevoice"), Some("sensevoice"));
        assert_eq!(family_from_architecture("canary"), Some("canary"));
        assert_eq!(family_from_architecture("llama"), None);
    }
}
