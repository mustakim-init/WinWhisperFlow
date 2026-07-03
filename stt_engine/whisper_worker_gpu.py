import base64
import json
import os
import sys
from pathlib import Path
import numpy as np



SHERPA_MODEL_MAP = {
    "tiny": "sherpa-onnx-whisper-tiny",
    "base": "sherpa-onnx-whisper-base",
    "small": "sherpa-onnx-whisper-small",
    "medium": "sherpa-onnx-whisper-medium",
    "large-v3": "sherpa-onnx-whisper-large-v3",
    "turbo": "sherpa-onnx-whisper-turbo",
}

SAMPLE_RATE = 16000
N_FFT = 400
HOP_LENGTH = 160


def load_config():
    config_path = Path(__file__).with_name("config.json")
    if config_path.exists():
        return json.loads(config_path.read_text(encoding="utf-8-sig"))
    return {}


def write(payload):
    sys.stdout.buffer.write((json.dumps(payload, ensure_ascii=False) + "\n").encode("utf-8"))
    sys.stdout.buffer.flush()


def trim_repetitive_tail(segments):
    if len(segments) < 2:
        return segments
    trimmed = list(segments)
    while len(trimmed) > 1:
        last = trimmed[-1]
        words = last.text.strip().split()
        if len(words) < 4:
            break
        unique_ratio = len(set(w.lower() for w in words)) / len(words)
        if unique_ratio < 0.3:
            trimmed.pop()
            continue
        quarter = max(1, len(words) // 4)
        chunks = [words[i:i+quarter] for i in range(0, len(words), quarter)]
        unique_chunks = len(set(' '.join(c).lower() for c in chunks))
        if unique_chunks <= 1:
            trimmed.pop()
            continue
        break
    return trimmed


def trim_repetitive_text(text):
    words = text.strip().split()
    if len(words) < 8:
        return text
    unique_ratio = len(set(w.lower() for w in words)) / len(words)
    if unique_ratio < 0.3:
        return ""
    quarter = max(1, len(words) // 4)
    chunks = [words[i:i+quarter] for i in range(0, len(words), quarter)]
    unique_chunks = len(set(' '.join(c).lower() for c in chunks))
    if unique_chunks <= 1:
        return ""
    return text


def filter_segments(segments, no_speech_threshold=0.6, log_prob_threshold=-0.8):
    seen = set()
    result = []
    for seg in segments:
        if seg.no_speech_prob is not None and seg.no_speech_prob > no_speech_threshold:
            continue
        if seg.avg_logprob is not None and seg.avg_logprob < log_prob_threshold:
            continue
        text = seg.text.strip()
        text_lower = text.lower()
        if text_lower in seen:
            continue
        seen.add(text_lower)
        result.append(seg)
    return result


# ---------------------------------------------------------------------------
# DML / ONNX path helpers  (imports are deferred inside methods)
# ---------------------------------------------------------------------------

def _find_file(model_dir, pattern):
    matches = list(Path(model_dir).glob(pattern))
    return str(matches[0]) if matches else None


def find_onnx_model_files(model_name):
    models_dir = Path(os.environ.get("WINWHISPER_MODELS_DIR",
                     str(Path(__file__).parent / "models")))
    sherpa_name = SHERPA_MODEL_MAP.get(model_name, model_name)
    model_dir = models_dir / sherpa_name
    prefix = model_name

    encoder = _find_file(model_dir, f"{prefix}-encoder.onnx")
    # Prefer INT8 decoder for CPU execution performance
    decoder = _find_file(model_dir, f"{prefix}-decoder.int8.onnx")
    if not decoder:
        decoder = _find_file(model_dir, f"{prefix}-decoder.onnx")
    tokens = _find_file(model_dir, f"{prefix}-tokens.txt")

    if encoder and decoder and tokens:
        return encoder, decoder, tokens

    encoder = _find_file(model_dir, f"{prefix}-encoder.int8.onnx")
    decoder = _find_file(model_dir, f"{prefix}-decoder.int8.onnx")
    if encoder and decoder and tokens:
        return encoder, decoder, tokens

    raise FileNotFoundError(
        f"ONNX model not found in {model_dir}. "
        "Run: python download_gpu_model.py <model_name>"
    )


def load_tokens(filename):
    tokens = {}
    with open(filename, "r") as f:
        for line in f:
            parts = line.strip().split()
            if len(parts) >= 2:
                tokens[int(parts[1])] = parts[0]
    return tokens


def load_audio(path):
    import soundfile as sf
    data, sr = sf.read(path, always_2d=True, dtype="float32")
    data = data[:, 0]
    if sr != SAMPLE_RATE:
        import librosa
        data = librosa.resample(data, orig_sr=sr, target_sr=SAMPLE_RATE)
    return data, SAMPLE_RATE


def compute_features(audio, sr, n_mels, expected_frames):
    import librosa
    spec = librosa.stft(
        audio, n_fft=N_FFT, hop_length=HOP_LENGTH,
        win_length=N_FFT, window="hann", center=True,
        pad_mode="reflect"
    )
    power = np.abs(spec) ** 2

    mel_basis = librosa.filters.mel(
        sr=SAMPLE_RATE, n_fft=N_FFT, n_mels=n_mels,
        fmin=0, fmax=SAMPLE_RATE / 2,
        htk=True, norm="slaney"
    )
    mel = mel_basis @ power

    log_spec = np.log10(np.clip(mel, a_min=1e-10, a_max=None))
    log_spec = np.maximum(log_spec, log_spec.max(axis=0, keepdims=True) - 8.0)
    mel_norm = (log_spec + 4.0) / 4.0

    T = mel_norm.shape[1]
    if T >= expected_frames:
        mel_norm = mel_norm[:, :expected_frames]
    else:
        mel_norm = np.pad(mel_norm, ((0, 0), (0, expected_frames - T)), mode="constant")

    return mel_norm[np.newaxis, :, :].astype(np.float32)


class WhisperONNXModel:
    def __init__(self, encoder_path, decoder_path, tokens_path, providers):
        import onnxruntime
        session_opts = onnxruntime.SessionOptions()
        session_opts.intra_op_num_threads = int(
            os.environ.get("WINWHISPER_CPU_THREADS", "4")
        )
        # int8 encoder hangs with ORT_ENABLE_ALL on DML (fusion crash);
        # check filename and use BASIC for int8, ALL for fp32.
        encoder_is_int8 = "int8" in os.path.splitext(encoder_path)[0].lower()
        session_opts.graph_optimization_level = (
            onnxruntime.GraphOptimizationLevel.ORT_ENABLE_BASIC if encoder_is_int8
            else onnxruntime.GraphOptimizationLevel.ORT_ENABLE_ALL
        )
        session_opts.enable_mem_pattern = False

        self.encoder = onnxruntime.InferenceSession(
            encoder_path, sess_options=session_opts, providers=providers,
        )

        decoder_opts = onnxruntime.SessionOptions()
        decoder_opts.intra_op_num_threads = session_opts.intra_op_num_threads
        decoder_opts.graph_optimization_level = onnxruntime.GraphOptimizationLevel.ORT_ENABLE_BASIC
        decoder_opts.enable_mem_pattern = True

        # Use CUDA's same provider for decoder (fast), DML stays on CPU (faster per-step).
        # The autoregressive decoder loop benefits from CPU's low latency on DirectML.
        decoder_providers = (
            providers if providers[0] == "CUDAExecutionProvider"
            else ["CPUExecutionProvider"]
        )
        self.decoder = onnxruntime.InferenceSession(
            decoder_path, sess_options=decoder_opts, providers=decoder_providers,
        )
        self._decoder_provider = decoder_providers[0]
        self._decoder_path = decoder_path
        self._decoder_opts = decoder_opts

        meta = self.encoder.get_modelmeta().custom_metadata_map
        self.n_text_layer = int(meta["n_text_layer"])
        self.n_text_ctx = int(meta["n_text_ctx"])
        self.n_text_state = int(meta["n_text_state"])
        self.n_mels = int(meta["n_mels"])
        encoder_input_shape = self.encoder.get_inputs()[0].shape
        mel_frames_val = encoder_input_shape[2] if len(encoder_input_shape) >= 3 else None
        try:
            self.expected_mel_frames = int(mel_frames_val)
        except (ValueError, TypeError):
            self.expected_mel_frames = 3000
        self.sot_id = int(meta["sot"])
        self.eot_id = int(meta["eot"])
        self.translate_id = int(meta["translate"])
        self.transcribe_id = int(meta["transcribe"])
        self.no_timestamps_id = int(meta["no_timestamps"])
        self.no_speech_id = int(meta["no_speech"])
        self.blank_id = int(meta["blank_id"])

        self.sot_sequence = list(
            map(int, meta.get("sot_sequence", "").split(","))
        )
        self.sot_sequence.append(self.no_timestamps_id)

        self.lang2id = {}
        all_lang_tokens = list(
            map(int, meta.get("all_language_tokens", "").split(","))
        )
        all_lang_codes = meta.get("all_language_codes", "").split(",")
        if len(all_lang_tokens) == len(all_lang_codes):
            self.lang2id = dict(zip(all_lang_codes, all_lang_tokens))

        self.tokens = load_tokens(tokens_path)

    def warmup(self):
        """Run one full decode step to verify the decoder actually works on
        its assigned provider. DML is always CPU (verified via benchmark —
        faster and crash-free). CUDA decoder is unverified in production;
        if it fails at runtime, fall back to CPU permanently for this session.
        """
        dummy = np.zeros(SAMPLE_RATE, dtype=np.float32)
        mel = compute_features(dummy, SAMPLE_RATE, self.n_mels, self.expected_mel_frames)
        cross_k, cross_v = self.run_encoder(mel)
        sot_seq = list(self.sot_sequence)
        tokens = np.array([sot_seq], dtype=np.int64)
        k_cache = np.zeros((self.n_text_layer, 1, self.n_text_ctx,
                            self.n_text_state), dtype=np.float32)
        v_cache = np.zeros((self.n_text_layer, 1, self.n_text_ctx,
                            self.n_text_state), dtype=np.float32)

        try:
            self.run_decoder(tokens, k_cache, v_cache, cross_k, cross_v,
                              np.zeros(1, dtype=np.int64))
            sys.stderr.write(f"INFO: Decoder verified on {self._decoder_provider}\n")
            sys.stderr.flush()
        except Exception as warmup_err:
            if self._decoder_provider == "CPUExecutionProvider":
                raise
            sys.stderr.write(
                f"WARN: Decoder on {self._decoder_provider} failed at runtime "
                f"({warmup_err}). Falling back to CPUExecutionProvider.\n"
            )
            sys.stderr.flush()
            self.decoder = onnxruntime.InferenceSession(
                self._decoder_path,
                sess_options=self._decoder_opts,
                providers=["CPUExecutionProvider"],
            )
            self._decoder_provider = "CPUExecutionProvider"
            self.run_decoder(tokens, k_cache, v_cache, cross_k, cross_v,
                              np.zeros(1, dtype=np.int64))

    def run_encoder(self, mel):
        outputs = self.encoder.run(None,
            {self.encoder.get_inputs()[0].name: mel})
        return outputs[0], outputs[1]

    def run_decoder(self, tokens, k_cache, v_cache, cross_k, cross_v, offset):
        logits, k_cache, v_cache = self.decoder.run(None, {
            self.decoder.get_inputs()[0].name: tokens,
            self.decoder.get_inputs()[1].name: k_cache,
            self.decoder.get_inputs()[2].name: v_cache,
            self.decoder.get_inputs()[3].name: cross_k,
            self.decoder.get_inputs()[4].name: cross_v,
            self.decoder.get_inputs()[5].name: offset,
        })
        return logits, k_cache, v_cache

    def suppress_tokens(self, logits, is_initial):
        if is_initial:
            logits[self.eot_id] = float("-inf")
            logits[self.blank_id] = float("-inf")
        logits[self.no_timestamps_id] = float("-inf")
        logits[self.sot_id] = float("-inf")
        logits[self.no_speech_id] = float("-inf")
        logits[self.translate_id] = float("-inf")

    def _decode_tokens(self, results):
        raw = b""
        for tid in results:
            token_str = self.tokens.get(tid, "")
            if token_str:
                try:
                    raw += base64.b64decode(token_str)
                except Exception:
                    pass
        return raw.decode("utf-8", errors="replace").strip()

    def _transcribe_chunk(self, audio, language):
        mel = compute_features(audio, SAMPLE_RATE, self.n_mels, self.expected_mel_frames)
        cross_k, cross_v = self.run_encoder(mel)

        sot_seq = list(self.sot_sequence)
        if language in self.lang2id:
            sot_seq[1] = self.lang2id[language]

        tokens = np.array([sot_seq], dtype=np.int64)
        k_cache = np.zeros((self.n_text_layer, 1, self.n_text_ctx,
                            self.n_text_state), dtype=np.float32)
        v_cache = np.zeros((self.n_text_layer, 1, self.n_text_ctx,
                            self.n_text_state), dtype=np.float32)
        offset = np.array([len(sot_seq)], dtype=np.int64)

        logits, k_cache, v_cache = self.run_decoder(
            tokens, k_cache, v_cache, cross_k, cross_v,
            np.zeros(1, dtype=np.int64),
        )
        logits_vec = logits[0, -1].copy()
        self.suppress_tokens(logits_vec, is_initial=True)
        next_token = int(logits_vec.argmax())

        results = []
        for _ in range(self.n_text_ctx - offset[0].item()):
            if next_token == self.eot_id:
                break
            results.append(next_token)
            tok_in = np.array([[next_token]], dtype=np.int64)
            logits, k_cache, v_cache = self.run_decoder(
                tok_in, k_cache, v_cache, cross_k, cross_v, offset,
            )
            offset += 1
            logits_vec = logits[0, -1].copy()
            self.suppress_tokens(logits_vec, is_initial=False)
            next_token = int(logits_vec.argmax())

        return self._decode_tokens(results)

    def _merge_text(self, prev_text, curr_text):
        prev_words = prev_text.split()
        curr_words = curr_text.split()
        if not prev_words or not curr_words:
            return (prev_text + " " + curr_text).strip()
        # Normalize for comparison: lowercase, strip punctuation
        def norm(w):
            return w.lower().strip(""".,!?;:-'"()[]{}""")
        max_overlap = min(len(curr_words), len(prev_words), 8)
        for n in range(max_overlap, 0, -1):
            tail = [norm(w) for w in prev_words[-n:]]
            head = [norm(w) for w in curr_words[:n]]
            if tail == head:
                return " ".join(prev_words + curr_words[n:])
        return prev_text + " " + curr_text

    def transcribe(self, audio_path, language="en",
                   no_speech_threshold=0.72, log_prob_threshold=-0.8):
        audio, sr = load_audio(audio_path)

        CHUNK_SAMPLES = self.expected_mel_frames * HOP_LENGTH
        OVERLAP_SAMPLES = int(1.5 * SAMPLE_RATE)
        STRIDE = CHUNK_SAMPLES - OVERLAP_SAMPLES

        if len(audio) <= CHUNK_SAMPLES:
            return self._transcribe_chunk(audio, language)

        texts = []
        for start in range(0, len(audio), STRIDE):
            end = min(start + CHUNK_SAMPLES, len(audio))
            chunk = audio[start:end]
            if len(chunk) < CHUNK_SAMPLES:
                chunk = np.pad(chunk, (0, CHUNK_SAMPLES - len(chunk)))
            texts.append(self._transcribe_chunk(chunk, language))

        result = texts[0]
        for i in range(1, len(texts)):
            result = self._merge_text(result, texts[i])

        return result


def main():
    config = load_config()
    model_name = os.environ.get("WINWHISPER_MODEL", config.get("model", "small"))
    device = os.environ.get("WINWHISPER_DEVICE", config.get("device", "cpu"))
    compute_type = os.environ.get("WINWHISPER_COMPUTE", config.get("compute_type", "float16"))
    cpu_threads = int(os.environ.get("WINWHISPER_CPU_THREADS", config.get("cpu_threads", 4)))
    num_workers = int(os.environ.get("WINWHISPER_NUM_WORKERS", config.get("num_workers", 1)))
    beam_size = int(os.environ.get("WINWHISPER_BEAM_SIZE", config.get("beam_size", 1)))
    vad_filter = os.environ.get("WINWHISPER_VAD_FILTER", str(config.get("vad_filter", False))).lower() in ("1", "true")
    vad_min_silence = int(os.environ.get("WINWHISPER_VAD_MIN_SILENCE", str(config.get("vad_min_silence_duration_ms", 300))))
    no_speech_threshold = float(os.environ.get("WINWHISPER_NO_SPEECH_THRESHOLD", str(config.get("no_speech_threshold", 0.45))))
    log_prob_threshold = float(os.environ.get("WINWHISPER_LOG_PROB_THRESHOLD", str(config.get("log_prob_threshold", -0.8))))

    # CUDA / CPU path — faster-whisper
    if device in ("cuda", "cpu"):
        from faster_whisper import WhisperModel
        model = WhisperModel(
            model_name,
            device=device,
            compute_type=compute_type,
            cpu_threads=cpu_threads,
            num_workers=num_workers,
        )
        write({
            "ready": True,
            "model": model_name,
            "device": device,
            "compute_type": compute_type,
            "cpu_threads": cpu_threads,
            "num_workers": num_workers,
            "beam_size": beam_size,
        })

        for line in sys.stdin:
            try:
                request = json.loads(line)
                req_type = request.get("type")
                if req_type == "ping":
                    write({"pong": True})
                    continue
                elif req_type != "transcribe":
                    write({"error": "Unsupported request type"})
                    continue

                audio_path = request["audio_path"]
                language = request.get("language")
                if not language:
                    language = None
                file_mode = request.get("file_mode", False)
                req_beam_size = request.get("beam_size")
                req_temperature = request.get("temperature")
                req_vad_filter = request.get("vad_filter")
                req_no_speech = request.get("no_speech_threshold")
                req_log_prob = request.get("log_prob_threshold")

                # Per-request overrides
                if req_vad_filter is not None:
                    use_vad = str(req_vad_filter).lower() in ("1", "true")
                elif file_mode:
                    use_vad = False
                else:
                    use_vad = vad_filter

                use_no_speech = float(req_no_speech) if req_no_speech is not None else no_speech_threshold
                use_log_prob = float(req_log_prob) if req_log_prob is not None else log_prob_threshold
                use_temperature = float(req_temperature) if req_temperature is not None else 0
                use_word_timestamps = False
                use_beam = int(req_beam_size) if req_beam_size is not None else beam_size

                transcribe_kwargs = dict(
                    audio=audio_path,
                    language=language,
                    beam_size=use_beam,
                    vad_filter=use_vad,
                    vad_parameters={"min_silence_duration_ms": vad_min_silence},
                    condition_on_previous_text=False,
                    temperature=use_temperature,
                    word_timestamps=use_word_timestamps,
                    no_speech_threshold=use_no_speech,
                    log_prob_threshold=use_log_prob,
                )

                # Generic pass-through for remaining per-request keys
                for key in ('best_of', 'patience', 'repetition_penalty', 'length_penalty',
                            'no_repeat_ngram_size', 'compression_ratio_threshold',
                            'prompt_reset_on_temperature', 'condition_on_previous_text',
                            'hallucination_silence_threshold', 'hotwords',
                            'suppress_blank', 'without_timestamps', 'word_timestamps',
                            'initial_prompt', 'prefix', 'clip_timestamps', 'multilingual',
                            'max_new_tokens', 'chunk_length', 'language_detection_threshold',
                            'language_detection_segments'):
                    if key in request and request[key] is not None:
                        transcribe_kwargs[key] = request[key]

                segments, info = model.transcribe(**transcribe_kwargs)
                segment_list = []
                for i, segment in enumerate(segments):
                    segment_list.append(segment)
                    if i > 0 and i % 10 == 0:
                        write({"type": "heartbeat", "segments_decoded": i})

                if not file_mode:
                    segment_list = filter_segments(segment_list, use_no_speech, use_log_prob)
                segment_list = trim_repetitive_tail(segment_list)

                text = "".join(segment.text for segment in segment_list).strip()
                avg_log_values = [
                    segment.avg_logprob
                    for segment in segment_list
                    if getattr(segment, "avg_logprob", None) is not None
                ]
                no_speech_values = [
                    segment.no_speech_prob
                    for segment in segment_list
                    if getattr(segment, "no_speech_prob", None) is not None
                ]
                write({
                    "text": text,
                    "language": info.language,
                    "language_probability": info.language_probability,
                    "segment_count": len(segment_list),
                    "avg_log_probability": sum(avg_log_values) / len(avg_log_values) if avg_log_values else None,
                    "no_speech_probability": max(no_speech_values) if no_speech_values else None,
                })
            except Exception as exc:
                write({"error": str(exc)})

    # DML path — onnxruntime with DirectML
    elif device == "dml":
        import onnxruntime
        available = onnxruntime.get_available_providers()

        if "DmlExecutionProvider" not in available:
            write({
                "ready": False,
                "error": "DmlExecutionProvider not available. Install onnxruntime-directml.",
            })
            sys.exit(1)

        providers = ["DmlExecutionProvider", "CPUExecutionProvider"]
        try:
            encoder_path, decoder_path, tokens_path = find_onnx_model_files(model_name)
        except FileNotFoundError as exc:
            write({"ready": False, "error": str(exc)})
            sys.exit(1)

        model = WhisperONNXModel(encoder_path, decoder_path, tokens_path, providers)
        model.warmup()
        write({
            "ready": True,
            "model": model_name,
            "device": "DmlExecutionProvider",
            "decoder_provider": model._decoder_provider,
            "compute_type": "float16",
        })

        for line in sys.stdin:
            try:
                request = json.loads(line)
                req_type = request.get("type")
                if req_type == "ping":
                    write({"pong": True})
                    continue
                elif req_type != "transcribe":
                    write({"error": "Unsupported request type"})
                    continue

                audio_path = request["audio_path"]
                language = request.get("language")
                if not language:
                    language = None
                file_mode = request.get("file_mode", False)

                use_nst = float(request.get("no_speech_threshold")) if request.get("no_speech_threshold") is not None else no_speech_threshold
                use_lpt = float(request.get("log_prob_threshold")) if request.get("log_prob_threshold") is not None else log_prob_threshold

                # Run transcription with a background heartbeat thread
                import threading as _threading
                _heartbeat_stop = _threading.Event()

                def _heartbeat():
                    while not _heartbeat_stop.is_set():
                        _heartbeat_stop.wait(15)
                        if not _heartbeat_stop.is_set():
                            write({"type": "heartbeat", "status": "transcribing"})

                _hb = _threading.Thread(target=_heartbeat, daemon=True)
                _hb.start()
                try:
                    text = model.transcribe(
                        audio_path, language,
                        no_speech_threshold=use_nst,
                        log_prob_threshold=use_lpt,
                    )
                finally:
                    _heartbeat_stop.set()

                text = trim_repetitive_text(text)

                write({
                    "text": text,
                    "language": language,
                    "language_probability": 1.0,
                    "segment_count": 1,
                    "avg_log_probability": None,
                    "no_speech_probability": None if text else 1.0,
                })
            except Exception as exc:
                write({"error": str(exc)})


if __name__ == "__main__":
    main()
