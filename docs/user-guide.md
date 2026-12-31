# User Guide

This guide covers everyday use of WinWhisper Flow once it's installed.

## The interface

WinWhisper Flow's window is organized into a few main areas, accessible from the sidebar:

| Section | Purpose |
|---|---|
| **Dictate** | The main view. Record with your mic or transcribe a file. |
| **Captures** | A searchable history of everything you've transcribed — from your mic, your phone, or a file. |
| **Phone Mic** | Pair your phone as a wireless microphone. |
| **Models** | Download, switch between, and manage Whisper models. |
| **Settings** | General, Audio, Transcription, Captures, Storage, System, Logs, and About. |

## Live dictation

1. Press your dictation hotkey (default: **`Ctrl + Alt + S`**) from anywhere in Windows — you don't need WinWhisper Flow focused.
2. A small floating pill appears indicating that WinWhisper Flow is listening.
3. Speak naturally.
4. Press the hotkey again to stop. The transcription is typed into whatever text field or application you had focused (if **Paste into the active app** is on), and saved to your **Captures** history. The result also shows in the **Latest result** card on the Dictate page.

You can also click the big mic button on the Dictate page to start and stop.

In **Settings → General → Shortcuts** you can switch between **Toggle**, **Hold to talk** (record while you hold the keys), and **Hold or tap**, and set extra shortcuts for **Paste last dictation** (`Ctrl + Alt + V`) and **Cancel recording** (`Esc` works while recording too). **Paste and clipboard** lets you choose Ctrl+V or Shift+Insert, keep your clipboard unchanged, add a trailing space, and press Enter after pasting.

In **Settings → Transcription** you can turn on or off each text cleanup step with a simple switch: filler words, stutter and repeated-word removal, spoken punctuation and "bullet point", English capitalisation, grammar fixes ("a"/"an" and missing apostrophes), and a trailing space. You can also pick an **output format** (plain text, bullet list, or numbered list) and add **word replacements** for names the model gets wrong. Everything runs on your PC. No accounts, API keys, or internet needed.

**Tips for best accuracy:**
- Use a decent microphone and reduce background noise where possible.
- Speak at a natural pace — pausing briefly between sentences helps the model punctuate correctly.
- If you dictate a lot of names, jargon, or acronyms, add them as **hotwords** in **Settings → Transcription**.
- If transcription quality feels off for your voice/accent/language, try a larger model (see [Configuration Reference → Models](configuration.md#models)).

If nothing happens when you press the hotkey, see [Troubleshooting → Hotkey doesn't trigger recording](troubleshooting.md#hotkey-doesnt-trigger-recording).

## Transcribing a file

Use this when you have an existing audio or video file (interview, meeting recording, voice memo, etc.) you want transcribed:

1. On the **Dictate** page, switch to the **File** tab.
2. Paste a path or click **Browse** to pick an audio or video file. Supported formats: WAV, MP3, M4A, FLAC, OGG, AAC, AIFF, MP4, MKV, MOV, M4V.
3. Click **Transcribe**. Progress is shown while the file is decoded and transcribed; you can cancel at any time.
4. The result appears in **Latest result** and is saved to **Captures**.

Files are decoded on your PC (Symphonia + Rubato) and transcribed by the same speech model. Longer files and larger models take longer — see [Configuration Reference → Models](configuration.md#models) for a speed/accuracy comparison.

## Transcribing song lyrics

Whisper models are trained for speech, so dense music mixes are hard for them. WinWhisper Flow adds a music mode that helps:

1. On the **Dictate** page, switch to the **Music** tab.
2. The first time, click **Download separator** (about 64 MB, one-time). This installs the MDX-Net vocal separator model used locally on ONNX Runtime.
3. Pick or paste an audio or video file and click **Separate & transcribe**.
4. The app first removes the instruments and keeps the voice, then transcribes the voice with a lyrics-friendly profile. Progress shows each stage, and you can cancel at any time.

The separator runs on the CPU and takes roughly as long as the song itself. Results are much better than transcribing the raw mix, but very noisy or heavily processed vocals can still be hard.

## History (Captures)

Every dictation — from your microphone, your phone, or a file — is saved to **Captures**:

- **Search** your transcript history by text, or turn on **Starred only**.
- **Star** (favorite) important captures — they are never removed by limits, retention, or Clear all.
- **Copy**, **edit**, **play audio** (when recordings are saved), or **delete** entries.
- Pages of 40 entries keep long histories fast.
- Each entry shows its **source** (mic, phone, or file) and the date so you can tell them apart.
- In **Settings → Captures** you can set the maximum number of captures, automatic deletion after 7/30/90 days, and whether to save audio recordings.

History is stored locally only — see [Privacy & Security](privacy-and-security.md).

## Editing transcripts

Speech recognition isn't perfect. You can copy any transcript into your own editor to fix misheard names or punctuation.

## Dark and light themes

WinWhisper Flow uses a calm dark theme with a deep sidebar and a raised content panel by default. Switch between Dark and Light in **Settings → General**.

## Microphone and GPU

- **Settings → Audio** lists **System default** first. It follows whatever microphone Windows has set as default, so plugging in a headset switches automatically. Pick a specific device only if you want to override that.
- **Settings → System** shows your graphics card and has a **GPU acceleration** switch. When on (the default), the speech model runs on the GPU through CUDA or Vulkan when available and falls back to the CPU automatically.
- **Models** groups speech models by family: **Whisper**, **Parakeet**, **Moonshine**, **Canary** and **SenseVoice** (the same models Handy offers), plus the optional Vocal Separator under **Music tools**. Parakeet, Moonshine, Canary and SenseVoice pick their language on their own, so the language setting only applies to Whisper. Larger models need more memory; smaller ones such as Parakeet 110M and Moonshine Tiny are almost instant on any PC.

## Using your phone as a mic

See the dedicated [Phone Mic Setup guide](phone-mic.md).

## Next steps

- [Configuration Reference](configuration.md) — customize hotkeys, models, audio input, and transcription tuning.
- [Troubleshooting](troubleshooting.md) — fix common issues.
