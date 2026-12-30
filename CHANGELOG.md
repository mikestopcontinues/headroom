# Changelog

All notable changes to **Headroom** are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.0] - 2026-12-30

### Added
- **Encrypted local vault with single Keychain master key:** Vaulted OAuth credentials are now stored as `chmod 0600` `AES-256-GCM-SIV` `.enc` files inside `chmod 0700` `<data_dir>/vault/<provider>/<slot_id>/`, unlocked by a single 256-bit `headroom.vault.master-key` Keychain entry cached in memory per process (eliminating repeated Keychain prompts across polls and rebuilds).
- **Automatic parked-account OAuth token refresh:** Refreshes expired OAuth tokens automatically across Claude, Codex, Grok Build, and parked Antigravity accounts (polling parked `agy` slots via isolated file token storage without touching live Keychain or active sessions).
- **Isolated Antigravity CLI login:** Added `headroom login antigravity --slot <account>` (with `--isolated` and `--no-browser`) to re-authenticate or add parked Antigravity slots without quitting `Antigravity.app` or interrupting running agents.
- **Configurable global usage thresholds:** Replaced per-account reserves and notifications with global **Caution** (default 40%, yellow) and **Low** (default 20%, orange) thresholds in Settings, with **Out** (0%) in red and live 30-second countdown timers that roll over to `Reset` / `100%` once a window expires.
- **Side-by-side `Headroom Dev.app` workflow (`scripts/dev`):** Installs a debug build with light-gray icons, mirrors production settings/state/vault on launch, and never registers as a login item.

### Changed
- **Hybrid post-quantum TLS 1.3:** Migrated `headroom-core` from `reqwest 0.12` (`ring`) to `reqwest 0.13` + `rustls` (`aws-lc-rs`, `prefer-post-quantum`, `X25519MLKEM768`).
- **Popover & menu bar polish:** Updated active account indicators to theme-adaptive high-contrast circles with explicit `✓` (white in Dark Mode, solid black in Light Mode), regular-weight account labels, aligned inset quota rows, hover/press affordances across controls, clean `Version X.Y.Z` display, and minimum colored meter bumps on low/out bars in both the menu bar and popover.
- **Documentation:** Updated Homebrew instructions to use the fully qualified `mikestopcontinues/tap/headroom` cask token (avoiding a collision with official `homebrew/cask/headroom`) and added an updated README screenshot.

### Fixed
- **GUI app quit & relaunch on switch:** Fixed JXA `NSRunningApplication` `terminate` / `forceTerminate` invocation (zero-argument Objective-C getters must be accessed as properties rather than called with `()`), which previously aborted switches on the first click and skipped relaunching the provider app.
- **Popover orange color accuracy:** Prevented macOS `MenuBarExtra(.window)` `plusLighter` vibrancy from shifting Dark Mode `.orange` meters to yellow while preserving native vibrant green, yellow, and red colors.
- **Light Mode visibility:** Fixed the `HEADROOM` header title color and selected account checkmarks in Light Mode.
- **Stable CLI Keychain identity:** Codesigned the embedded `cli` binary with explicit identifier `dev.headroom.Headroom.cli` so Keychain authorization persists across rebuilds.

## [0.1.0] - 2026-12-22

### Added
- Native macOS menu bar app (`Headroom.app`) and embedded companion CLI (`headroom`) backed by a `#![forbid(unsafe_code)]` Rust core over UniFFI.
- Subscription switching, graceful GUI app restarts (with safe abort on timeout and manual Force Quit & Retry), and fail-closed Rex terminal pane restarts for **Claude**, **Codex**, **Antigravity**, and **Grok Build**.
- Live per-window quota usage bars (`1w` before `5h`), compact reset countdowns, minimum personal reserve floors with 20% amber warning band and once-per-window macOS notifications, and 60-second stale-while-revalidate open-popover polling.
- Banked rate-limit reset credit detection and one-click redemption (`Reset (N)`) for Codex, Claude, and Grok Build.
- One-step zero-revocation account enrollment (`+` button / `headroom add <provider>`) launching in the default terminal (preferring Rex).
- Optical-size 1980s CRT studio monitor macOS `AppIcon` (`scripts/build-icon`), Sparkle 2 auto-updates, GitHub Releases packaging, and Homebrew Cask distribution.
