# Installation Guide

## System requirements

| Requirement | Minimum | Recommended |
|---|---|---|
| OS | Windows 10 build 19041 or newer, or Windows 11, 64-bit | Latest Windows 11 |
| CPU | Any 64-bit x86 CPU with AVX support | 6+ cores with AVX2 for smooth transcription |
| RAM | 4 GB | 8 GB (for `Medium` / `Large V3` models) |
| Disk space | 50 MB for the app, plus model size | 3+ GB free if you plan to download several models |
| Network | Required only for model downloads | — |

## Installing (recommended: installer)

1. Download the latest installer (`WinWhisperFlowSetup.exe`) from the **[Releases page](https://github.com/mustakim-init/WinWhisperFlow/releases)**.
2. Run the installer and follow the prompts. No admin rights are required for a per-user install.
3. Launch WinWhisper Flow from the Start Menu.

If Windows SmartScreen flags the installer as "unrecognized," this is expected for a small, unsigned open-source project — click **More info → Run anyway**.

There is no setup wizard and no runtime to install. WinWhisper Flow is a single executable with the speech engine built in. The first time you open it, go to the **Models** page and download a speech model (the Recommended one is a good start). After that it works **fully offline** — see [Privacy & Security](privacy-and-security.md).

## Updating

WinWhisper Flow checks for new versions and will let you know when an update is available. To update manually:

1. Download the latest installer from [Releases](https://github.com/mustakim-init/WinWhisperFlow/releases).
2. Run it — it installs over your existing version and keeps your settings, history, and downloaded models.

Your downloaded models are stored outside the app's install folder, so they are **not** re-downloaded when you update.

## Uninstalling

1. Open **Settings → Apps → Installed apps** in Windows.
2. Find **WinWhisper Flow** and choose **Uninstall**.

This removes the application files. To also remove your settings, history, and downloaded models, delete:

```
%LOCALAPPDATA%\WinWhisperFlow
```

## Where things are stored

| What | Location |
|---|---|
| App settings | `%LOCALAPPDATA%\WinWhisperFlow\settings.json` |
| Transcript history | `%LOCALAPPDATA%\WinWhisperFlow\history.json` |
| Application log | `%LOCALAPPDATA%\WinWhisperFlow\winwhisper.log` |
| Downloaded models | `%LOCALAPPDATA%\WinWhisperFlow\models` (configurable — see [Configuration Reference](configuration.md#storage)) |

## Next steps

- [User Guide](user-guide.md) — learn the interface and start dictating.
- [Configuration Reference](configuration.md) — tune hotkeys, models, and transcription behavior.
