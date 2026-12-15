#!/usr/bin/env python3
"""Write the package-manager files for a release that is already published.

    tools/make-packages.py 4.0.0

Reads the release's SHA256SUMS and the checksum of its source archive from
GitHub, and writes:

    packaging/aur/PKGBUILD            for the Arch User Repository
    packaging/homebrew/fetchcord.rb   a Homebrew cask, for a tap
    packaging/winget/*.yaml           manifests for microsoft/winget-pkgs

Nothing is published; packaging/README.md says where each file goes.

Originally created by nyannoying1337.
"""
import hashlib
import pathlib
import re
import sys
import urllib.request

REPO = "fetchcord/FetchCord"
ROOT = pathlib.Path(__file__).resolve().parent.parent / "packaging"
ABOUT = "Show your system information as Discord Rich Presence"


def fetch(url):
    request = urllib.request.Request(url, headers={"User-Agent": "fetchcord-packaging"})
    with urllib.request.urlopen(request, timeout=60) as response:
        return response.read()


def main():
    if len(sys.argv) != 2 or not re.fullmatch(r"\d+\.\d+\.\d+", sys.argv[1]):
        sys.exit(__doc__)
    version = sys.argv[1]
    release = f"https://github.com/{REPO}/releases/download/v{version}"
    sums = {}
    for line in fetch(f"{release}/SHA256SUMS").decode().splitlines():
        digest, name = line.split()
        sums[name] = digest
    source = hashlib.sha256(fetch(f"https://github.com/{REPO}/archive/refs/tags/v{version}.tar.gz")).hexdigest()
    file = lambda suffix: f"fetchcord-v{version}-{suffix}"

    write("aur/PKGBUILD", f"""\
# Maintainer: nyannoying1337 <17437302+nyannoying1337@users.noreply.github.com>
pkgname=fetchcord
pkgver={version}
pkgrel=1
pkgdesc="{ABOUT}"
arch=('x86_64' 'aarch64')
url="https://github.com/{REPO}"
license=('MIT')
depends=('gcc-libs')
makedepends=('cargo')
optdepends=('fastfetch: fuller hardware detection'
            'discord: the client fetchcord talks to')
# The C parts of the TLS library do not link with makepkg's LTO flags.
options=('!lto')
source=("$pkgname-$pkgver.tar.gz::$url/archive/refs/tags/v$pkgver.tar.gz")
sha256sums=('{source}')

prepare() {{
  cd "$pkgname-$pkgver"
  export RUSTUP_TOOLCHAIN=stable
  cargo fetch --locked --target "$(rustc -vV | sed -n 's/host: //p')"
}}

build() {{
  cd "$pkgname-$pkgver"
  export RUSTUP_TOOLCHAIN=stable
  export CARGO_TARGET_DIR=target
  cargo build --frozen --release -p fetchcord
}}

check() {{
  cd "$pkgname-$pkgver"
  export RUSTUP_TOOLCHAIN=stable
  cargo test --frozen --release -p fetchcord -p probe -p db -p rpc
}}

package() {{
  cd "$pkgname-$pkgver"
  install -Dm755 target/release/fetchcord "$pkgdir/usr/bin/fetchcord"
  # The menu entry starts the background app, not the terminal tool.
  sed 's/^Exec=fetchcord$/Exec=fetchcord app/' packaging/fetchcord.desktop |
    install -Dm644 /dev/stdin "$pkgdir/usr/share/applications/fetchcord.desktop"
  install -Dm644 packaging/fetchcord.svg "$pkgdir/usr/share/icons/hicolor/scalable/apps/fetchcord.svg"
  install -Dm644 LICENSE "$pkgdir/usr/share/licenses/$pkgname/LICENSE"
  install -Dm644 db/icons/NOTICE.md "$pkgdir/usr/share/licenses/$pkgname/NOTICE.md"
}}
""")

    write("homebrew/fetchcord.rb", f"""\
cask "fetchcord" do
  version "{version}"

  on_arm do
    sha256 "{sums[file('aarch64-apple-darwin.dmg')]}"
    url "https://github.com/{REPO}/releases/download/v#{{version}}/fetchcord-v#{{version}}-aarch64-apple-darwin.dmg"
  end
  on_intel do
    sha256 "{sums[file('x86_64-apple-darwin.dmg')]}"
    url "https://github.com/{REPO}/releases/download/v#{{version}}/fetchcord-v#{{version}}-x86_64-apple-darwin.dmg"
  end

  name "FetchCord"
  desc "{ABOUT}"
  homepage "https://github.com/{REPO}"

  auto_updates true

  app "fetchcord.app"

  zap trash: "~/Library/Application Support/fetchcord"

  caveats <<~EOS
    FetchCord is not signed with an Apple developer certificate. The first
    time it is opened, allow it under System Settings > Privacy & Security.
  EOS
end
""")

    identifier = "FetchCord.FetchCord"
    folder = file("x86_64-pc-windows-msvc")
    head = lambda kind: (f"PackageIdentifier: {identifier}\nPackageVersion: {version}\n")
    tail = lambda kind: f"ManifestType: {kind}\nManifestVersion: 1.6.0\n"
    write(f"winget/{identifier}.yaml", head("version") + "DefaultLocale: en-US\n" + tail("version"))
    write(f"winget/{identifier}.installer.yaml", head("installer") + f"""\
InstallerType: zip
NestedInstallerType: portable
NestedInstallerFiles:
- RelativeFilePath: {folder}\\fetchcord-app.exe
  PortableCommandAlias: fetchcord-app
- RelativeFilePath: {folder}\\fetchcord.exe
  PortableCommandAlias: fetchcord
Installers:
- Architecture: x64
  InstallerUrl: {release}/{folder}.zip
  InstallerSha256: {sums[folder + '.zip'].upper()}
""" + tail("installer"))
    write(f"winget/{identifier}.locale.en-US.yaml", head("locale") + f"""\
PackageLocale: en-US
Publisher: FetchCord
PublisherUrl: https://github.com/fetchcord
PackageName: FetchCord
PackageUrl: https://github.com/{REPO}
License: MIT
LicenseUrl: https://github.com/{REPO}/blob/master/LICENSE
PrivacyUrl: https://github.com/{REPO}/blob/master/PRIVACY.md
ShortDescription: {ABOUT}
Description: >-
  Shows distro, CPU, GPU, memory and more on your Discord profile as rotating cards,
  and answers the /specs command with your whole computer. Runs in the background
  with a tray icon. No accounts and no telemetry.
Tags:
- discord
- rich-presence
- hardware
- system-information
ReleaseNotesUrl: https://github.com/{REPO}/releases/tag/v{version}
""" + tail("defaultLocale"))


def write(path, text):
    target = ROOT / path
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(text)
    print("wrote", target.relative_to(ROOT.parent))


if __name__ == "__main__":
    main()
