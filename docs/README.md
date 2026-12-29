# WinWhisper Flow Documentation

Welcome to the WinWhisper Flow docs. WinWhisper Flow is a local, offline speech-to-text app for Windows — this is the full documentation set for using, configuring, troubleshooting, and building it.

If you're new here, start with **Installation** and then the **User Guide**.

## For Users

| Guide | What it covers |
|---|---|
| [Installation](installation.md) | System requirements, installing, first run, updating, and uninstalling. |
| [User Guide](user-guide.md) | Day-to-day usage: live dictation, file transcription, transcript history, and interface overview. |
| [Phone Mic Setup](phone-mic.md) | Using your phone as a wireless microphone over your local network. |
| [Configuration Reference](configuration.md) | Every setting in the app explained — hotkeys, models, audio devices, transcription tuning, storage locations. |
| [Troubleshooting](troubleshooting.md) | Fixes for the most common issues: model downloads, hotkey not working, poor accuracy, phone mic connection problems. |
| [FAQ](faq.md) | Quick answers to common questions about privacy, models, languages, licensing, and system impact. |
| [Privacy & Security](privacy-and-security.md) | What data the app touches, what it stores locally, and what (if anything) leaves your machine. |

## For Developers

| Guide | What it covers |
|---|---|
| [Building from Source](building-from-source.md) | Setting up a dev environment, running from source, building the installer, and project layout. |
| [Contributing](../CONTRIBUTING.md) | How to submit changes and where help is most needed. |
| [Changelog](../CHANGELOG.md) | Version history and release notes. |

### Architecture at a glance

WinWhisper Flow is one native Windows program written in Rust:

1. **UI layer** — GPUI views drawn by the GPU in a native window. No browser engine, no web view.
2. **Service layer** — background threads for microphone capture (WASAPI), the global hotkey hook, the phone mic server, model downloads, and file decoding (Symphonia + Rubato).
3. **Speech engine** — transcribe.cpp (Whisper with GGUF models) linked into the same executable and run on the CPU.

Nothing is sent to the internet during transcription. See [Privacy & Security](privacy-and-security.md) for details.

## Getting help

- Something not covered here? [Open an issue](https://github.com/mustakim-init/WinWhisperFlow/issues/new) on GitHub.
- Found a mistake in the docs? PRs to `/docs` are welcome — see [Contributing](../CONTRIBUTING.md).
