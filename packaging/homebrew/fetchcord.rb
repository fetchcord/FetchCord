cask "fetchcord" do
  version "4.0.0"

  on_arm do
    sha256 "0000000000000000000000000000000000000000000000000000000000000000"
    url "https://github.com/fetchcord/FetchCord/releases/download/v#{version}/fetchcord-v#{version}-aarch64-apple-darwin.dmg"
  end
  on_intel do
    sha256 "0000000000000000000000000000000000000000000000000000000000000000"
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
