cask "rigcord" do
  version "0.5.0"

  on_arm do
    sha256 "739553ff8e224398cba3ce76bfd265f31a72132e7567c759c87196abb18ba0cc"
    url "https://github.com/nyannoying1337/rigcord/releases/download/v#{version}/rigcord-v#{version}-aarch64-apple-darwin.dmg"
  end
  on_intel do
    sha256 "ba5473d68d28a8c21f1233effa658873e59057ade190009762442d88932b10f7"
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
