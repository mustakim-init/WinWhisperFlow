use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

const TARGET_RATE: u32 = 16000;

pub enum AudioCommand {
    ListDevices(Sender<(Vec<String>, Option<String>)>),
    Start {
        device_index: i32,
        level_cb: Arc<dyn Fn(f32) + Send + Sync>,
        reply: Sender<Result<(), String>>,
    },
    Stop {
        reply: Sender<Option<PathBuf>>,
    },
    Cancel {
        reply: Sender<()>,
    },
}

#[derive(Clone)]
pub struct AudioHandle {
    tx: Sender<AudioCommand>,
}

impl AudioHandle {
    pub fn spawn() -> Self {
        let (tx, rx) = mpsc::channel::<AudioCommand>();
        thread::Builder::new()
            .name("wwf-audio".into())
            .spawn(move || audio_thread(rx))
            .ok();
        Self { tx }
    }

    pub fn list_devices(&self) -> Vec<String> {
        self.device_info().0
    }

    /// Returns all microphone names, plus the name of the system default
    /// microphone (what the OS uses when the app is set to System default).
    pub fn device_info(&self) -> (Vec<String>, Option<String>) {
        let (tx, rx) = mpsc::channel();
        if self.tx.send(AudioCommand::ListDevices(tx)).is_err() {
            return (Vec::new(), None);
        }
        rx.recv_timeout(std::time::Duration::from_secs(3))
            .unwrap_or_default()
    }

    pub fn start(&self, device_index: i32, level_cb: Arc<dyn Fn(f32) + Send + Sync>) -> Result<(), String> {
        let (tx, rx) = mpsc::channel();
        self.tx
            .send(AudioCommand::Start {
                device_index,
                level_cb,
                reply: tx,
            })
            .map_err(|_| "Audio thread not running".to_string())?;
        rx.recv_timeout(std::time::Duration::from_secs(5))
            .map_err(|_| "Audio start timed out".to_string())?
    }

    pub fn stop(&self) -> Option<PathBuf> {
        let (tx, rx) = mpsc::channel();
        self.tx.send(AudioCommand::Stop { reply: tx }).ok()?;
        rx.recv_timeout(std::time::Duration::from_secs(5)).ok().flatten()
    }

    pub fn cancel(&self) {
        let (tx, rx) = mpsc::channel();
        if self.tx.send(AudioCommand::Cancel { reply: tx }).is_ok() {
            let _ = rx.recv_timeout(std::time::Duration::from_secs(3));
        }
    }
}

struct ActiveCapture {
    stream: cpal::Stream,
    buffer: Arc<Mutex<Vec<i16>>>,
    wav_path: PathBuf,
}

fn default_input_name() -> Option<String> {
    let host = cpal::default_host();
    host.default_input_device().and_then(|d| d.name().ok())
}

fn list_input_names() -> Vec<String> {
    let host = cpal::default_host();
    let mut names = Vec::new();
    if let Ok(devices) = host.input_devices() {
        for (i, dev) in devices.enumerate() {
            let name = dev
                .name()
                .unwrap_or_else(|_| format!("Device {i}"));
            names.push(name);
        }
    }
    names
}

