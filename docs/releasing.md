# Releasing Headroom

Headroom publishes versioned macOS (`arm64`) releases via GitHub Actions (`.github/workflows/release.yml`), attaching a `.dmg`, a Sparkle/Homebrew `.zip`, `SHA256SUMS.txt`, and a signed Sparkle `appcast.xml`, then automatically updating `Casks/headroom.rb` in `mikestopcontinues/homebrew-tap`.

## One-Time Release Secrets Setup (GitHub Repository Settings)

### 1. Apple Developer ID Signing & Notarization (zero Gatekeeper warnings)
1. In the Apple Developer portal, create a **Developer ID Application** certificate and export it from Keychain Access as `.p12`.
2. Base64-encode it: `base64 -i DeveloperID.p12 | pbcopy`.
3. Add these repository secrets:
   - `APPLE_DEVELOPER_ID_CERT_P12` — base64-encoded `.p12`
   - `APPLE_DEVELOPER_ID_CERT_PASSWORD` — password used when exporting `.p12`
   - `APPLE_TEAM_ID` — your 10-character Apple Developer Team ID
   - `APPLE_NOTARY_APPLE_ID` — your Apple ID email
   - `APPLE_NOTARY_APP_PASSWORD` — app-specific password from `appleid.apple.com`

### 2. Sparkle 2 Auto-Updates (EdDSA signing)
1. Generate a Sparkle EdDSA keypair once (using Sparkle's `generate_keys` from the Sparkle `2.11.0` release archive):
   - Export the private key string (`generate_keys -x /tmp/sparkle.key`) and store it in GitHub Secret `SPARKLE_PRIVATE_ED_KEY` (then securely delete `/tmp/sparkle.key`).
   - Store the public key string in GitHub Secret `SPARKLE_PUBLIC_ED_KEY`.

### 3. Automatic Homebrew Tap Updates
1. Create a fine-grained GitHub Personal Access Token with **Contents: Read and write** on `mikestopcontinues/homebrew-tap`.
2. Store it in GitHub Secret `HOMEBREW_TAP_TOKEN`.

## Cutting a Release

```bash
scripts/bump-version 0.2.0
# Update CHANGELOG.md with a `## [0.2.0] - YYYY-MM-DD` section
scripts/check
git add core/Cargo.toml apps/macos/project.yml CHANGELOG.md
git commit -m "Release v0.2.0"
git tag v0.2.0
git push origin master --tags
```

GitHub Actions builds, tests, signs, notarizes, publishes the GitHub Release + `appcast.xml`, and opens/pushes the updated `Casks/headroom.rb` to `mikestopcontinues/homebrew-tap`.
