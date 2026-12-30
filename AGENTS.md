# Headroom Project Instructions

- **Verification gate:** Run `scripts/check` before committing any code change (checks Rust fmt/clippy/tests, Release XCFramework + Swift bindings, `HeadroomKit` tests, `swift-format lint --strict`, XcodeGen, and macOS build + `AppModelsTests` with warnings as errors).
- **Release on every change:** After every committed change to `master`, bump the semantic version with `scripts/bump-version <semver>` (patch for fixes/tweaks, minor for new features), add a dated entry to `CHANGELOG.md`, run `scripts/check`, commit `"Release v<semver>"`, tag `v<semver>`, push `origin master --tags` (so GitHub Actions publishes the GitHub Release, Sparkle `appcast.xml`, and Homebrew tap update), and reinstall locally via `scripts/install`.
- **UI conventions:**
  - Never bold account names in the popover or Settings.
  - Keep active account checkmarks high-contrast with an explicit `✓` (solid white circle + black check in Dark Mode; solid black circle + white check in Light Mode).
  - Preserve a tiny colored bump on `0%` and low single-digit meter bars without tinting the neutral gray track; keep `.green`, `.yellow`, and `.red` on native SwiftUI vibrant system colors and lift only Dark Mode orange to avoid `plusLighter` yellow shift.
- **Security & macOS hygiene:**
  - Never log, print, or pass secrets/tokens in process `argv`.
  - Keep vaulted slot secrets encrypted at rest (`AES-256-GCM-SIV`) under the single Keychain master key (`headroom.vault.master-key`); never add legacy per-slot Keychain fallbacks.
  - In JXA `NSRunningApplication` scripts, invoke zero-argument Objective-C methods (`terminate`, `forceTerminate`) via property access (`void app.terminate;`), never `()`.
