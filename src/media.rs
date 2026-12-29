use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Async, FixedAsync, Resampler, SincInterpolationParameters};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

pub const TARGET_RATE: u32 = 16000;
/// Sample rate the vocal separator model expects.
pub const MODEL_RATE: u32 = 44100;

struct Decoded {
    left: Vec<f32>,
    /// `None` for mono sources so mono files are never stored twice in memory.
    right: Option<Vec<f32>>,
    rate: u32,
}

fn decode_file(path: &Path, cancel: &AtomicBool) -> Result<Decoded, String> {
    if !path.is_file() {
        return Err(format!("Input file not found: {}", path.display()));
    }
    let file = std::fs::File::open(path).map_err(|e| format!("Could not open file: {e}"))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions {
                enable_gapless: true,
                ..Default::default()
            },
            &MetadataOptions::default(),
        )
        .map_err(|e| format!("Unsupported or unreadable file: {e}"))?;
    let mut format = probed.format;

    let tracks = format.tracks();
    // Prefer a track that actually carries audio parameters; video containers
    // often list a video track first.
    let track = tracks
        .iter()
        .find(|t| {
            t.codec_params.codec != symphonia::core::codecs::CODEC_TYPE_NULL
                && t.codec_params.sample_rate.is_some()
        })
        .or_else(|| {
            tracks
                .iter()
                .find(|t| t.codec_params.codec != symphonia::core::codecs::CODEC_TYPE_NULL)
        })
        .ok_or_else(|| "No audio track found in this file.".to_string())?
        .clone();
    let track_id = track.id;

    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("Audio format is not supported: {e}"))?;

    let mut left: Vec<f32> = Vec::new();
    let mut right: Vec<f32> = Vec::new();
    let mut has_right = false;
    let mut sample_rate: u32 = track.codec_params.sample_rate.unwrap_or(TARGET_RATE);
    let mut sample_buf: Option<SampleBuffer<f32>> = None;
    let mut buf_key: Option<(u32, usize)> = None;

    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err("Cancelled".into());
        }
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(e))
                if e.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(SymphoniaError::ResetRequired) => break,
            Err(e) => return Err(format!("Could not read audio data: {e}")),
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(SymphoniaError::IoError(e))
                if e.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(e) => return Err(format!("Could not decode audio: {e}")),
        };
        let spec = *decoded.spec();
        sample_rate = spec.rate;
        let channels = spec.channels.count().max(1);
        let frames = decoded.capacity();
        let key = (spec.rate, channels);
        let needed = frames * channels;
        let needs_new = match (&sample_buf, buf_key) {
            (Some(buf), Some(k)) => k != key || buf.capacity() < needed,
            _ => true,
        };
        if needs_new {
            sample_buf = Some(SampleBuffer::<f32>::new(frames as u64, spec));
            buf_key = Some(key);
        }
        let buf = sample_buf.as_mut().expect("sample buffer allocated above");
        buf.copy_interleaved_ref(decoded);
        let samples = buf.samples();
        match channels {
            1 => {
                left.extend_from_slice(samples);
                if has_right {
                    right.extend_from_slice(samples);
                }
            }
            2 => {
                if !has_right {
                    // First stereo packet: duplicate whatever mono data we had.
                    right = left.clone();
                    has_right = true;
                }
                left.reserve(samples.len() / 2);
                right.reserve(samples.len() / 2);
                for frame in samples.chunks_exact(2) {
                    left.push(frame[0]);
                    right.push(frame[1]);
                }
            }
            n => {
                if !has_right {
                    right = left.clone();
                    has_right = true;
                }
                // Multi-channel: fold the extra channels into the first two.
                for frame in samples.chunks_exact(n) {
                    let l = frame.iter().step_by(2).sum::<f32>() / ((n + 1) / 2) as f32;
                    let r = frame.iter().skip(1).step_by(2).sum::<f32>() / (n / 2).max(1) as f32;
                    left.push(l);
                    right.push(r);
                }
            }
        }
    }

    if cancel.load(Ordering::SeqCst) {
        return Err("Cancelled".into());
    }
    if left.is_empty() {
        return Err("The file has no audio samples.".into());
    }
    if sample_rate == 0 {
        sample_rate = TARGET_RATE;
    }
    Ok(Decoded {
        left,
        right: if has_right { Some(right) } else { None },
        rate: sample_rate,
    })
}

