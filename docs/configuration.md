# Configuration Reference

All settings live under **Settings** in the app and are stored locally in:

```
%LOCALAPPDATA%\WinWhisperFlow\settings.json
```

## General

| Setting | Description | Default |
|---|---|---|
| Theme | Light or dark appearance | Dark |
| Start with Windows | Launch WinWhisper Flow automatically when you sign in | Off |
| Paste into the active app | Type the transcript into the focused app; when off, text goes to the clipboard only | On |
| Sound effects | Play a short sound when recording starts and stops | On |
| Free memory when idle | Unload the speech model after this much quiet time; it reloads on the next use | 5 minutes |
| Dictation hotkey | Global hotkey to start and stop dictation | `Ctrl + Alt + S` |

> The hotkey is a single global chord (not push-to-talk) — press once to start recording, press the same combination again to stop.

## Audio

| Setting | Description |
|---|---|
| Input device | Which microphone WinWhisper Flow captures from. Lists all system recording devices. |

## Transcription

| Setting | Description | Default |
|---|---|---|
| Language | Language hint for the model, or Auto-detect | English (`en`) |
| Hotwords | Custom words or names to bias recognition toward (comma separated) | — |
| Temperature | Randomness in decoding; `0` is fully deterministic | 0 |
| No-speech threshold | Confidence above which a segment is treated as silence | 0.45 |
| Log-prob threshold | Minimum average log-probability for a segment to be kept | -0.8 |
| Compression ratio threshold | Flags segments that look like repeated text | 2.4 |
| Condition on previous text | Let each segment use earlier text as context | On |

If you're not sure what to change, start with **hotwords** before touching the thresholds.

## Models

WinWhisper Flow runs GGUF speech models locally with transcribe.cpp (CPU, or GPU via Vulkan / CUDA / Metal when available). Download and switch between models on the **Models** page. Whisper models handle many languages:

| Model | Size (Q8_0) | Notes |
|---|---|---|
| Tiny | 44 MB | Fastest. Good for quick notes and slow PCs. |
| Base | 81 MB | Fast, light, and accurate enough for everyday English. |
| Small | 257 MB | **Recommended default.** Best all-round choice. |
| Medium | 793 MB | High accuracy for many languages. Needs a fast CPU. |
| Turbo | 845 MB | Large V3 Turbo. Very accurate and quick for its size. |
| Large V3 | 1.6 GB | Maximum accuracy. Best on a fast multi-core CPU. |

The Models page also lists fast English/multilingual alternatives — Parakeet, Moonshine, Canary and SenseVoice — plus the optional MDX-Net vocal separator used by the Music tab.

Models download directly from public Hugging Face repositories. Each download is checked against a SHA-256 checksum before it is used. You can cancel a download at any time, and you can delete a model you no longer need.

## Captures

| Setting | Description |
|---|---|
| Paste into the active app | Type the transcript into the focused app; when off, text goes to the clipboard only. |
| Keep captures | WinWhisper Flow keeps the latest 100 transcriptions in **Captures** for quick reuse. Audio recordings are deleted right after transcription. |
| Clear all captures | Removes every saved transcription. |

## Storage

| Setting | Description | Default |
|---|---|---|
| Models folder | Where downloaded models are stored. Use **Move** to pick another folder if your system drive is low on space. | `%LOCALAPPDATA%\WinWhisperFlow\models` |

## System

Shows CPU and memory information, and the phone mic controls. See [Phone Mic Setup](phone-mic.md).

## Logs

The **Logs** page shows recent application log output, useful when reporting a bug. The full log file is also available at:

```
%LOCALAPPDATA%\WinWhisperFlow\winwhisper.log
```

Attach this file (or the relevant excerpt) when [filing an issue](https://github.com/mustakim-init/WinWhisperFlow/issues/new).

## Resetting settings

To reset everything to defaults, close WinWhisper Flow and delete:

```
%LOCALAPPDATA%\WinWhisperFlow\settings.json
```

This does **not** delete your downloaded models or transcript history.
