cask "dev-commander" do
  version "1.6.0"
  sha256 "0bd0164a4e723232fc17ac0a6d40dba26b25a001e0bce664eef0015d82eca65b"

  url "https://github.com/krocon/dev-commander/releases/download/v#{version}/Dev.Commander_#{version}_universal.dmg",
      verified: "github.com/krocon/dev-commander/"
  name "Dev Commander"
  desc "Fast cross-platform native IDE and AI agent workbench built with Tauri 2 and Rust"
  homepage "https://github.com/krocon/dev-commander"

  livecheck do
    url :url
    strategy :github_latest
  end

  auto_updates true
  depends_on macos: ">= :monterey"

  app "Dev Commander.app"

  zap trash: [
    "~/Library/Application Support/io.github.krocon.devcommander",
    "~/Library/Caches/io.github.krocon.devcommander",
    "~/Library/Preferences/io.github.krocon.devcommander.plist",
    "~/Library/Saved Application State/io.github.krocon.devcommander.savedState",
  ]
end