/// Decode any supported audio or video file to 16 kHz mono samples in [-1, 1].
pub fn decode_to_mono_16k(path: &Path, cancel: &AtomicBool) -> Result<Vec<f32>, String> {
    let decoded = decode_file(path, cancel)?;
    if cancel.load(Ordering::SeqCst) {
        return Err("Cancelled".into());
    }
    let mono = match decoded.right {
        Some(right) => {
            let mut mono = Vec::with_capacity(decoded.left.len());
            for (l, r) in decoded.left.iter().zip(right.iter()) {
                mono.push((l + r) * 0.5);
            }
            mono
        }
        None => decoded.left,
    };
    if decoded.rate != TARGET_RATE {
        return resample(&mono, decoded.rate, TARGET_RATE);
    }
    Ok(mono)
}

/// Decode any supported audio or video file to 44.1 kHz stereo (planar L/R)
/// for the vocal separator.
pub fn decode_to_stereo_44k(path: &Path, cancel: &AtomicBool) -> Result<(Vec<f32>, Vec<f32>), String> {
    let decoded = decode_file(path, cancel)?;
    let left = decoded.left;
    let right = decoded.right.unwrap_or_else(|| left.clone());
    if decoded.rate == MODEL_RATE {
        return Ok((left, right));
    }
    if cancel.load(Ordering::SeqCst) {
        return Err("Cancelled".into());
    }
    // Left and right are independent; resample them in parallel for large files.
    if left.len() >= 48_000 {
        std::thread::scope(|scope| {
            let l_handle = scope.spawn(|| resample(&left, decoded.rate, MODEL_RATE));
            let r = resample(&right, decoded.rate, MODEL_RATE);
            let l = l_handle
                .join()
                .unwrap_or_else(|_| Err("Resampling failed.".to_string()));
            Ok((l?, r?))
        })
    } else {
        Ok((
            resample(&left, decoded.rate, MODEL_RATE)?,
            resample(&right, decoded.rate, MODEL_RATE)?,
        ))
    }
}

/// Downmix planar stereo to 16 kHz mono.
pub fn stereo_to_mono_16k(left: &[f32], right: &[f32], cancel: &AtomicBool) -> Result<Vec<f32>, String> {
    let mut mono = Vec::with_capacity(left.len());
    for (l, r) in left.iter().zip(right.iter()) {
        mono.push((l + r) * 0.5);
    }
    if cancel.load(Ordering::SeqCst) {
        return Err("Cancelled".into());
    }
    resample(&mono, MODEL_RATE, TARGET_RATE)
}

pub fn resample(input: &[f32], from: u32, to: u32) -> Result<Vec<f32>, String> {
    if from == to || input.is_empty() {
        return Ok(input.to_vec());
    }
    let ratio = to as f64 / from as f64;
    let params = SincInterpolationParameters::default();
    let mut resampler = Async::<f32>::new_sinc(ratio, 1.0, &params, 1024, 1, FixedAsync::Input)
        .map_err(|e| format!("Resampler setup failed: {e}"))?;
    let adapter = InterleavedSlice::new(input, 1, input.len())
        .map_err(|e| format!("Resampler input failed: {e}"))?;
    let output = resampler
        .process_all(&adapter, input.len(), None)
        .map_err(|e| format!("Resampling failed: {e}"))?;
    Ok(output.take_data())
}