fn audio_thread(rx: Receiver<AudioCommand>) {
    let mut active: Option<ActiveCapture> = None;
    while let Ok(cmd) = rx.recv() {
        match cmd {
            AudioCommand::ListDevices(reply) => {
                let _ = reply.send((list_input_names(), default_input_name()));
            }
            AudioCommand::Start {
                device_index,
                level_cb,
                reply,
            } => {
                if let Some(a) = active.take() {
                    let _ = a.stream.pause();
                    drop(a.stream);
                    let _ = std::fs::remove_file(&a.wav_path);
                }
                match start_capture(device_index, level_cb) {
                    Ok(cap) => {
                        active = Some(cap);
                        let _ = reply.send(Ok(()));
                    }
                    Err(e) => {
                        let _ = reply.send(Err(e));
                    }
                }
            }
            AudioCommand::Stop { reply } => {
                let Some(cap) = active.take() else {
                    let _ = reply.send(None);
                    continue;
                };
                let _ = cap.stream.pause();
                drop(cap.stream);
                let samples = cap.buffer.lock().map(|b| b.clone()).unwrap_or_default();
                if samples.is_empty() {
                    let _ = std::fs::remove_file(&cap.wav_path);
                    let _ = reply.send(None);
                } else {
                    match write_wav(&cap.wav_path, &samples, TARGET_RATE) {
                        Ok(()) => {
                            let _ = reply.send(Some(cap.wav_path));
                        }
                        Err(_) => {
                            let _ = std::fs::remove_file(&cap.wav_path);
                            let _ = reply.send(None);
                        }
                    }
                }
            }
            AudioCommand::Cancel { reply } => {
                if let Some(cap) = active.take() {
                    let _ = cap.stream.pause();
                    drop(cap.stream);
                    let _ = std::fs::remove_file(&cap.wav_path);
                }
                let _ = reply.send(());
            }
        }
    }
    if let Some(cap) = active.take() {
        let _ = cap.stream.pause();
        drop(cap.stream);
        let _ = std::fs::remove_file(&cap.wav_path);
    }
}

fn start_capture(
    device_index: i32,
    level_cb: Arc<dyn Fn(f32) + Send + Sync>,
) -> Result<ActiveCapture, String> {
    let host = cpal::default_host();
    // A negative index means "System default": ask the OS for the default
    // recording device instead of guessing a position in the device list.
    let device = if device_index < 0 {
        host.default_input_device().ok_or_else(|| {
            "No default microphone found. Check your system sound settings > Input.".to_string()
        })?
    } else {
        let devices: Vec<_> = host
            .input_devices()
            .map_err(|e| format!("Could not enumerate input devices: {e}"))?
            .collect();
        if devices.is_empty() {
            return Err("No microphone input devices detected. Check your system sound settings > Input.".into());
        }
        devices
            .get(device_index as usize)
            .cloned()
            .ok_or_else(|| "The selected microphone is no longer connected. Pick another one in Settings > Audio.".to_string())?
    };
    let chosen_name = device.name().unwrap_or_else(|_| "Unknown microphone".into());
    crate::paths::log_line(&format!("[audio] using microphone: {chosen_name}"));

    let supported = device
        .default_input_config()
        .map_err(|e| format!("Could not read microphone format: {e}"))?;
    let input_rate = supported.sample_rate().0;
    let channels = supported.channels() as usize;
    let sample_format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();

    let buffer: Arc<Mutex<Vec<i16>>> =
        Arc::new(Mutex::new(Vec::with_capacity(input_rate as usize * 2)));

    let err_fn = |err| {
        crate::paths::log_line(&format!("[audio] stream error: {err}"));
    };

    macro_rules! input_stream {
        ($ty:ty, $convert:expr) => {{
            let buf = buffer.clone();
            let cb = level_cb.clone();
            let mut resampler = Resampler::new(input_rate, TARGET_RATE);
            let mut mono: Vec<f32> = Vec::new();
            let mut out: Vec<f32> = Vec::new();
            let mut converted: Vec<f32> = Vec::new();
            let convert = $convert;
            device
                .build_input_stream(
                    &config,
                    move |data: &[$ty], _| {
                        converted.clear();
                        converted.extend(data.iter().map(|&s| convert(s)));
                        process_f32(
                            &converted,
                            channels,
                            &buf,
                            &mut resampler,
                            &mut mono,
                            &mut out,
                            &cb,
                        );
                    },
                    err_fn,
                    None,
                )
                .map_err(|e| format!("Could not open microphone: {e}"))?
        }};
    }

    let stream = match sample_format {
        cpal::SampleFormat::F32 => {
            let buf = buffer.clone();
            let cb = level_cb.clone();
            let mut resampler = Resampler::new(input_rate, TARGET_RATE);
            let mut mono: Vec<f32> = Vec::new();
            let mut out: Vec<f32> = Vec::new();
            device
                .build_input_stream(
                    &config,
                    move |data: &[f32], _| {
                        process_f32(
                            data,
                            channels,
                            &buf,
                            &mut resampler,
                            &mut mono,
                            &mut out,
                            &cb,
                        );
                    },
                    err_fn,
                    None,
                )
                .map_err(|e| format!("Could not open microphone: {e}"))?
        }
        cpal::SampleFormat::F64 => input_stream!(f64, |s: f64| s as f32),
        cpal::SampleFormat::I16 => input_stream!(i16, |s: i16| s as f32 / 32768.0),
        cpal::SampleFormat::I32 => {
            input_stream!(i32, |s: i32| s as f32 / 2_147_483_648.0)
        }
        cpal::SampleFormat::I64 => {
            input_stream!(i64, |s: i64| (s as f64 / 9_223_372_036_854_775_808.0) as f32)
        }
        cpal::SampleFormat::U16 => {
            input_stream!(u16, |s: u16| (s as f32 - 32768.0) / 32768.0)
        }
        cpal::SampleFormat::U32 => {
            input_stream!(u32, |s: u32| (s as f64 - 2_147_483_648.0) as f32 / 2_147_483_648.0)
        }
        cpal::SampleFormat::U64 => input_stream!(u64, |s: u64| {
            ((s as f64 - 9_223_372_036_854_775_808.0) / 9_223_372_036_854_775_808.0) as f32
        }),
        cpal::SampleFormat::I8 => input_stream!(i8, |s: i8| s as f32 / 128.0),
        cpal::SampleFormat::U8 => input_stream!(u8, |s: u8| (s as f32 - 128.0) / 128.0),
        other => return Err(format!("Unsupported microphone sample format: {other:?}")),
    };

    stream
        .play()
        .map_err(|e| format!("Could not start microphone: {e}"))?;

    let wav_path = std::env::temp_dir().join(format!("winwhisper-{}.wav", uuid::Uuid::new_v4().simple()));
    Ok(ActiveCapture {
        stream,
        buffer,
        wav_path,
    })
}

