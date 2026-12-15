cask "fetchcord" do
  version "4.2.0"

  on_arm do
    sha256 "1168693726df4a4e90e84a9d51893a4fb37c42f11d52e51dade2b98764130ba8"
    url "https://github.com/fetchcord/FetchCord/releases/download/v#{version}/fetchcord-v#{version}-aarch64-apple-darwin.dmg"
  end
  on_intel do
    sha256 "8ac67c43ced58014d23a4c675fa0330cc5684fc152e9e3cdd723b0695c2971b4"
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
