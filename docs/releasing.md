# Releasing Headroom

Headroom publishes versioned macOS (`arm64`) releases via GitHub Actions (`.github/workflows/release.yml`), attaching a `.dmg`, a Sparkle/Homebrew `.zip`, `SHA256SUMS.txt`, and a signed Sparkle `appcast.xml`, then automatically updating `Casks/headroom.rb` in `mikestopcontinues/homebrew-tap`.

## 1Password Secrets Setup (`Cloud` Vault)

The release workflow loads all signing, notarization, Sparkle, and Homebrew tap secrets from your **`Cloud`** 1Password vault via `1Password/load-secrets-action@v5`. Each repository only needs **one** GitHub Repository Secret: **`OP_SERVICE_ACCOUNT_TOKEN`** (a read-only 1Password Service Account scoped to the `Cloud` vault).

### Vault Item Layout

Brand-shared items (`API Credential`) use `<brand>.<purpose>` (`msc.*`, with `devxp.*` parallel siblings ready whenever needed). App-specific items stay brand-independent (`<app>.<purpose>`) so moving an app between brands never requires renaming items or rotating Sparkle update keys.

| Item in `Cloud` Vault (`API Credential`) | Scope | Fields |
| :--- | :--- | :--- |
| `msc.apple-release-signing` *(or `devxp.apple-release-signing`)* | Shared across brand's Mac apps | `cert_p12_b64`, `cert_password`, `team_id`, `notary_apple_id`, `notary_app_password` |
| `msc.homebrew-tap` *(or `devxp.homebrew-tap`)* | Shared across brand's tap | `credential` |
| `headroom.sparkle` | Per-app (brand-independent) | `public_key`, `private_key` |

### Signing Mode (`ENABLE_DEVELOPER_ID`)

`.github/workflows/release.yml` defaults to `ENABLE_DEVELOPER_ID: 'false'` (ad-hoc signed releases + Sparkle EdDSA `appcast.xml` + Homebrew tap updates). When an active Apple Developer Program membership and `Developer ID Application` `.p12` are stored in `msc.apple-release-signing`, flip `ENABLE_DEVELOPER_ID: 'true'` to enable fail-closed Developer ID signing, Apple `notarytool` notarization, and stapling.

### Setting Up Each Item

1. **`msc.apple-release-signing`** (`API Credential`):
   - Create a **Developer ID Application** certificate in Xcode (**Settings → Accounts → Manage Certificates… → `+`**), export it from Keychain Access as `DeveloperID.p12`, and set `cert_p12_b64` to `base64 -i DeveloperID.p12 | tr -d '\n'` and `cert_password` to the export password.
   - Set `team_id` (10-char Apple Team ID), `notary_apple_id` (Apple ID email), and `notary_app_password` (app-specific password from `https://account.apple.com`).
2. **`msc.homebrew-tap`** (`API Credential`):
   - Create a fine-grained GitHub PAT (`https://github.com/settings/personal-access-tokens/new`) scoped solely to `mikestopcontinues/homebrew-tap` with **Contents: Read and write**, and store it in the built-in `credential` field.
3. **`headroom.sparkle`** (`API Credential`):
   - Generate once with Sparkle's `generate_keys --account headroom` and store the public key in `public_key` and exported private key in `private_key`.
4. **GitHub Repository Secret:**
   - Create a read-only 1Password Service Account for the `Cloud` vault and set it on the repo:
     ```bash
     gh secret set OP_SERVICE_ACCOUNT_TOKEN --repo mikestopcontinues/headroom
     ```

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

GitHub Actions runs `scripts/check`, loads secrets from `Cloud`, signs and notarizes `Headroom.app` + embedded CLI, generates `appcast.xml`, publishes the GitHub Release, and updates `Casks/headroom.rb` in `mikestopcontinues/homebrew-tap`.
