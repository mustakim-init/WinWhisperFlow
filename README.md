<div align="center">

<img src="Icon.png" width="80" alt="WinWhisper Flow icon" />

# WinWhisper Flow

Speech-to-text for Windows that runs on your own PC.

</div>

WinWhisper Flow sits in the tray and waits for a hotkey. Press it, say what you want to say, press it again, and the text appears in whatever app you were using — an editor, a chat box, a browser. The speech model runs inside the app on your CPU or graphics card, so your voice never leaves the machine.

It also transcribes audio and video files, pulls lyrics out of songs, and can use your phone as a wireless microphone over your local network.

## Screenshots

| Dictate | Models |
|---|---|
| ![Dictate page with the Voice, File and Music tabs](docs/screenshots/dictate.png) | ![Models page with the suggested model, storage folder and Whisper models](docs/screenshots/models.png) |
| Phone mic | Settings |
| ![Phone mic page with a QR code and connection status](docs/screenshots/phone.png) | ![Settings, General tab](docs/screenshots/settings-general.png) |

![Settings, Transcription tab with the text cleanup switches](docs/screenshots/settings-transcription.png)

## What it does

**Dictation.** A global hotkey (Ctrl + Alt + S by default) starts and stops recording. You can use it as a toggle, hold it to talk, or hold-or-tap, and change the key in Settings. The result is typed into the focused app, or copied to the clipboard if you turn pasting off. There are optional shortcuts for pasting the last result again and for cancelling a recording.

**Text cleanup.** All switches are local: drop filler words ("um", "uh") and stutters, turn spoken punctuation ("comma", "new line", "bullet point") into real formatting, fix English capitalisation and small grammar slips, format lists as plain text, bullets, or numbered items, and teach it your own word replacements. The built-in rules handle these on their own. For better grammar, spoken commands, and list detection you can also download the optional smart text model from Settings (Qwen2.5 1.5B run locally by llama.cpp, about 1.1 GB). It only listens on 127.0.0.1.

**File transcription.** Drop an audio or video file into the File tab and get a transcript with progress and a cancel button. Audio: WAV, MP3, FLAC, OGG, M4A, AAC, AIFF. Video: MP4, MKV, MOV, M4V. Decoding happens in-process.

**Song lyrics.** The Music tab splits the vocals from the backing track with a local MDX-Net model, then transcribes the singing. The separator runs on ONNX Runtime and is downloaded on first use.

**Phone mic.** Start the local server, scan the QR code with your phone, and the browser opens a simple mic page. Hold the button, speak, release — the transcript is pasted on the PC and saved to Captures. No app to install on the phone, and audio stays on your Wi-Fi.

**Captures.** Every transcription is saved to a searchable history where you can star, edit, copy, play back (if you keep recordings), or delete it. You can cap how many are kept and how long they live.

**Models.** Whisper (Tiny through Large V3), Parakeet, Moonshine, Canary, and SenseVoice are available as GGUF models, plus the vocal separator for the Music tab. Models are downloaded from Hugging Face with checksum checks and resumable downloads, with mirror and proxy settings if the connection is slow. You can also point the app at a folder of your own GGUF files.

**Recording helpers.** Silence is trimmed before transcribing, long recordings are cut at pauses and processed in parts, and the model can unload itself after a few idle minutes and reload on the next use to keep memory low.

## The app

Five pages, all in one window:

- **Dictate** — Voice, File, and Music tabs, plus the latest result and a collapsible recognition tuning panel (temperature, silence sensitivity, confidence threshold).
- **Captures** — the transcript history. Pick one on the left to read, edit, star, copy, or delete it.
- **Phone** — the phone microphone server, QR code, and short setup steps.
- **Models** — installed models, the rest of the catalogue, and model storage controls.
- **Settings** — General, Audio, Transcription, Captures, Storage, System, Logs, and About.

The sidebar can be dragged wider or narrower, and the window has a dark and a light theme.

## How it works

