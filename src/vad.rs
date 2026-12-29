//! Lightweight energy-based speech detection and long-form chunking.
//! No extra model download: 20 ms frames are compared against an adaptive
//! threshold, silence at the edges is trimmed, long internal pauses are
//! shortened, and long recordings are split at the quietest pause near a
//! target chunk length.

pub const SAMPLE_RATE: usize = 16_000;
const FRAME: usize = SAMPLE_RATE / 50; // 20 ms
const MIN_SPEECH_FRAMES: usize = 4; // 80 ms of sound is required
const PAD_FRAMES: usize = 5; // 100 ms kept around speech
const LONG_GAP_FRAMES: usize = 40; // > 800 ms of silence is shortened
const KEPT_GAP_FRAMES: usize = 15; // ... to 300 ms

const CHUNK_TARGET: usize = 20 * SAMPLE_RATE;
const CHUNK_MIN: usize = 8 * SAMPLE_RATE;
const CHUNK_MAX: usize = 28 * SAMPLE_RATE;
const LONG_THRESHOLD: usize = 30 * SAMPLE_RATE;

fn frame_rms(pcm: &[f32], start: usize) -> f32 {
    let end = (start + FRAME).min(pcm.len());
    if end <= start {
        return 0.0;
    }
    let sum: f32 = pcm[start..end].iter().map(|s| s * s).sum();
    (sum / (end - start) as f32).sqrt()
}

/// Remove leading/trailing silence and shorten long internal pauses. Returns
/// an empty vector when the clip contains no speech.
pub fn trim_silence(pcm: &[f32]) -> Vec<f32> {
    if pcm.is_empty() {
        return Vec::new();
    }
    if pcm.len() < FRAME {
        let rms = (pcm.iter().map(|s| s * s).sum::<f32>() / pcm.len() as f32).sqrt();
        return if rms >= 0.002 { pcm.to_vec() } else { Vec::new() };
    }
    let frames = pcm.len() / FRAME;
    let rms: Vec<f32> = (0..frames).map(|i| frame_rms(pcm, i * FRAME)).collect();
    let peak = rms.iter().cloned().fold(0.0f32, f32::max);
    if peak < 0.002 {
        return Vec::new();
    }
    let threshold = (peak * 0.04).max(0.0015);
    let speech: Vec<bool> = rms.iter().map(|&r| r >= threshold).collect();
    let speech_frames = speech.iter().filter(|&&s| s).count();
    if speech_frames < MIN_SPEECH_FRAMES {
        return Vec::new();
    }
    let first = speech.iter().position(|&s| s).unwrap().saturating_sub(PAD_FRAMES);
    let last = (speech.iter().rposition(|&s| s).unwrap() + PAD_FRAMES + 1).min(frames);

    let mut out: Vec<f32> = Vec::with_capacity((last - first) * FRAME);
    let mut i = first;
    while i < last {
        if !speech[i] {
            let mut j = i;
            while j < last && !speech[j] {
                j += 1;
            }
            let gap = j - i;
            if gap > LONG_GAP_FRAMES {
                let keep = KEPT_GAP_FRAMES.min(gap);
                out.extend_from_slice(&pcm[i * FRAME..(i + keep) * FRAME]);
            } else {
                out.extend_from_slice(&pcm[i * FRAME..j * FRAME]);
            }
            i = j;
        } else {
            out.extend_from_slice(&pcm[i * FRAME..(i + 1) * FRAME]);
            i += 1;
        }
    }
    if last == frames {
        out.extend_from_slice(&pcm[frames * FRAME..]);
    }
    out
}

fn find_quiet_cut(pcm: &[f32], target: usize, min: usize, max: usize) -> usize {
    let mut best = target.clamp(min, max);
    let mut best_score = f32::MAX;
    let mut pos = min;
    while pos + FRAME <= max {
        let r = frame_rms(pcm, pos);
        let distance_secs = (pos as f32 - target as f32).abs() / SAMPLE_RATE as f32;
        let score = r + distance_secs * 0.0004;
        if score < best_score {
            best_score = score;
            best = pos + FRAME;
        }
        pos += FRAME;
    }
    best
}

/// Split ranges for long audio. Short clips return a single full range.
pub fn chunk_ranges(pcm: &[f32]) -> Vec<(usize, usize)> {
    if pcm.len() <= LONG_THRESHOLD {
        return vec![(0, pcm.len())];
    }
    let mut ranges = Vec::new();
    let mut start = 0usize;
    while pcm.len() - start > CHUNK_MAX {
        let target = start + CHUNK_TARGET;
        let min = start + CHUNK_MIN;
        let max = (start + CHUNK_MAX).min(pcm.len());
        let cut = find_quiet_cut(pcm, target, min, max);
        if cut <= start {
            break;
        }
        ranges.push((start, cut));
        start = cut;
    }
    if start < pcm.len() {
        ranges.push((start, pcm.len()));
    }
    ranges
}

