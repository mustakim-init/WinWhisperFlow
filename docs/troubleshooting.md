# Troubleshooting

## A model download fails

- **Check your internet connection** — downloading a model needs network access; normal use afterward does not.
- **Check disk space** — models range from 44 MB (`Tiny`) to 1.6 GB (`Large V3`).
- **Checksum mismatch** — the app verifies each download. If a file is damaged, it is deleted automatically; start the download again.
- **Antivirus/endpoint protection** — some antivirus tools block writes to `%LOCALAPPDATA%\WinWhisperFlow`. Add an exclusion for that folder if needed.
- If it still fails, check `%LOCALAPPDATA%\WinWhisperFlow\winwhisper.log` for the specific error and include it when [filing an issue](https://github.com/mustakim-init/WinWhisperFlow/issues/new).

## No speech model

If the header shows **No model**, open **Models** and download one. The app uses the best model already on disk at startup and reloads it when it is needed.

## Hotkey doesn't trigger recording

- Confirm the hotkey shown in **Settings → General → Dictation hotkey** matches what you're pressing.
- Some hotkey combinations are intercepted by other apps (game overlays, other dictation/hotkey tools, remote-desktop clients) before they reach WinWhisper Flow. Try a different combination.
- If you're using a remote desktop or virtual machine, global keyboard hooks may not pass through — this is a Windows limitation, not specific to WinWhisper Flow.
- Restart the app — the hotkey hook is installed at startup.

## Transcription is slow

- Try a smaller model (`Tiny`/`Base`/`Small`) — see the [model comparison table](configuration.md#models).
- Close other heavy apps; transcription uses up to 8 CPU threads unless GPU acceleration is available (Settings → System).
- Very long files take longer. A short 10-second voice clip usually finishes in under a second with `Tiny` and a few seconds with larger models.
- The speech model is unloaded after 5 minutes of quiet time to free memory (**Settings → General**). The next dictation reloads it, which adds a short delay.

## Transcription accuracy is poor

- Try a larger model — `Small` is a good baseline, but `Medium`/`Turbo`/`Large V3` are noticeably more accurate for accents, background noise, or technical vocabulary.
- Add frequently used names/jargon as **hotwords** (**Settings → Transcription**).
- Reduce background noise and use a closer/better microphone if possible.
- Set the language explicitly instead of Auto-detect if you always speak one language.

## Auto-paste doesn't work in a specific app

- Some applications (elevated/administrator windows, certain games, some secure input fields like password boxes) block simulated keyboard input from other apps for security reasons — this is a Windows-level restriction, not something WinWhisper Flow can bypass.
- Try running WinWhisper Flow as administrator if you specifically need to dictate into an elevated application.
- As a fallback, the transcript is always available in **Captures** to copy manually.

## Phone mic won't connect

See the dedicated [Phone Mic Setup guide](phone-mic.md#troubleshooting) for connection-specific issues.

## App won't start / crashes on launch

1. Make sure you're on Windows 10 build 19041 or newer, 64-bit.
2. Check `%LOCALAPPDATA%\WinWhisperFlow\winwhisper.log` for an error.
3. Try a clean start: close the app from the tray icon (right-click → Exit), then launch it again.
4. If the window was hidden to the tray, click the tray icon or start the app again — it shows the existing window.
5. As a last resort, uninstall, delete `%LOCALAPPDATA%\WinWhisperFlow`, then reinstall from the latest release.

## Still stuck?

[Open an issue](https://github.com/mustakim-init/WinWhisperFlow/issues/new) with:

- Your Windows version (`winver`)
- Your CPU and amount of RAM
- The relevant section of `winwhisper.log`
- Steps to reproduce the problem
