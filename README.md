<div align="center">

<img src="Icon.png" width="72" alt="WinWhisper Flow icon" />

# WinWhisper Flow

**Local, private speech-to-text for Windows.**
Dictate anywhere on your PC — no internet connection, no cloud API, no data leaving your machine.

[![Rust](https://img.shields.io/badge/Rust-1.85%2B-000000?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![GPUI](https://img.shields.io/badge/UI-GPUI-4A90D9)](https://www.gpui.rs/)
[![Platform](https://img.shields.io/badge/Platform-Windows%2011-0078D4?logo=windows&logoColor=white)](#download)
[![License](https://img.shields.io/badge/License-Non--Commercial%20%2F%20Commercial-blue)](LICENSE)
[![Release](https://img.shields.io/github/v/release/mustakim-init/WinWhisperFlow?include_prereleases)](https://github.com/mustakim-init/WinWhisperFlow/releases)

[Download](#download) · [Documentation](docs/README.md) · [Features](#features) · [Contributing](CONTRIBUTING.md) · [Report a Bug](https://github.com/mustakim-init/WinWhisperFlow/issues/new)

</div>

---

## What is WinWhisper Flow?

WinWhisper Flow is a **local alternative to cloud dictation tools** like Wispr Flow, Windows Voice Access, or browser-based speech APIs. Press a hotkey, speak, and your words are typed into whatever app has focus.

The whole app is one small native Rust program. The UI is drawn with GPUI and [GPUI Kit](https://gpui-kit.com/) (buttons, switches, menus, themes). Speech recognition runs in the same process with [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp) (Whisper, Parakeet, Moonshine, Canary and SenseVoice GGUF models). Audio and video files are decoded with Symphonia and resampled with Rubato. There is no Python, no .NET, no Electron, no WebView2, no FFmpeg, and no child process.

No audio, transcript, or telemetry is ever sent off your device.

## Features

| | |
|---|---|
| 🔒 **100% offline** | Speech recognition runs in-process with Whisper. No account, no API key, no network at inference time. |
| ⚡ **GPU acceleration** | Runs the speech model on your graphics card via CUDA (NVIDIA) or Vulkan (AMD / Intel / NVIDIA), with automatic CPU fallback. Toggle it in Settings → System. |
| 🎙️ **Live dictation** | Press a global hotkey anywhere in Windows and speak — text is transcribed and pasted into the focused app. Toggle, hold-to-talk, or hold-or-tap modes; extra Paste Last and Cancel shortcuts. |
| 🧹 **Text cleanup & vocabulary** | Removes filler words, applies spoken punctuation ("comma", "new line"), fixes English capitalisation, and learns your word replacements. Optional trailing space and auto-submit. |
| 📁 **File transcription** | Drop in audio or video files (WAV, MP3, FLAC, OGG, M4A, AAC, AIFF, MP4, MKV, MOV, M4V) with progress and cancel. |
| 🎵 **Song lyrics** | The Music tab splits vocals from the music with a local MDX-Net model (ONNX Runtime, no PyTorch) and then transcribes the lyrics. |
| 📱 **Phone mic** | Turn your phone into a wireless microphone over your local network — scan a QR code, no app install needed. |
| 🧠 **Multiple models** | Whisper (Tiny to Large V3) plus Parakeet, Moonshine, Canary and SenseVoice families (GGUF Q8_0) — the same catalog Handy offers — downloaded from Hugging Face with checksum checks, resumable downloads, mirror/proxy support, Verify / Repair, and custom GGUF import. |
| 🎚️ **Smart capture** | Silence is trimmed (VAD), long recordings are split at pauses, and an optional warm microphone keeps a short pre-roll so the first word is not clipped. |
| 🚀 **First-run setup** | A short wizard checks your microphone, picks your language, and recommends the best model for your computer. |
| 🌙 **Low idle memory** | The model unloads after a set idle time and reloads on the next use. |
| ✍️ **Captures** | Every transcription is saved to a searchable, paginated history with starred favourites, optional saved audio playback, retention limits, and edit/copy/delete. |
| 🎨 **Clean desktop UI** | GPUI Kit components, deep sidebar with a raised panel, restrained charcoal accent with a single blue highlight, and a small floating status pill, in dark and light themes. |

## How it works

```
┌──────────────────────────────────────────────┐
│        GPUI window (Rust, in-process)        │
│  Dictate · Captures · Phone · Models · ...   │
└───────────────────────┬──────────────────────┘
                        │ service layer (threads + events)
┌───────────────────────┴──────────────────────┐
│  Audio capture (WASAPI) · Global hotkey hook │
│  Phone mic server (local HTTP + QR code)     │
│  transcribe.cpp (GGUF ASR) in-process        │
│  Symphonia + Rubato (file decode, 16 kHz)    │
└──────────────────────────────────────────────┘
```

### Stack

| Layer | Technology |
|---|---|
| Language | Rust |
| UI | GPUI + GPUI Kit (GPU-rendered, native Win32 window) |
| Audio capture | Windows WASAPI (capture, 16 kHz mono) |
| Speech-to-text | transcribe.cpp (Whisper / Parakeet / Moonshine / Canary / SenseVoice GGUF, CUDA / Vulkan GPU or multi-threaded CPU) |
| File decoding | Symphonia (audio and video containers) + Rubato (resampling) |
| Vocal separation | MDX-Net (UVR-MDX-NET-Voc_FT, ONNX) on ONNX Runtime via `ort`, FFT with `realfft` |
| Phone mic transport | Local HTTP server + browser microphone, paired via QR code |
| Packaging | Single `WinWhisperFlow.exe` · Inno Setup installer |

## Download

Grab the latest installer from the **[Releases page](https://github.com/mustakim-init/WinWhisperFlow/releases)**. Everything needed ships in one executable.

| Requirement | Minimum |
|---|---|
| OS | Windows 10 (build 19041+) or Windows 11, 64-bit (primary). macOS / Linux can be built from source and are less tested. |
| RAM | 4 GB (8 GB recommended for Medium and larger models) |
| Disk | 50 MB for the app, plus 45 MB – 1.6 GB per model (and 64 MB for the optional vocal separator) |
| CPU | Any x64 CPU with AVX support (AVX2 recommended) |
| GPU | Optional. AMD / Intel / NVIDIA with Vulkan drivers, or NVIDIA with CUDA. Falls back to CPU automatically. |

New here? Start with the **[Getting Started guide](docs/user-guide.md)**.

## Quick Start (from source)

```powershell
git clone https://github.com/mustakim-init/WinWhisperFlow.git
cd WinWhisperFlow

# Build the native speech engine once (Vulkan GPU is enabled when the Vulkan SDK is found), then the app
.\scripts\build-native.ps1
$env:TRANSCRIBE_DIR = "$PWD\.native\transcribe"
cargo build --release
.\target\release\WinWhisperFlow.exe
```

Run `.\scripts\publish.ps1` once to also fetch `onnxruntime.dll` (needed for the Music tab) into the app data folder and produce the portable zip.

**Prerequisites for building from source:**

| Tool | Version |
|---|---|
| Rust | 1.85 or newer |
| CMake | 3.20 or newer (builds the speech engine) |
| C++ compiler | MinGW-w64 (GNU toolchain) or MSVC |
| Vulkan SDK | Optional, 1.3+ (GPU acceleration on AMD / Intel / NVIDIA) |
| CUDA Toolkit | Optional, 12+ (NVIDIA CUDA acceleration; nvcc on PATH) |

Full build, packaging, and installer instructions: **[docs/building-from-source.md](docs/building-from-source.md)**.

## Keyboard shortcut

WinWhisper Flow uses a single configurable global hotkey to start and stop dictation — **`Ctrl + Alt + S`** by default. Change it any time under **Settings → General**.

## Documentation

Full documentation lives in **[`/docs`](docs/README.md)**:

- 📥 [Installation Guide](docs/installation.md)
- 📖 [User Guide](docs/user-guide.md)
- 📱 [Phone Mic Setup](docs/phone-mic.md)
- ⚙️ [Configuration Reference](docs/configuration.md)
- 🛠️ [Troubleshooting](docs/troubleshooting.md)
- ❓ [FAQ](docs/faq.md)
- 🔒 [Privacy & Security](docs/privacy-and-security.md)
- 🧑‍💻 [Building from Source](docs/building-from-source.md)

## Contributing

Contributions are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

WinWhisper Flow uses a **dual license**:

- **Non-commercial use** — free, for personal and hobby projects.
- **Commercial use** — requires a paid license.

See [LICENSE](LICENSE) for full terms and pricing tiers. For commercial licensing, contact **mioact2smart@gmail.com**.

## Credits

- [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp) and [ggml](https://github.com/ggml-org/ggml) — native speech engine
- [Whisper](https://github.com/openai/whisper) — speech recognition models
- [GPUI](https://www.gpui.rs/) — UI framework
- [Symphonia](https://github.com/pdeljanov/Symphonia) and [Rubato](https://github.com/HEnquist/rubato) — audio decoding and resampling
- [Handy](https://github.com/cjpais/Handy) and [Voicebox](https://voicebox.moda) — design inspiration

---

<div align="center">
Made by <a href="https://github.com/mustakim-init">Mustakim Ahmed</a> — a hobby project, built in the open.
</div>
