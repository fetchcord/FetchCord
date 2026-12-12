cask "rigcord" do
  version "0.3.1"

  on_arm do
    sha256 "07f7f2e236f78d96deec298c70e4391f79673dc203358216f4b6d83b9879293e"
    url "https://github.com/nyannoying1337/rigcord/releases/download/v#{version}/rigcord-v#{version}-aarch64-apple-darwin.dmg"
  end
  on_intel do
    sha256 "e2b8d2e48235e8bef83e48473716810bf494297444451cf03ce4de08a491287a"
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
