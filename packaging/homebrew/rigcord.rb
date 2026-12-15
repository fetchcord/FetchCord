cask "rigcord" do
  version "0.5.1"

  on_arm do
    sha256 "04e28780e3fb6aab85fa7bafc252401ca44c87c01b5fb5dc46da385b6b788395"
    url "https://github.com/nyannoying1337/rigcord/releases/download/v#{version}/rigcord-v#{version}-aarch64-apple-darwin.dmg"
  end
  on_intel do
    sha256 "90a6f48bd687e46feefb00fc7ce088ddfebfab413a5fe02890c010c9e013e112"
    url "https://github.com/nyannoying1337/rigcord/releases/download/v#{version}/rigcord-v#{version}-x86_64-apple-darwin.dmg"
  end

  name "rigcord"
  desc "Show your system information as Discord Rich Presence"
  homepage "https://github.com/nyannoying1337/rigcord"

  auto_updates true

  app "rigcord.app"

  zap trash: "~/Library/Application Support/rigcord"

  caveats <<~EOS
    rigcord is not signed with an Apple developer certificate. The first
    time it is opened, allow it under System Settings > Privacy & Security.
  EOS
end
