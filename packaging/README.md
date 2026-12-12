# Packaging

Files the release workflow uses (`Info.plist`, `AppRun`, `rigcord.desktop`,
the icons), and the files for package managers.

## Package managers

After a release is published, regenerate the three sets of files with its
version and checksums:

```bash
tools/make-packages.py 0.3.2
```

Nothing is published by that. Each set then goes to its own place:

| Files | Where they go | Users then run |
| --- | --- | --- |
| `aur/PKGBUILD`, `aur/.SRCINFO` | The `rigcord` repository on the [AUR](https://aur.archlinux.org), pushed over SSH with an AUR account. Refresh `.SRCINFO` with `makepkg --printsrcinfo > .SRCINFO`. | `yay -S rigcord` |
| `homebrew/rigcord.rb` | `Casks/rigcord.rb` in a GitHub repository named `homebrew-rigcord` (a "tap"). | `brew install --cask nyannoying1337/rigcord/rigcord` |
| `winget/*.yaml` | A pull request to [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs), under `manifests/n/nyannoying1337/rigcord/<version>/`. Microsoft reviews it. | `winget install nyannoying1337.rigcord` |

The AUR package builds from source. The Homebrew cask and the winget
package install the files from the GitHub release.
