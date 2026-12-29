# Building from Source

This guide is for contributors and anyone who wants to run or package WinWhisper Flow themselves instead of using the prebuilt installer.

## Prerequisites

| Tool | Version | Notes |
|---|---|---|
| Windows | 10 build 19041+ or 11, x64 | Primary, fully tested target (installer, tray, hotkey, overlay) |
| macOS / Linux | recent 64-bit | Buildable from source; see the note below (less tested, no global hotkey/overlay yet) |
| Rust | 1.85+ (`x86_64-pc-windows-gnu` or `x86_64-pc-windows-msvc`) | [rustup.rs](https://rustup.rs) |
| CMake | 3.20+ | Builds the native speech engine (transcribe.cpp + ggml) |
| C++ compiler | MinGW-w64 or MSVC | Needed once for the speech engine |
| Vulkan SDK | 1.3+ | Optional but recommended: enables GPU acceleration (AMD / Intel / NVIDIA) |
| CUDA Toolkit | 12+ | Optional: enables NVIDIA CUDA acceleration (build-time only, nvcc must be on PATH) |
| Inno Setup 6 | latest | Only for the installer (`winget install JRSoftware.InnoSetup`) |

No Python, Node.js, .NET SDK, or FFmpeg is needed. `build-native.ps1` turns on the Vulkan backend automatically when a Vulkan SDK is found (`VULKAN_SDK` or the Scoop layout) and the CUDA backend when `nvcc` is found.

## Project layout

```
WinWhisperFlow/
├─ src/                     # Rust app
│  ├─ main.rs               # Entry point: single instance, windows, event pump
│  ├─ services.rs           # App service: model, dictation, files, phone, downloads
│  ├─ stt.rs                # In-process speech engine: CUDA / Vulkan GPU with CPU fallback
│  ├─ gpu.rs                # CPU/RAM/GPU hardware detection
│  ├─ media.rs              # Audio/video decode (Symphonia) + resample (Rubato)
│  ├─ vocals.rs             # MDX-Net vocal separator (ONNX Runtime via ort, realfft STFT)
│  ├─ models.rs             # GGUF model catalog + vocal separator, download, checksum, delete
│  ├─ audio.rs              # cpal microphone capture (anti-aliased resampling)
│  ├─ phone_mic.rs          # Local phone mic server
│  ├─ platform.rs           # OS helpers: data dirs, autostart, single instance, hidden commands
│  ├─ tray.rs, hotkey.rs, inject.rs, overlay.rs, sfx.rs, update.rs, ...
│  └─ ui/                   # GPUI views: app, dictate, captures, models, phone, settings
├─ assets/                  # Phone mic web page
├─ Sfx/                     # UI sound effects
├─ shaders/                 # GPUI shader blobs
├─ installer/               # Inno Setup installer script
├─ scripts/                 # PowerShell build scripts
└─ .cargo/config.toml       # Shader dir and static runtime link flags
```

## Running from source

```powershell
git clone https://github.com/mustakim-init/WinWhisperFlow.git
cd WinWhisperFlow

# Build the speech engine into .native\transcribe (needs CMake + compiler)
.\scripts\build-native.ps1

# Build and run
$env:TRANSCRIBE_DIR = "$PWD\.native\transcribe"
cargo build --release
.\target\release\WinWhisperFlow.exe
```

When `TRANSCRIBE_DIR` is not set, Cargo builds the speech engine sources from the
crate cache directly. That works out of the box with the MSVC toolchain. With
MinGW, ggml's static libraries are written without the `lib` prefix, so the
prebuilt prefix from `build-native.ps1` is the supported path.

For day-to-day work, `cargo check` and `cargo test` are enough. The app needs
the engine only at link time.

### macOS and Linux (from source)

The platform-specific parts (data folders, start-on-boot, clipboard, opening links/folders, sound effects, hardware info, single-instance lock, updater) have macOS and Linux implementations, and the speech engine builds with Metal on macOS or Vulkan on Linux. There are no prebuilt packages for these platforms yet.

```bash
# Linux: install ALSA headers (cpal) and a C++ toolchain + CMake first, e.g.
#   sudo apt install build-essential cmake libasound2-dev libssl-dev
# macOS: install Xcode command line tools and CMake (brew install cmake)
cargo build --release
./target/release/WinWhisperFlow
```

Known gaps on macOS/Linux: the global hotkey and floating overlay are Windows-only (use the on-screen microphone button), the tray icon is Windows-only, and auto-paste needs `osascript` (macOS) or `wtype`/`xdotool` (Linux) — otherwise transcripts go to the clipboard. The Music tab needs the ONNX Runtime shared library (`libonnxruntime.so` / `libonnxruntime.dylib`) next to the executable or in `ORT_DYLIB_PATH`.

## Building a portable release

```powershell
.\scripts\publish.ps1
```

This builds the release executable and produces a portable folder and zip:

```
artifacts\publish\WinWhisperFlow\
artifacts\WinWhisperFlow-portable.zip
```

The folder contains `WinWhisperFlow.exe` and `onnxruntime.dll` (needed by the Music tab). `publish.ps1` copies `onnxruntime.dll` from `%LOCALAPPDATA%\WinWhisperFlow\tools\ort` and downloads ONNX Runtime 1.32.0 once if it is not there yet. The app also looks for `onnxruntime.dll` next to the exe, in `%LOCALAPPDATA%\WinWhisperFlow`, and in the tools cache, so running `target\release\WinWhisperFlow.exe` directly works after the first `publish.ps1` run.

## Building the installer

```powershell
winget install JRSoftware.InnoSetup
.\scripts\build-installer.ps1
```

This runs `publish.ps1` first, then compiles `installer\WinWhisperFlow.iss` into
`artifacts\installer\WinWhisperFlowSetup.exe`.

## Key modules to know before contributing

| Module | Responsibility |
|---|---|
| `services.rs` | Owns settings, history, the speech engine, downloads, dictation, file and phone jobs |
| `stt.rs` | Loads a GGUF model on CUDA/Vulkan/Metal when available (CPU fallback) and transcribes 16 kHz mono PCM |
| `gpu.rs` | CPU, RAM, and GPU device detection for Settings → System |
| `media.rs` | Decodes audio/video files to 16 kHz mono PCM or 44.1 kHz stereo for the separator |
| `vocals.rs` | Pure-Rust port of the UVR/Voicebox MDX-Net pipeline: reflect-padded STFT, ONNX inference, overlap-add iSTFT, chunking |
| `models.rs` | Model catalog + vocal separator, direct download with SHA-256 check, delete |
| `audio.rs` | Microphone capture and level meter |
| `phone_mic.rs` | Local HTTP server, upload endpoint, job queue for phone recordings |
| `hotkey.rs` | Global hotkey via a low-level keyboard hook |
| `inject.rs` | Clipboard and simulated paste into the focused window |
| `tray.rs` | Tray icon, main window show/hide, overlay window styles |
| `ui/` | GPUI views and widgets; state lives in `AppView` and syncs from service events |

## Running checks

```powershell
$env:TRANSCRIBE_DIR = "$PWD\.native\transcribe"
cargo check
cargo test
```

See [CONTRIBUTING.md](../CONTRIBUTING.md) for the contribution workflow.
