//! Vocal separation with UVR-MDX-NET-Voc_FT (ONNX), ported from the UVR /
//! Voicebox reference pipeline. Runs in-process with ONNX Runtime via `ort`.
//! No Python, no PyTorch.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use ndarray::Array4;
use ort::session::Session;
use ort::value::Tensor;
use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

pub const MODEL_RATE: u32 = 44100;
pub const N_FFT: usize = 7680;
pub const HOP: usize = 1024;
pub const DIM_F: usize = 3072;
pub const DIM_T: usize = 256;
pub const BINS: usize = N_FFT / 2 + 1;
/// Voc_FT's output runs slightly quiet; UVR scales it by this.
pub const COMPENSATE: f32 = 1.021;
/// Samples per model pass: HOP * (DIM_T - 1).
pub const CHUNK: usize = HOP * (DIM_T - 1);
pub const TRIM: usize = N_FFT / 2;
/// New samples produced per pass after keeping only the centre.
pub const GEN: usize = CHUNK - 2 * TRIM;
const PLANE: usize = DIM_F * DIM_T;

/// Periodic Hann window, same as torch.hann_window(N_FFT, periodic=True).
pub fn hann_window(n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / n as f32).cos())
        .collect()
}

/// Locate and load the ONNX Runtime shared library, once per process.
fn ensure_runtime() -> Result<&'static ort::environment::Environment, String> {
    static ENV: OnceLock<Result<ort::environment::Environment, String>> = OnceLock::new();
    let env = ENV.get_or_init(|| {
        let dll_name = format!(
            "{}onnxruntime{}",
            std::env::consts::DLL_PREFIX,
            std::env::consts::DLL_SUFFIX
        );
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Ok(p) = std::env::var("ORT_DYLIB_PATH") {
            let p = PathBuf::from(p);
            if p.is_dir() {
                candidates.push(p.join(&dll_name));
            } else {
                candidates.push(p);
            }
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join(&dll_name));
                candidates.push(dir.join("runtime").join(&dll_name));
            }
        }
        candidates.push(crate::paths::app_data_root().join(&dll_name));
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let tools = PathBuf::from(&local).join("WinWhisperFlow").join("tools").join("ort");
            candidates.push(tools.join(&dll_name));
            candidates.push(
                tools
                    .join("onnxruntime-win-x64-1.32.0")
                    .join("lib")
                    .join(&dll_name),
            );
        }
        for dir in ["/usr/local/lib", "/usr/lib", "/opt/homebrew/lib"] {
            candidates.push(PathBuf::from(dir).join(&dll_name));
        }
        let mut last_err = format!("{dll_name} was not found");
        for path in candidates {
            if !path.is_file() {
                continue;
            }
            match ort::init_from(&path)
                .map_err(|e| e.to_string())
                .and_then(|b| b.build().map_err(|e| e.to_string()))
            {
                Ok(env) => return Ok(env),
                Err(e) => last_err = format!("{}: {e}", path.display()),
            }
        }
        Err(format!(
            "The vocal separator engine could not start (ONNX Runtime problem: {last_err}). Reinstall the app."
        ))
    });
    env.as_ref().map_err(|e| e.clone())
}

/// Separator model loaded in memory.
pub struct VocalSeparator {
    session: Session,
    hann: Vec<f32>,
    r2c: Arc<dyn RealToComplex<f32>>,
    c2r: Arc<dyn ComplexToReal<f32>>,
}

impl VocalSeparator {
    pub fn load(model_path: &Path, threads: usize) -> Result<Self, String> {
        if !model_path.is_file() {
            return Err(
                "The vocal separator model is not downloaded. Download it from the Models page."
                    .into(),
            );
        }
        let env = ensure_runtime()?;
        let mut builder = Session::builder(env)
            .map_err(|e| format!("Could not start ONNX Runtime: {e}"))?
            .with_intra_threads(threads.clamp(1, 16))
            .map_err(|e| format!("Could not configure ONNX Runtime: {e}"))?;
        let session = builder
            .commit_from_file(model_path)
            .map_err(|e| format!("Could not load the vocal separator model: {e}"))?;
        let mut planner = RealFftPlanner::<f32>::new();
        let r2c = planner.plan_fft_forward(N_FFT);
        let c2r = planner.plan_fft_inverse(N_FFT);
        Ok(Self {
            session,
            hann: hann_window(N_FFT),
            r2c,
            c2r,
        })
    }

