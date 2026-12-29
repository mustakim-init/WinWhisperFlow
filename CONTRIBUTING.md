# Contributing to WinWhisper Flow

Thanks for your interest! This is a hobby project built from scratch, so all help is welcome.

## Getting Started

1. Fork the repo
2. Follow the [README](README.md) and [docs/building-from-source.md](docs/building-from-source.md) setup instructions
3. Create a branch: `git checkout -b feature/your-thing`
4. Make your changes
5. Build the native speech engine once (`.\scripts\build-native.ps1`), then run `cargo check` and `cargo test`
6. Push and open a Pull Request

## What Needs Help

- **UI polish** — GPUI layout, keyboard navigation, small screens, themes
- **Packaging** — portable zip and installer reliability
- **Phone mic** — cross-network streaming stability
- **Localization** — more languages and better language hints
- **Bug fixes** — open an issue first

## Guidelines

- Keep it simple. This is a desktop tool, not a web service.
- No external API calls at transcription time. Everything must run offline.
- Low overhead: no Python, .NET, Electron, or FFmpeg dependencies.
- Prefer existing patterns — look at similar files before writing new ones.
- Test your changes before opening a PR.

## Code of Conduct

Be respectful. This is a small project and everyone is learning.
