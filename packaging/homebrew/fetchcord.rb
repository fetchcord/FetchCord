cask "fetchcord" do
  version "4.2.1"

  on_arm do
    sha256 "454956cdd8c21b3715eb9af2468d7f525bf2904997ce3a86153d95c188113880"
    url "https://github.com/fetchcord/FetchCord/releases/download/v#{version}/fetchcord-v#{version}-aarch64-apple-darwin.dmg"
  end
  on_intel do
    sha256 "fcde93c38e85c03113b2814dbfad430a08bcf52f7625395a022d94e8d4909bc6"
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