    /// Vocals for one (CHUNK) stereo chunk.
    fn vocals(&mut self, left: &[f32], right: &[f32]) -> Result<(Vec<f32>, Vec<f32>), String> {
        let spec = stft(&self.r2c, &self.hann, left, right)?;
        let input = Array4::from_shape_vec((1, 4, DIM_F, DIM_T), spec)
            .map_err(|e| format!("Input tensor failed: {e}"))?;
        let tensor = Tensor::from_array(input).map_err(|e| format!("Input tensor failed: {e}"))?;
        let outputs = self
            .session
            .run(ort::inputs![tensor])
            .map_err(|e| format!("Vocal separation failed: {e}"))?;
        let (shape, data) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| format!("Unexpected model output: {e}"))?;
        let expected = 4 * DIM_F * DIM_T;
        if data.len() != expected {
            return Err(format!(
                "Unexpected model output shape {shape:?} (expected {expected} values)"
            ));
        }
        let (mut vl, mut vr) = istft(&self.c2r, &self.hann, data)?;
        for v in vl.iter_mut().chain(vr.iter_mut()) {
            *v *= COMPENSATE;
        }
        Ok((vl, vr))
    }
}

/// STFT of one stereo chunk: returns the [1, 4, DIM_F, DIM_T] model input
/// (left re, left im, right re, right im; lowest DIM_F bins).
fn stft(
    r2c: &Arc<dyn RealToComplex<f32>>,
    hann: &[f32],
    left: &[f32],
    right: &[f32],
) -> Result<Vec<f32>, String> {
    debug_assert_eq!(left.len(), CHUNK);
    debug_assert_eq!(right.len(), CHUNK);
    let mut spec = vec![0f32; 4 * PLANE];
    let (left_spec, right_spec) = spec.split_at_mut(2 * PLANE);
    std::thread::scope(|scope| -> Result<(), String> {
        let l_plan = r2c.clone();
        let l_handle = scope.spawn(move || stft_channel(&*l_plan, hann, left, left_spec));
        let r = stft_channel(&**r2c, hann, right, right_spec);
        let l = l_handle
            .join()
            .unwrap_or_else(|_| Err("Spectrogram thread failed.".into()));
        l?;
        r
    })?;
    Ok(spec)
}

fn stft_channel(
    r2c: &dyn RealToComplex<f32>,
    hann: &[f32],
    samples: &[f32],
    out: &mut [f32],
) -> Result<(), String> {
    let mut input = r2c.make_input_vec();
    let mut output = r2c.make_output_vec();
    let mut scratch = r2c.make_scratch_vec();
    let padded = reflect_pad_center(samples);
    for t in 0..DIM_T {
        let start = t * HOP;
        for i in 0..N_FFT {
            input[i] = padded[start + i] * hann[i];
        }
        r2c.process_with_scratch(&mut input, &mut output, &mut scratch)
            .map_err(|e| format!("Spectrogram failed: {e}"))?;
        for f in 0..DIM_F {
            out[f * DIM_T + t] = output[f].re;
            out[PLANE + f * DIM_T + t] = output[f].im;
        }
    }
    Ok(())
}

