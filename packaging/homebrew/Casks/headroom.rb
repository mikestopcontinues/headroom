cask "headroom" do
  version "{{VERSION}}"
  sha256 "{{SHA256}}"

  url "https://github.com/mikestopcontinues/headroom/releases/download/v#{version}/Headroom-#{version}-arm64.zip"
  name "Headroom"
  desc "Menu bar utility and CLI to switch AI subscriptions and protect personal reserve capacity"
  homepage "https://github.com/mikestopcontinues/headroom"

  auto_updates true
  depends_on macos: ">= :sequoia"
  depends_on arch: :arm64

  app "Headroom.app"
  binary "#{appdir}/Headroom.app/Contents/MacOS/cli", target: "headroom"

  caveats <<~EOS
    Headroom releases are currently ad-hoc signed (not Apple-notarized).
    Install with --no-quarantine, or clear Gatekeeper quarantine after installing:
      xattr -dr com.apple.quarantine "#{appdir}/Headroom.app"
  EOS

  zap trash: [
    "~/Library/Application Support/Headroom",
    "~/Library/Preferences/dev.headroom.Headroom.plist",
    "~/Library/Caches/dev.headroom.Headroom",
  ]
end
