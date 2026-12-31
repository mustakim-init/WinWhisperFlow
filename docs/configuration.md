# Configuration Reference

All settings live under **Settings** in the app and are stored locally in:

```
%LOCALAPPDATA%\WinWhisperFlow\settings.json
```

## First run

A fresh install opens a short setup wizard: welcome, microphone check (with a live test), language, and a recommended model download. You can skip it at any time; it marks itself done and does not appear again.

## General

| Setting | Description | Default |
|---|---|---|
| Theme | Light or dark appearance | Dark |
| Start with Windows | Launch WinWhisper Flow automatically when you sign in | Off |
| Paste into the active app | Type the transcript into the focused app; when off, text goes to the clipboard only | On |
| Sound effects | Play a short sound when recording starts and stops | On |
| Free memory when idle | Unload the speech model after this much quiet time; it reloads on the next use | 5 minutes |
| Dictation hotkey | Global hotkey to start and stop dictation | `Ctrl + Alt + S` |
| Paste last dictation | Global hotkey to paste your most recent capture into the focused app | `Ctrl + Alt + V` |
| Cancel recording | Optional global hotkey to throw away the current recording. `Esc` also cancels while recording | Not set |
| Shortcut behaviour | Toggle (press to start, press to stop), Hold to talk (record while keys are held), or Hold or tap | Toggle |
| Hold threshold | How long a hold must last before releasing stops the recording (in Hold or tap mode) | 300 ms |
| Paste method | `Ctrl + V` or `Shift + Insert` when typing into the focused app | `Ctrl + V` |
| Keep my clipboard unchanged | Put the previous clipboard text back after pasting | Off |
| Press a key after pasting | Send Enter or Ctrl+Enter after the transcript is typed (auto-submit) | Off |
| Submit key | `Enter` or `Ctrl+Enter` for auto-submit | `Enter` |
| Paste delay | Pause after focusing the target app before pasting (Fast / Normal / Slow) | Normal (80 ms) |

## Audio

| Setting | Description | Default |
|---|---|---|
| Input device | Which microphone WinWhisper Flow captures from. Lists all system recording devices. | System default |
| Trim silence and shorten pauses | Energy-based voice detection removes quiet edges and shortens long pauses before transcription | On |
| Split long recordings at pauses | Recordings longer than ~30 seconds are cut at quiet moments and transcribed in parts | On |
| Keep microphone warm | Keeps the microphone stream open with a short pre-roll buffer so recording starts instantly and the first word is not clipped | Off |
| Test your microphone | Records a short test, shows the level and (when a model is ready) what was heard. Never pasted or saved | — |

## Transcription

| Setting | Description | Default |
|---|---|---|
| Language | Language hint for the model, or Auto-detect | Auto-detect (`auto`) |
| Hotwords | Custom words or names to bias recognition toward (comma separated) | — |
| Temperature | Randomness in decoding; `0` is fully deterministic | 0 |
| No-speech threshold | Confidence above which a segment is treated as silence | 0.45 |
| Log-prob threshold | Minimum average log-probability for a segment to be kept | -0.8 |
| Compression ratio threshold | Flags segments that look like repeated text | 2.4 |
| Condition on previous text | Let each segment use earlier text as context | On |
| Clean up dictated text | Master switch for the text cleanup steps below | On |
| Remove filler words | Deletes English filler sounds such as "um" and "uh" | On |
| Remove stutters and repeated words | Collapses "th- th- think", "th th think", 3+ repeated words, doubled common words ("the the"), and a 2-4 word phrase said twice ("I think I think"); deliberate repeats like "very very good" stay | On |
| Spoken punctuation and formatting | Say "comma", "period", "question mark", "new line", "new paragraph", "bullet point", etc. to add punctuation, breaks and bullet dots | Off |
| Output format | `plain` (as spoken), `bullets` (one sentence per line with `•`), or `numbered` (one sentence per line as `1.`, `2.`, ...) | `plain` |
| Fix English capitalisation | Capitalises "I" and the start of sentences | On |
| Fix grammar and common mistakes | English only. Fixes "a"/"an" before the right sound and adds missing apostrophes in common contractions ("dont" → "don't", "cant" → "can't", "im" → "I'm") | On |
| Add a space at the end | Appends a trailing space to each transcript (plain format only) | Off |
| Word replacements | Whole-phrase replacements ("when I say" → "write"), ignoring capital letters | — |

All text processing runs on this PC. There are no cloud services, accounts or API keys.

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

Models download directly from public Hugging Face repositories. Each download is checked against a SHA-256 checksum before it is used. Pausing a download keeps the partial file and resumes from it the next time you click Download. The Models page suggests a model for your language and memory, lets you **Verify** (re-check the checksum) or **Repair** (re-download) a built-in model, and can import your own `.gguf` file with **Add GGUF file**. The family is detected from the model header.

## Captures

| Setting | Description |
|---|---|
| Paste into the active app | Type the transcript into the focused app; when off, text goes to the clipboard only. |
| Keep captures | WinWhisper Flow keeps your recent transcriptions in **Captures** for quick reuse. |
| Maximum captures | How many recent captures to keep. Starred captures do not count toward the limit. |
| Delete old captures after | Automatically remove old captures (Never, 7, 30 or 90 days). Starred captures are never removed. |
| Save audio recordings | Keep a copy of each dictation's audio so it can be played from Captures. When off, recordings are deleted right after transcription. |
| Clear all captures | Removes every non-starred transcription. |

## Storage

| Setting | Description | Default |
|---|---|---|
| Models folder | Where downloaded models are stored. Use **Move** to pick another folder if your system drive is low on space. | `%LOCALAPPDATA%\WinWhisperFlow\models` |
| Mirror address | Optional Hugging Face mirror (for example `https://hf-mirror.com`) used for model downloads | Empty (official site) |
| Proxy | Optional HTTP/SOCKS proxy for model downloads (for example `http://127.0.0.1:7890`) | Empty |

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