pub const VIDEO_EXTENSIONS: [&str; 4] = ["mp4", "mkv", "mov", "m4v"];
pub const AUDIO_EXTENSIONS: [&str; 7] = ["wav", "mp3", "flac", "ogg", "m4a", "aac", "aiff"];

pub fn is_supported_media(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    let ext = ext.to_lowercase();
    VIDEO_EXTENSIONS.contains(&ext.as_str()) || AUDIO_EXTENSIONS.contains(&ext.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_test_wav(path: &Path, samples: &[i16], rate: u32, channels: u16) {
        let data_size = (samples.len() * 2) as u32;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_size).to_le_bytes());
        bytes.extend_from_slice(b"WAVE");
        bytes.extend_from_slice(b"fmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * 2 * channels as u32).to_le_bytes());
        bytes.extend_from_slice(&(2 * channels).to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_size.to_le_bytes());
        for s in samples {
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        std::fs::write(path, bytes).unwrap();
    }

    fn temp_wav(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("wwf-media-{name}-{}.wav", uuid::Uuid::new_v4().simple()))
    }

    #[test]
    fn supported_media_extensions() {
        assert!(is_supported_media(Path::new("song.MP3")));
        assert!(is_supported_media(Path::new("clip.mp4")));
        assert!(!is_supported_media(Path::new("notes.txt")));
        assert!(!is_supported_media(Path::new("noext")));
    }

    #[test]
    fn missing_file_is_an_error() {
        let cancel = AtomicBool::new(false);
        let err = decode_to_mono_16k(Path::new("definitely-not-here.wav"), &cancel).unwrap_err();
        assert!(err.contains("not found"));
    }

    #[test]
    fn resamples_48k_to_16k() {
        let input: Vec<f32> = (0..4800).map(|i| (i as f32 * 0.05).sin()).collect();
        let out = resample(&input, 48000, 16000).unwrap();
        assert!((out.len() as i32 - 1600).abs() <= 8, "len {}", out.len());
    }

    #[test]
    fn mono_16k_wav_decodes_without_resampling() {
        let path = temp_wav("mono16");
        let samples: Vec<i16> = (0..1600).map(|i| ((i % 200) as i16 - 100) * 100).collect();
        write_test_wav(&path, &samples, 16000, 1);
        let cancel = AtomicBool::new(false);
        let out = decode_to_mono_16k(&path, &cancel).unwrap();
        assert_eq!(out.len(), samples.len());
        for (a, b) in out.iter().zip(samples.iter()) {
            assert!((*a - (*b as f32 / 32768.0)).abs() < 1e-4);
        }
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn stereo_48k_wav_downmixes_and_resamples() {
        let path = temp_wav("stereo48");
        let frames = 4800usize;
        let mut samples = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let v = ((i as f32 * 0.08).sin() * 16000.0) as i16;
            samples.push(v);
            samples.push(v);
        }
        write_test_wav(&path, &samples, 48000, 2);
        let cancel = AtomicBool::new(false);
        let mono = decode_to_mono_16k(&path, &cancel).unwrap();
        assert!((mono.len() as i32 - 1600).abs() <= 8, "len {}", mono.len());
        let (l, r) = decode_to_stereo_44k(&path, &cancel).unwrap();
        assert_eq!(l.len(), r.len());
        assert!((l.len() as i32 - 4410).abs() <= 16, "len {}", l.len());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn cancellation_is_reported() {
        let path = temp_wav("cancel");
        write_test_wav(&path, &[0i16; 3200], 16000, 1);
        let cancel = AtomicBool::new(true);
        assert_eq!(decode_to_mono_16k(&path, &cancel).unwrap_err(), "Cancelled");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn invalid_file_is_reported() {
        let path = temp_wav("garbage");
        std::fs::write(&path, b"this is not audio").unwrap();
        let cancel = AtomicBool::new(false);
        let err = decode_to_mono_16k(&path, &cancel).unwrap_err();
        assert!(!err.is_empty());
        let _ = std::fs::remove_file(&path);
    }
}
