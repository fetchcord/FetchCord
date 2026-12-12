cask "rigcord" do
  version "0.4.1"

  on_arm do
    sha256 "c19e0eb024d9a2123235a125d84b78f412c809a0d01c845e776699c3f886d922"
    url "https://github.com/nyannoying1337/rigcord/releases/download/v#{version}/rigcord-v#{version}-aarch64-apple-darwin.dmg"
  end
  on_intel do
    sha256 "594cd7cb3818464d20771f8dc63b092d0986e90d47ab0b8e98f6a122257308e4"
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
