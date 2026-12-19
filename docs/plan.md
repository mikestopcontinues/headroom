# AI Swap Implementation Plan

## Current Milestones

1. **Workspace & Build Spine**
   - Cargo workspace (`core/Cargo.toml`: `ai-swap-core`, `ai-swap-cli`, `uniffi-bindgen-swift`)
   - SwiftPM UniFFI wrapper (`core/swift/Package.swift`) + `scripts/build-core`
   - `apps/shared` (`AiSwapKit`) + `apps/macos/project.yml` + `scripts/check` + `scripts/install`
2. **Rust Core (`core/ai-swap-core`)**
   - Domain models, reserve evaluation & alert hysteresis (`model.rs`, `reserve.rs`)
   - Atomic state/settings store, `chmod 700` vault, macOS Keychain adapter (`store.rs`)
   - Safe GUI process lifecycle + Rex terminal pane discovery/restart (`process.rs`, `rex.rs`)
   - 4 provider adapters (`claude`, `codex`, `antigravity`, `grok_build`) + `cswap`/`cdswap`/`codex-auth` importers (`importers.rs`)
   - Conservative usage pollers (`usage.rs`) + UniFFI facade (`handle.rs`)
3. **Companion CLI (`core/ai-swap-cli`)**
   - `ai-swap status`, `accounts`, `capture`, `switch`, `login`, `import`, `usage`, `reserve`, `rex`
4. **Native macOS Menu Bar App (`apps/macos` + `apps/shared`)**
   - `AiSwapKit` pure presentation helpers + unit tests
   - `AppModels` (`AppModel`, `CoreClient` protocol, background polling, sleep/wake refresh, `UNUserNotificationCenter`, `SMAppService` Launch at Login) + unit tests
   - SwiftUI views: `AiSwapApp` (`MenuBarExtra(.window)` + Settings `Window`), `MenuBarLabel` (compact icon + health dot + optional 1–3 pinned `glyph + % left` meters), `PopoverView` (4 expanded provider cards, inline account rows with parked `% left` & refresh dates, reserve floor tick mark, Force Quit & Retry sheet/banner, Rex busy-pane banner, Capture/Login/Import/Refresh), `SettingsView`
5. **Verification & Safe Migration Handoff**
   - Full `scripts/check` pass (zero warnings, all Rust + Swift tests passing)
   - Smoke-test `ai-swap` CLI against isolated temp data dir + live read-only `agy usage --json` & `rex` discovery
   - Pause before uninstalling `claude-swap`, `cdswap`, and `@loongphy/codex-auth` until Mike verifies live switching in `AI Swap.app`
