cask "rigcord" do
  version "0.4.0"

  on_arm do
    sha256 "8a797d02785ae0a8a6b95b40528582a12f4c030f541d509eca769561cf62215e"
    url "https://github.com/nyannoying1337/rigcord/releases/download/v#{version}/rigcord-v#{version}-aarch64-apple-darwin.dmg"
  end
  on_intel do
    sha256 "6ffff4f03909236487ae5ca7928fddcab2be5ade8978b407e1c064cff0e9496b"
    url "https://github.com/nyannoying1337/rigcord/releases/download/v#{version}/rigcord-v#{version}-x86_64-apple-darwin.dmg"
  end

  name "rigcord"
  desc "Show your system information as Discord Rich Presence"
  homepage "https://github.com/nyannoying1337/rigcord"

  app "rigcord.app"

  zap trash: "~/Library/Application Support/rigcord"

  caveats <<~EOS
    rigcord is not signed with an Apple developer certificate. The first
    time, right-click it in Applications and choose Open.
  EOS
end