The whole app is one Rust executable. The interface is drawn with [GPUI](https://www.gpui.rs/) and [GPUI Kit](https://gpui-kit.com/). Speech recognition runs in the same process through [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp), which is built from source once and linked in; it uses Vulkan or CUDA when available and falls back to the CPU otherwise. Audio and video files are decoded with Symphonia and resampled with Rubato. Microphone capture uses the Windows audio APIs (WASAPI), and global hotkeys and the tray icon use Win32. There is no Python, Electron, WebView, or FFmpeg dependency. The only helper process is the optional smart text model, a llama.cpp server bound to localhost that starts when that model is in use.

| Layer | What it uses |
|---|---|
| Language | Rust |
| Interface | GPUI + GPUI Kit, native Win32 window |
| Speech engine | transcribe.cpp (Whisper, Parakeet, Moonshine, Canary, SenseVoice GGUF) on Vulkan, CUDA, or CPU |
| Audio capture | WASAPI, 16 kHz mono |
| File decoding | Symphonia + Rubato |
| Vocal separation | MDX-Net (UVR-MDX-NET-Voc_FT) on ONNX Runtime via `ort` |
| Smart text (optional) | Qwen2.5 1.5B Instruct on llama.cpp, local server on 127.0.0.1 |
| Phone mic | Local HTTP server with a browser microphone page, paired by QR code |
| Packaging | Single `WinWhisperFlow.exe`, plus an Inno Setup installer |

## Download

Get the latest installer from the [Releases page](https://github.com/mustakim-init/WinWhisperFlow/releases). A portable zip is published alongside it.

| | |
|---|---|
| OS | Windows 10 (build 19041 or newer) or Windows 11, 64-bit |
| RAM | 4 GB minimum; 8 GB or more for Medium and larger models |
| Disk | About 50 MB for the app, plus 35 MB to 1.6 GB per speech model, about 64 MB for the vocal separator, and about 1.1 GB for the optional smart text model |
| CPU | Any 64-bit x86 CPU with AVX; AVX2 recommended |
| GPU | Optional. AMD, Intel, or NVIDIA with Vulkan drivers, or NVIDIA with CUDA. Falls back to CPU. |

Speech models are stored in `%LOCALAPPDATA%\WinWhisperFlow\models`. New here? Read the [Getting Started guide](docs/user-guide.md).

## Build from source

```powershell
git clone https://github.com/mustakim-init/WinWhisperFlow.git
cd WinWhisperFlow

# Build the speech engine once (Vulkan is enabled if the Vulkan SDK is found)
.\scripts\build-native.ps1

# Point the app at the engine you just built, then build the app
$env:TRANSCRIBE_DIR = "$PWD\.native\transcribe"
cargo build --release
.\target\release\WinWhisperFlow.exe
```

You need Rust 1.85 or newer, CMake 3.20 or newer, and a C++ compiler (MinGW-w64 or MSVC). A Vulkan SDK (1.3 or newer) and a CUDA Toolkit (12 or newer, with `nvcc` on PATH) are optional and only needed for GPU acceleration.

To make a portable zip, run `.\scripts\publish.ps1`; `.\scripts\build-installer.ps1` builds the installer with Inno Setup. Close the running app first, because the executable is locked while it runs.

More detail, including packaging notes, is in [docs/building-from-source.md](docs/building-from-source.md).

## Documentation

- [Installation](docs/installation.md)
- [User guide](docs/user-guide.md)
- [Phone mic setup](docs/phone-mic.md)
- [Configuration reference](docs/configuration.md)
- [Troubleshooting](docs/troubleshooting.md)
- [FAQ](docs/faq.md)
- [Privacy and security](docs/privacy-and-security.md)
- [Building from source](docs/building-from-source.md)

## Contributing

Contributions are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

WinWhisper Flow is dual-licensed:

- **Non-commercial use** is free for personal and hobby projects.
- **Commercial use** requires a paid license.

See [LICENSE](LICENSE) for the full terms. For commercial licensing, contact mioact2smart@gmail.com.

## Credits

- [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp) and [ggml](https://github.com/ggml-org/ggml) — the speech engine
- [Whisper](https://github.com/openai/whisper) — the original speech recognition models
- [GPUI](https://www.gpui.rs/) and [GPUI Kit](https://gpui-kit.com/) — the interface toolkit
- [Symphonia](https://github.com/pdeljanov/Symphonia) and [Rubato](https://github.com/HEnquist/rubato) — audio decoding and resampling
- [ONNX Runtime](https://onnxruntime.ai/) — runs the vocal separator
- [Handy](https://github.com/cjpais/Handy) and [Voicebox](https://voicebox.moda) — design inspiration

---

Made by [Mustakim Ahmed](https://github.com/mustakim-init). A hobby project, built in the open.
