# Package Manager Manifests - Dev Commander

This directory contains ready-to-submit package manager manifests synchronized to the workspace version (`pnpm version:check`):

| Ecosystem | Path | Supported Architectures |
|---|---|---|
| **Homebrew Cask (macOS)** | `packaging/homebrew/dev-commander.rb` | Universal (`arm64` + `x86_64`) |
| **winget (Windows)** | `packaging/winget/krocon.DevCommander*.yaml` | `x64`, `arm64` |
| **Flatpak (Linux)** | `packaging/linux/io.github.krocon.devcommander.yml` | `x86_64`, `aarch64` |
| **AUR (Arch Linux)** | `packaging/linux/PKGBUILD` | `x86_64`, `aarch64` |

## Release Publication Steps

1. Tag and publish a GitHub Release (`v1.6.0`) via `.github/workflows/release.yml`.
2. Sync exact SHA-256 checksums from the GitHub Release `SHA256SUMS.txt` into all 4 manifests:
   ```bash
   gh release download v1.6.0 -p SHA256SUMS.txt -O - \
     | pnpm packaging:checksums -- --sums -
   ```
   (Or pass a downloaded file via `pnpm packaging:checksums -- --sums SHA256SUMS.txt`; append `--check` to verify without writing.)
3. Run `pnpm version:check && pnpm release:scripts:test` to verify version parity and manifest syntax.
4. Submit updated manifests to `homebrew-cask`, `microsoft/winget-pkgs`, Flathub, and/or AUR.