/// Inverse STFT of the [1, 4, DIM_F, DIM_T] spectrum for one channel pair.
/// Returns (left, right), each CHUNK samples.
fn istft(
    c2r: &Arc<dyn ComplexToReal<f32>>,
    hann: &[f32],
    spec: &[f32],
) -> Result<(Vec<f32>, Vec<f32>), String> {
    let (l_re, rest) = spec.split_at(PLANE);
    let (l_im, rest) = rest.split_at(PLANE);
    let (r_re, r_im) = rest.split_at(PLANE);
    std::thread::scope(|scope| -> Result<(Vec<f32>, Vec<f32>), String> {
        let l_plan = c2r.clone();
        let l_handle = scope.spawn(move || istft_channel(&*l_plan, hann, l_re, l_im));
        let r = istft_channel(&**c2r, hann, r_re, r_im);
        let l = l_handle
            .join()
            .unwrap_or_else(|_| Err("Waveform rebuild thread failed.".into()));
        Ok((l?, r?))
    })
}

fn istft_channel(
    c2r: &dyn ComplexToReal<f32>,
    hann: &[f32],
    re: &[f32],
    im: &[f32],
) -> Result<Vec<f32>, String> {
    let mut spectrum = c2r.make_input_vec();
    let mut frame = c2r.make_output_vec();
    let mut scratch = c2r.make_scratch_vec();
    let total = HOP * (DIM_T - 1) + N_FFT;
    let mut raw = vec![0f32; total];
    let mut env = vec![0f32; total];
    // realfft's inverse is unnormalised; torch.fft.irfft divides by N_FFT.
    let scale = 1.0 / N_FFT as f32;
    for t in 0..DIM_T {
        for f in 0..DIM_F {
            spectrum[f] = Complex32::new(re[f * DIM_T + t], im[f * DIM_T + t]);
        }
        // Bins above DIM_F are not produced by the model. They (and the
        // imaginary parts of DC/Nyquist) must be reset every frame because the
        // inverse FFT may clobber its input buffer.
        for bin in DIM_F..BINS {
            spectrum[bin] = Complex32::new(0.0, 0.0);
        }
        spectrum[0].im = 0.0;
        spectrum[BINS - 1].im = 0.0;
        c2r.process_with_scratch(&mut spectrum, &mut frame, &mut scratch)
            .map_err(|e| format!("Waveform rebuild failed: {e}"))?;
        let start = t * HOP;
        for i in 0..N_FFT {
            let w = hann[i];
            raw[start + i] += frame[i] * scale * w;
            env[start + i] += w * w;
        }
    }
    let mut dst = vec![0f32; CHUNK];
    for i in 0..CHUNK {
        let idx = i + TRIM;
        let e = env[idx];
        dst[i] = if e > 1e-11 { raw[idx] / e } else { 0.0 };
    }
    Ok(dst)
}

/// torch.stft(center=True) padding: reflect N_FFT/2 samples on both sides.
fn reflect_pad_center(samples: &[f32]) -> Vec<f32> {
    let n = samples.len();
    let pad = TRIM;
    let mut out = Vec::with_capacity(n + 2 * pad);
    for i in 0..pad {
        out.push(samples[pad - i]);
    }
    out.extend_from_slice(samples);
    for i in 0..pad {
        out.push(samples[n - 2 - i]);
    }
    out
}

