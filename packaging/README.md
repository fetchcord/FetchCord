# Packaging

Files the release workflow uses (`Info.plist`, `AppRun`, `windows-setup.iss`, `fetchcord.desktop`,
the icons), and the files for package managers.

## Package managers

After a release is published, regenerate the three sets of files with its
version and checksums:

```bash
tools/make-packages.py 4.0.0
```

Nothing is published by that. Each set then goes to its own place:

| Files | Where they go | Users then run |
| --- | --- | --- |
| `aur/PKGBUILD`, `aur/.SRCINFO` | The `fetchcord` repository on the [AUR](https://aur.archlinux.org), pushed over SSH with an AUR account. Refresh `.SRCINFO` with `makepkg --printsrcinfo > .SRCINFO`. | `yay -S fetchcord` |
| `homebrew/fetchcord.rb` | `Casks/fetchcord.rb` in [homebrew-fetchcord](https://github.com/fetchcord/homebrew-fetchcord), where a job follows new releases by itself. | `brew install --cask fetchcord/fetchcord/fetchcord` |
| `winget/*.yaml` | A pull request to [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs), under `manifests/f/FetchCord/FetchCord/<version>/`. Microsoft reviews it. | `winget install FetchCord.FetchCord` |

The AUR package builds from source. The Homebrew cask and the winget
package install the files from the GitHub release.