/// Prepare decoded PCM for transcription. Returns zero chunks when VAD finds
/// no speech, one chunk for normal dictation, or pause-aligned chunks for
/// long recordings.
pub fn prepare_audio(pcm: &[f32], vad: bool, long_form: bool) -> Vec<Vec<f32>> {
    let trimmed = if vad {
        trim_silence(pcm)
    } else {
        pcm.to_vec()
    };
    if trimmed.is_empty() {
        return Vec::new();
    }
    if long_form && trimmed.len() > LONG_THRESHOLD {
        chunk_ranges(&trimmed)
            .into_iter()
            .map(|(s, e)| trimmed[s..e].to_vec())
            .collect()
    } else {
        vec![trimmed]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(secs: f32, hz: f32, amp: f32) -> Vec<f32> {
        let n = (secs * SAMPLE_RATE as f32) as usize;
        (0..n)
            .map(|i| (2.0 * std::f32::consts::PI * hz * i as f32 / SAMPLE_RATE as f32).sin() * amp)
            .collect()
    }

    fn silence(secs: f32) -> Vec<f32> {
        vec![0.0f32; (secs * SAMPLE_RATE as f32) as usize]
    }

    #[test]
    fn silence_is_rejected() {
        assert!(trim_silence(&silence(2.0)).is_empty());
        assert!(trim_silence(&[]).is_empty());
        // Quiet background hiss stays below the speech threshold.
        let hiss: Vec<f32> = (0..SAMPLE_RATE).map(|i| ((i * 7919) % 100) as f32 / 100.0 * 0.002).collect();
        assert!(trim_silence(&hiss).is_empty());
    }

    #[test]
    fn trims_edges_and_shortens_long_pauses() {
        let mut audio = silence(0.5);
        audio.extend(tone(0.6, 440.0, 0.3));
        audio.extend(silence(2.0));
        audio.extend(tone(0.6, 660.0, 0.3));
        audio.extend(silence(0.5));
        let total = audio.len() as f32 / SAMPLE_RATE as f32;
        let out = trim_silence(&audio);
        let out_secs = out.len() as f32 / SAMPLE_RATE as f32;
        assert!(out_secs < total - 1.0, "expected trim, got {out_secs}s of {total}s");
        assert!(out_secs > 1.2, "speech must remain, got {out_secs}s");
        // Both speech bursts survive (energy in the second half is still present).
        let tail = &out[out.len() / 2..];
        let tail_rms = (tail.iter().map(|s| s * s).sum::<f32>() / tail.len() as f32).sqrt();
        assert!(tail_rms > 0.05, "second burst should survive, rms {tail_rms}");
    }

    #[test]
    fn very_short_blips_are_rejected() {
        let mut audio = silence(0.5);
        audio.extend(tone(0.04, 500.0, 0.4));
        audio.extend(silence(0.5));
        assert!(trim_silence(&audio).is_empty());
    }

    #[test]
    fn short_audio_is_one_chunk() {
        let pcm = tone(3.0, 300.0, 0.2);
        let chunks = prepare_audio(&pcm, true, true);
        assert_eq!(chunks.len(), 1);
        assert!(chunks[0].len() <= pcm.len());
        assert!(!chunks[0].is_empty());
    }

    #[test]
    fn long_audio_splits_at_quiet_pauses() {
        let mut pcm = Vec::new();
        // 65 seconds: alternating 1s tone bursts and 1s quiet gaps.
        for i in 0..65 {
            if i % 2 == 0 {
                pcm.extend(tone(1.0, 220.0 + (i % 5) as f32 * 50.0, 0.25));
            } else {
                pcm.extend(silence(1.0));
            }
        }
        let ranges = chunk_ranges(&pcm);
        assert!(ranges.len() >= 3, "expected multiple chunks, got {}", ranges.len());
        assert_eq!(ranges.first().unwrap().0, 0);
        assert_eq!(ranges.last().unwrap().1, pcm.len());
        for pair in ranges.windows(2) {
            assert_eq!(pair[0].1, pair[1].0, "chunks must be contiguous");
        }
        for (s, e) in &ranges {
            let secs = (e - s) as f32 / SAMPLE_RATE as f32;
            assert!(secs <= 28.1, "chunk too long: {secs}s");
            assert!(secs >= 8.0 || *e == pcm.len(), "chunk too short: {secs}s");
        }
        let prepared = prepare_audio(&pcm, false, true);
        assert_eq!(prepared.len(), ranges.len());
        assert_eq!(prepared.iter().map(|c| c.len()).sum::<usize>(), pcm.len());
    }

    #[test]
    fn chunking_can_be_disabled() {
        let pcm = tone(40.0, 200.0, 0.2);
        let prepared = prepare_audio(&pcm, false, false);
        assert_eq!(prepared.len(), 1);
        assert_eq!(prepared[0].len(), pcm.len());
    }
}
