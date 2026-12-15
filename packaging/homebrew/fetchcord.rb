cask "fetchcord" do
  version "4.1.0"

  on_arm do
    sha256 "cfdc160ae25eacec053569f83bdc530ccab8b2ad0fd925dde23061c209cf1d9d"
    url "https://github.com/fetchcord/FetchCord/releases/download/v#{version}/fetchcord-v#{version}-aarch64-apple-darwin.dmg"
  end
  on_intel do
    sha256 "ff84934319d1a95d3781ac3913e5e40ce9b2329ee69ecc85c1a12188dc8acc2d"
    url "https://github.com/fetchcord/FetchCord/releases/download/v#{version}/fetchcord-v#{version}-x86_64-apple-darwin.dmg"
  end

  name "FetchCord"
  desc "Show your system information as Discord Rich Presence"
  homepage "https://github.com/fetchcord/FetchCord"

  auto_updates true

  app "fetchcord.app"

  zap trash: "~/Library/Application Support/fetchcord"

  caveats <<~EOS
    FetchCord is not signed with an Apple developer certificate. The first
    time it is opened, allow it under System Settings > Privacy & Security.
  EOS
end
