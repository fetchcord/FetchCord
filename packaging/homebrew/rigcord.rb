cask "rigcord" do
  version "0.3.2"

  on_arm do
    sha256 "e30f7ff24d0940397a078615fd28ab4a10563239c3600f4aa67b25e21029944c"
    url "https://github.com/nyannoying1337/rigcord/releases/download/v#{version}/rigcord-v#{version}-aarch64-apple-darwin.dmg"
  end
  on_intel do
    sha256 "24ce8904ca66a18691f2df8ff7ab84ac5234b5cf216fd4bb0555d1423c041a5d"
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