#[allow(clippy::too_many_arguments)]
fn process_f32(
    data: &[f32],
    channels: usize,
    buffer: &Arc<Mutex<Vec<i16>>>,
    resampler: &mut Resampler,
    mono: &mut Vec<f32>,
    out: &mut Vec<f32>,
    level_cb: &Arc<dyn Fn(f32) + Send + Sync>,
) {
    if data.is_empty() || channels == 0 {
        return;
    }
    mono.clear();
    mono.reserve(data.len() / channels + 1);
    let mut sum_sq = 0f32;
    for frame in data.chunks(channels) {
        let mut s = 0f32;
        for &v in frame {
            s += if v.is_finite() { v } else { 0.0 };
        }
        let m = s / frame.len() as f32;
        sum_sq += m * m;
        mono.push(m);
    }
    let rms = (sum_sq / mono.len() as f32).sqrt();
    let level = (rms * 4.0).clamp(0.0, 1.0);
    level_cb(level);

    out.clear();
    resampler.process_into(mono, out);
    if !out.is_empty() {
        if let Ok(mut b) = buffer.lock() {
            b.reserve(out.len());
            for &s in out.iter() {
                b.push((s.clamp(-1.0, 1.0) * 32767.0) as i16);
            }
        }
    }
}

/// Streaming sample-rate converter. When downsampling, a windowed-sinc
/// low-pass filter runs first so high frequencies cannot fold back into the
/// speech band (plain linear interpolation aliases badly, e.g. 48 kHz -> 16 kHz).
struct Resampler {
    in_rate: u32,
    out_rate: u32,
    step: f64,
    pos: f64,
    last: f32,
    has_last: bool,
    fir: Vec<f32>,
    hist: Vec<f32>,
    hist_pos: usize,
    fir_primed: bool,
}