/// Separate vocals from a 44.1 kHz stereo track (planar L/R).
/// Returns vocal (left, right) of the same length.
pub fn separate(
    separator: &mut VocalSeparator,
    left: &[f32],
    right: &[f32],
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<(Vec<f32>, Vec<f32>), String> {
    let total = left.len().min(right.len());
    let mut out_l: Vec<f32> = Vec::with_capacity(total);
    let mut out_r: Vec<f32> = Vec::with_capacity(total);
    // Lead-in of TRIM zeros so the first kept sample sits at the chunk centre.
    let mut buf_l: Vec<f32> = vec![0.0; TRIM];
    let mut buf_r: Vec<f32> = vec![0.0; TRIM];
    let mut done = 0usize;
    let mut read_pos = 0usize;
    let mut eof = false;
    while done < total {
        if cancel.load(Ordering::SeqCst) {
            return Err("Cancelled".into());
        }
        let need = CHUNK.saturating_sub(buf_l.len());
        if need > 0 && !eof {
            let avail = total - read_pos;
            let take = avail.min(need);
            buf_l.extend_from_slice(&left[read_pos..read_pos + take]);
            buf_r.extend_from_slice(&right[read_pos..read_pos + take]);
            read_pos += take;
            if take < need {
                eof = true;
            }
        }
        if buf_l.len() < CHUNK {
            buf_l.resize(CHUNK, 0.0);
            buf_r.resize(CHUNK, 0.0);
        }
        let (voc_l, voc_r) = separator.vocals(&buf_l, &buf_r)?;
        let keep = GEN.min(total - done);
        out_l.extend_from_slice(&voc_l[TRIM..TRIM + keep]);
        out_r.extend_from_slice(&voc_r[TRIM..TRIM + keep]);
        done += keep;
        buf_l.drain(..GEN);
        buf_r.drain(..GEN);
        progress((done as f32 / total.max(1) as f32).min(1.0));
    }
    Ok((out_l, out_r))
}

/// True when the separator runtime can be located on this machine.
pub fn runtime_available() -> bool {
    ensure_runtime().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plans() -> (Arc<dyn RealToComplex<f32>>, Arc<dyn ComplexToReal<f32>>) {
        let mut planner = RealFftPlanner::<f32>::new();
        (
            planner.plan_fft_forward(N_FFT),
            planner.plan_fft_inverse(N_FFT),
        )
    }

    #[test]
    fn hann_is_periodic() {
        let w = hann_window(N_FFT);
        assert_eq!(w.len(), N_FFT);
        assert!(w[0].abs() < 1e-6);
        assert!((w[N_FFT / 2] - 1.0).abs() < 1e-4);
        assert!(w[N_FFT - 1] > 0.0);
    }

    #[test]
    fn chunk_constants_match_reference() {
        assert_eq!(CHUNK, 261_120);
        assert_eq!(TRIM, 3_840);
        assert_eq!(GEN, 253_440);
        assert_eq!(BINS, 3_841);
    }

    #[test]
    fn stft_istft_round_trip() {
        // Pure math test of the STFT -> identity spectrum -> iSTFT path.
        let hann = hann_window(N_FFT);
        let (r2c, c2r) = plans();
        let left: Vec<f32> = (0..CHUNK)
            .map(|i| {
                let x = i as f32 / MODEL_RATE as f32;
                (2.0 * std::f32::consts::PI * 220.0 * x).sin() * 0.4
                    + (2.0 * std::f32::consts::PI * 1300.0 * x).sin() * 0.2
            })
            .collect();
        let right: Vec<f32> = (0..CHUNK)
            .map(|i| {
                let x = i as f32 / MODEL_RATE as f32;
                (2.0 * std::f32::consts::PI * 330.0 * x).sin() * 0.3
            })
            .collect();
        let spec = stft(&r2c, &hann, &left, &right).unwrap();
        assert_eq!(spec.len(), 4 * DIM_F * DIM_T);
        let (rl, rr) = istft(&c2r, &hann, &spec).unwrap();
        let mut max_err_l = 0f32;
        let mut max_err_r = 0f32;
        for i in TRIM..CHUNK - TRIM {
            max_err_l = max_err_l.max((rl[i] - left[i]).abs());
            max_err_r = max_err_r.max((rr[i] - right[i]).abs());
        }
        assert!(max_err_l < 1e-3, "left max err {max_err_l}");
        assert!(max_err_r < 1e-3, "right max err {max_err_r}");
    }

    #[test]
    fn reflect_pad_matches_torch_reflect() {
        let x: Vec<f32> = (0..CHUNK as u32).map(|i| i as f32).collect();
        let p = reflect_pad_center(&x);
        assert_eq!(p.len(), CHUNK + N_FFT);
        // Torch reflect: padded[0] = x[TRIM], padded[TRIM] = x[0].
        assert_eq!(p[0], x[TRIM]);
        assert_eq!(p[TRIM], x[0]);
        assert_eq!(p[TRIM + CHUNK - 1], x[CHUNK - 1]);
        assert_eq!(p[TRIM + CHUNK], x[CHUNK - 2]);
    }
}
