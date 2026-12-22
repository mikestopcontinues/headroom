# Contributing to Headroom

Contributions are welcome. Headroom is a macOS menu bar utility built from a `#![forbid(unsafe_code)]` Rust core (`core/headroom-core`), a thin Rust CLI (`core/headroom-cli`), a pure Swift presentation package (`apps/shared`), and a native SwiftUI shell (`apps/macos`).

## Prerequisites

- macOS 15+ on Apple Silicon (`arm64`)
- Xcode 16+ (with Swift 6)
- Rust toolchain (`1.99+`) with `aarch64-apple-darwin`
- `xcodegen` (`brew install xcodegen`)
- Optional (only when regenerating the app icon): `librsvg` (`brew install librsvg`) + Python 3

## Local Verification

Run the full validation gate before opening a pull request:

```bash
scripts/check
```

This checks Rust formatting, `clippy --all-targets -D warnings`, Rust unit tests, UniFFI XCFramework generation, `HeadroomKit` Swift tests, `swift-format --strict`, XcodeGen project generation, and an Xcode Debug build + `AppModelsTests` with warnings treated as errors.

Local builds default to ad-hoc code signing (`apps/macos/Signing.xcconfig`) so you do not need an Apple Developer account to build and test. To use a stable Apple Development team for local installs (`scripts/install`), copy `apps/macos/Local.xcconfig.example` to `apps/macos/Local.xcconfig` (gitignored) and set `DEVELOPMENT_TEAM`.

## Engineering Guidelines

- Never log, print, or pass credentials/tokens in command-line arguments (`argv`).
- Keep pure domain logic (reserve evaluation, quota ordering, formatting) cleanly separated from macOS I/O and covered by unit tests that never touch live user credentials or Keychain items.
- Do not add browser-cookie scraping; stay strictly within official CLI/app OAuth tokens and Keychain items.