fn lowpass_taps(taps: usize, cutoff: f64) -> Vec<f32> {
    let m = (taps - 1) as f64;
    let mut h = Vec::with_capacity(taps);
    let mut sum = 0.0f64;
    for n in 0..taps {
        let x = n as f64 - m / 2.0;
        let sinc = if x.abs() < 1e-9 {
            2.0 * cutoff
        } else {
            (2.0 * std::f64::consts::PI * cutoff * x).sin()
                / (std::f64::consts::PI * x)
        };
        let w = 0.42
            - 0.5 * (2.0 * std::f64::consts::PI * n as f64 / m).cos()
            + 0.08 * (4.0 * std::f64::consts::PI * n as f64 / m).cos();
        let v = sinc * w;
        h.push(v);
        sum += v;
    }
    h.into_iter().map(|v| (v / sum) as f32).collect()
}

impl Resampler {
    fn new(in_rate: u32, out_rate: u32) -> Self {
        let (fir, hist) = if in_rate > out_rate {
            let taps = 31usize;
            let cutoff = 0.45 * out_rate as f64 / in_rate as f64;
            (lowpass_taps(taps, cutoff), vec![0.0f32; taps])
        } else {
            (Vec::new(), Vec::new())
        };
        Self {
            in_rate,
            out_rate,
            step: in_rate as f64 / out_rate as f64,
            pos: 0.0,
            last: 0.0,
            has_last: false,
            fir,
            hist,
            hist_pos: 0,
            fir_primed: false,
        }
    }

    fn fir_push(&mut self, sample: f32) -> f32 {
        let taps = self.fir.len();
        if !self.fir_primed {
            self.hist.fill(sample);
            self.fir_primed = true;
        }
        self.hist[self.hist_pos] = sample;
        let mut acc = 0f32;
        let mut idx = if self.hist_pos + 1 == taps {
            0
        } else {
            self.hist_pos + 1
        };
        for &coeff in &self.fir {
            acc += coeff * self.hist[idx];
            idx += 1;
            if idx == taps {
                idx = 0;
            }
        }
        self.hist_pos = idx;
        acc
    }

    fn process_into(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if self.in_rate == self.out_rate {
            out.extend_from_slice(input);
            return;
        }
        for &raw in input {
            let sample = if self.fir.is_empty() {
                raw
            } else {
                self.fir_push(raw)
            };
            if !self.has_last {
                self.last = sample;
                self.has_last = true;
                self.pos = 0.0;
            }
            let mut t = self.pos;
            while t < 1.0 {
                out.push(self.last + (sample - self.last) * t as f32);
                t += self.step;
            }
            self.pos = t - 1.0;
            self.last = sample;
        }
    }

    #[cfg(test)]
    fn process(&mut self, input: &[f32]) -> Vec<f32> {
        let mut out = Vec::new();
        self.process_into(input, &mut out);
        out
    }
}

pub fn write_wav(path: &std::path::Path, samples: &[i16], rate: u32) -> std::io::Result<()> {
    let mut f = File::create(path)?;
    let data_size = (samples.len() * 2) as u32;
    let byte_rate = rate * 2;
    f.write_all(b"RIFF")?;
    f.write_all(&(36 + data_size).to_le_bytes())?;
    f.write_all(b"WAVE")?;
    f.write_all(b"fmt ")?;
    f.write_all(&16u32.to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?;
    f.write_all(&rate.to_le_bytes())?;
    f.write_all(&byte_rate.to_le_bytes())?;
    f.write_all(&2u16.to_le_bytes())?;
    f.write_all(&16u16.to_le_bytes())?;
    f.write_all(b"data")?;
    f.write_all(&data_size.to_le_bytes())?;
    let mut bytes = Vec::with_capacity(samples.len() * 2);
    for s in samples {
        bytes.extend_from_slice(&s.to_le_bytes());
    }
    f.write_all(&bytes)?;
    Ok(())
}

pub fn wav_duration_secs(path: &std::path::Path) -> f32 {
    let Ok(bytes) = std::fs::read(path) else {
        return 0.0;
    };
    if bytes.len() < 44 {
        return 0.0;
    }
    let data_len = bytes.len() - 44;
    if let Some(pos) = bytes.windows(4).position(|w| w == b"data") {
        if pos + 8 <= bytes.len() {
            let dl = u32::from_le_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]]) as usize;
            return dl as f32 / 32000.0;
        }
    }
    data_len as f32 / 32000.0
}

