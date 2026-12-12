# Package Manager Manifests - Dev Commander

This directory contains ready-to-submit package manager manifests synchronized to the workspace version (`pnpm version:check`):

| Ecosystem | Path | Supported Architectures |
|---|---|---|
| **Homebrew Cask (macOS)** | `packaging/homebrew/dev-commander.rb` | Universal (`arm64` + `x86_64`) |
| **winget (Windows)** | `packaging/winget/krocon.DevCommander*.yaml` | `x64`, `arm64` |
| **Flatpak (Linux)** | `packaging/linux/io.github.krocon.devcommander.yml` | `x86_64`, `aarch64` |
| **AUR (Arch Linux)** | `packaging/linux/PKGBUILD` | `x86_64`, `aarch64` |

## Release Publication Steps

1. Tag and publish a GitHub Release (`v1.2.0`) via `.github/workflows/release.yml`.
2. Download `SHA256SUMS.txt` from the GitHub Release assets.
3. Replace the placeholder SHA-256 values in the manifests above with the exact checksums from `SHA256SUMS.txt`.
4. Submit updated manifests to `homebrew-cask`, `microsoft/winget-pkgs`, Flathub, and/or AUR.
