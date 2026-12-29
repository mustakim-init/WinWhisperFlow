# Frequently Asked Questions

**Is WinWhisper Flow really fully offline?**
Yes. After you download a model, transcription runs entirely on your device with no network calls. See [Privacy & Security](privacy-and-security.md) for details.

**Does it require an account or sign-in?**
No. There's no account, license key entry for the free tier, or sign-in of any kind for non-commercial use.

**Is it free?**
Yes, for non-commercial/personal use. Commercial use requires a paid license — see [LICENSE](../LICENSE) and the [main README](../README.md#license) for pricing tiers.

**What languages does it support?**
WinWhisper Flow uses OpenAI's Whisper models, which support dozens of languages. Accuracy varies by language and model size — larger models generally handle non-English languages better. Set your default language in **Settings → Transcription**.

**Which model should I use?**
`Small` is a good default balance of speed and accuracy. On a fast CPU, `Medium`, `Turbo`, or `Large V3` give noticeably better accuracy. See the full [model comparison](configuration.md#models).

**Does it work on Windows 10?**
It works on Windows 10 build 19041 and newer, and on Windows 11. Older builds are not supported.

**Does it work on macOS or Linux?**
Windows 10/11 is the primary, fully tested platform (installer, tray icon, global hotkey, floating overlay). The codebase also includes platform layers for macOS and Linux so it can be built from source there; those builds are newer and less tested, and global hotkeys/overlay are not available yet — use the on-screen microphone button instead.

**How is this different from Windows' built-in Voice Access / dictation?**
WinWhisper Flow uses Whisper-family models, which are generally more accurate — especially for accents, background noise, and non-dictation phrasing — than Windows' built-in speech engine, and gives you control over model size, tuning, and where models are stored.

**How is this different from Wispr Flow or other cloud dictation tools?**
The core difference is that transcription happens **entirely locally** — no audio or text is sent to a third-party server. This means no subscription is required for the underlying transcription, and it works without an internet connection.

**Can I use my phone as a microphone?**
Yes — see [Phone Mic Setup](phone-mic.md). It works over your local Wi-Fi network with no app install required.

**Can I transcribe song lyrics?**
Yes. Use the **Music** tab on the Dictate page. It runs a local vocal separator (MDX-Net, about 64 MB, downloaded from the Models page) to strip the instruments, then transcribes the voice. It works fully offline after the download.

**Does it use my graphics card?**
Yes. On Windows builds with a compatible GPU, speech recognition runs on CUDA (NVIDIA) or Vulkan (AMD / Intel / NVIDIA) and falls back to the CPU automatically. Check **Settings → System** to see the detected GPU and switch GPU acceleration on or off. The old DirectML path is replaced by Vulkan, which works on the same AMD/Intel/NVIDIA cards and is the GPU backend of the current speech engine.

**Which microphone does it use?**
By default it follows the Windows default recording device. You can pick another device in **Settings → Audio**.

**Where are my transcripts stored?**
Locally, in your history (**Captures** page) and in `%LOCALAPPDATA%\WinWhisperFlow`. Nothing is uploaded anywhere.

**Can I change the keyboard shortcut?**
Yes — **Settings → General → Dictation hotkey**. Default is `Ctrl + Alt + S`.

**Why does the phone mic show a "not secure" warning in my browser?**
This is expected — see [Phone Mic Setup → Why the "not secure" warning?](phone-mic.md#why-the-not-secure-warning). The connection is still encrypted; the warning is only because the certificate is self-signed rather than issued by a public authority, which is normal for a local-network-only tool.

**Is my microphone audio ever saved to disk permanently?**
Temporary audio buffers are used during processing on your device; they are not uploaded anywhere. See [Privacy & Security](privacy-and-security.md) for exactly what's written to disk.

**Can I build it myself instead of using the installer?**
Yes — see [Building from Source](building-from-source.md).

**I have a question that's not answered here.**
[Open an issue](https://github.com/mustakim-init/WinWhisperFlow/issues/new) or check [Troubleshooting](troubleshooting.md).