#[allow(dead_code)]
pub fn stop_flag_helper(flag: &Arc<AtomicBool>) -> bool {
    flag.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms(samples: &[f32]) -> f32 {
        if samples.is_empty() {
            return 0.0;
        }
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
    }

    #[test]
    fn wav_roundtrip_header() {
        let samples: Vec<i16> = (0..1600).map(|i| (i % 100) as i16).collect();
        let path = std::env::temp_dir().join(format!("wwf-wav-{}.wav", uuid::Uuid::new_v4().simple()));
        write_wav(&path, &samples, 16000).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!(bytes.len(), 44 + samples.len() * 2);
        assert_eq!(wav_duration_secs(&path), 0.1);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn resampler_downsampling_length() {
        let mut r = Resampler::new(48000, 16000);
        let input = vec![0.5f32; 48000];
        let out = r.process(&input);
        assert!((out.len() as i64 - 16000).abs() <= 2);
        assert!(out.iter().all(|&v| (v - 0.5).abs() < 0.01));
    }

    #[test]
    fn resampler_same_rate_passthrough() {
        let mut r = Resampler::new(16000, 16000);
        let input = vec![0.25f32; 10];
        assert_eq!(r.process(&input), input);
    }

    #[test]
    fn resampler_upsampling_length_and_tone() {
        let mut r = Resampler::new(8000, 16000);
        let input: Vec<f32> = (0..8000)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 8000.0).sin())
            .collect();
        let out = r.process(&input);
        assert!((out.len() as i64 - 16000).abs() <= 4, "len {}", out.len());
        assert!((rms(&out) - 0.707).abs() < 0.05);
    }

    #[test]
    fn resampler_suppresses_aliasing_when_downsampling() {
        // 20 kHz tone sampled at 48 kHz must be filtered out before 16 kHz
        // decimation instead of folding back to a 4 kHz whistle.
        let mut r = Resampler::new(48000, 16000);
        let input: Vec<f32> = (0..48000)
            .map(|i| (2.0 * std::f32::consts::PI * 20000.0 * i as f32 / 48000.0).sin())
            .collect();
        let out = r.process(&input);
        let tail = &out[400..];
        assert!(rms(tail) < 0.02, "aliased rms {}", rms(tail));

        // A 1 kHz tone in the passband must survive.
        let mut r2 = Resampler::new(48000, 16000);
        let input2: Vec<f32> = (0..48000)
            .map(|i| (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48000.0).sin())
            .collect();
        let out2 = r2.process(&input2);
        let tail2 = &out2[400..];
        assert!((rms(tail2) - 0.707).abs() < 0.05, "passband rms {}", rms(tail2));
    }

    #[test]
    fn resampler_handles_chunked_input_like_callbacks() {
        let mut whole = Resampler::new(48000, 16000);
        let input: Vec<f32> = (0..4800)
            .map(|i| (2.0 * std::f32::consts::PI * 300.0 * i as f32 / 48000.0).sin())
            .collect();
        let expected = whole.process(&input);
        let mut chunked = Resampler::new(48000, 16000);
        let mut got = Vec::new();
        for chunk in input.chunks(441) {
            got.extend(chunked.process(chunk));
        }
        assert_eq!(got.len(), expected.len());
        for (a, b) in got.iter().zip(expected.iter()) {
            assert!((a - b).abs() < 1e-6);
        }
    }
}
