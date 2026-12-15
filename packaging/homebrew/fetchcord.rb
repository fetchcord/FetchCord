cask "fetchcord" do
  version "4.0.0"

  on_arm do
    sha256 "8aa4cddb7bafd0cc7cc845a59e574f83fb87cb39eb0766089e2669a1e965887f"
    url "https://github.com/fetchcord/FetchCord/releases/download/v#{version}/fetchcord-v#{version}-aarch64-apple-darwin.dmg"
  end
  on_intel do
    sha256 "7895442e5cc3be2fa20af9de43228ef1c7df53d670ae64f64084ef15f1a78aa0"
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
