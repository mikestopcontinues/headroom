# Headroom Architecture

## Overview

Headroom is a native SwiftUI macOS menu bar utility (`LSUIElement`) backed by a single `#![forbid(unsafe_code)]` Rust core exposed via UniFFI (`0.32.2`), paired with a thin `headroom` CLI binary embedded directly inside `/Applications/Headroom.app/Contents/MacOS/cli` (symlinked at `~/.local/bin/headroom`).

```text
┌───────────────────────────────┐     ┌──────────────────────────┐
│ apps/macos/Headroom (SwiftUI) │     │ core/headroom-cli (clap) │
│ MenuBarExtra(.window)         │     └────────────┬─────────────┘
│ SettingsView · AppModels      │                  │
└──────────────┬────────────────┘                  │
               │ UniFFI (HeadroomCoreFFI.xcframework)
               ▼                                   ▼
┌──────────────────────────────────────────────────────────────┐
│                 core/headroom-core (Rust)                    │
│ handle · model · quota · resets · store · process · rex      │
│ usage · providers/{claude,codex,antigravity,grok_build}      │
└──────────────────────────────────────────────────────────────┘
```

## Module Boundaries & Ownership

- **`model.rs`**: Closed domain enums (`Provider`, `UsageLevel`, `QuotaWindowKind`, `RexPaneState`) and UniFFI-exported records (`AccountView`, `ProviderCard`, `UsageSnapshot`, `ResetCredit`, `ResetOutcome`, `AddAccountPrep`, `SwitchOutcome`, `AppSettings`).
- **`quota.rs`** (pure core): Evaluates effective remaining capacity (rolling expired `resets_at_iso <= now` windows over to `100%`) against global `AppSettings` thresholds:
  - `Healthy` (green): `remaining > caution_threshold_percent` (default `40%`)
  - `Caution` (yellow): `low_threshold_percent < remaining <= caution_threshold_percent` (default `21%..=40%`)
  - `Low` (orange): `0% < remaining <= low_threshold_percent` (default `1%..=20%`)
  - `Out` (red): `remaining <= 0%`
- **`store.rs`**:
  - Cross-process advisory `File::lock()` on `<data_dir>/.headroom.lock` with fresh disk reloads per transaction so `Headroom.app` and `headroom` CLI never clobber each other.
  - Atomic JSON writes (`write temp -> fsync -> rename`) for `state.json` and `settings.json` inside `~/Library/Application Support/Headroom` (Release), `~/Library/Application Support/Headroom Dev` (Debug), or `HEADROOM_DATA_DIR`.
  - Parked OAuth secrets are encrypted at rest (`AES-256-GCM-SIV` with slot/provider-bound AAD via `aws-lc-rs`, `chmod 600` `.enc` files inside `chmod 700` `<data_dir>/vault/<provider>/<slot_id>/`) unlocked by a single 256-bit master key stored in macOS Keychain (`headroom.vault.master-key`) and cached in memory per process (zero secrets in process `argv` or logs).
  - Targeted Electron session files stored in a `chmod 700` vault directory (`<data_dir>/vault/<provider>/<slot_id>/`) using staged atomic directory replacement (`replace_dir_atomic`).
- **`providers/`**:
  - **Claude**: Swaps `~/.claude.json["oauthAccount"]`, Keychain `"Claude Code-credentials"` (and NFC-hashed `CLAUDE_CONFIG_DIR` variant), and targeted `Claude.app` files (`config.json` 5 login keys, `Cookies`, `Cookies-journal`, `cowork-enabled-cli-ops.json`, `IndexedDB/`). Leaves `Local Storage` shared.
  - **Codex**: Swaps `~/.codex/auth.json`, targeted Electron auth files in `~/Library/Application Support/Codex/`, and restarts `ChatGPT.app` (`com.openai.codex`) + `app-server-daemon`.
  - **Antigravity**: Swaps Keychain `(gemini, antigravity-unified)`, `~/.gemini/antigravity-unified-session`, and targeted `Antigravity.app` files (`Cookies`, `Cookies-journal`, `app_storage.json`, `credential-user-scope`, `Local Storage`, `Session Storage`).
  - **Grok Build**: Swaps `~/.grok/auth.json` and restarts `Grok Build.app` (`com.todesktop.230313mzl4w4u92`).
  - Zero-revocation enrollment (`prepare_add_account` / `+` button / `headroom add <provider>`): quits running GUI app (10s timeout, aborts safely with Force Quit & Retry), saves back the active account, clears *only* local live credentials without calling server-side logout, and runs official login + auto-capture in the user's default terminal (preferring Rex via `rex run -s <active_session>`).
- **`usage.rs` & `resets.rs`**:
  - 60-second stale-while-revalidate refresh on popover open + 60s cadence while open (invalidating immediately when any window's reset time passes); Settings background interval (5–15 min) when closed; sleep/wake aware; HTTP 429 15-minute backoff; automatic OAuth token refresh and vault write-back across Claude, Codex, Grok Build, and parked Antigravity slots (via isolated `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=1 agy --no-server usage --json`); zero browser-cookie scraping.
  - Banked rate-limit reset reads and redemptions for Codex (`/wham/rate-limit-reset-credits` + `/consume`), Claude (`cedar_ember` / `juniper_tide` + `/reset_rate_limits`), and Grok Build (`ConsumerUiSvc` gRPC-Web).
- **`rex.rs`**:
  - Fail-closed Rex pane discovery (`rex ls`, `rex block ls`, `process`, `program_status`, `program_resume_records`). Auto-restarts `idle`/`done` panes with session resume; leaves `working` and `unknown` panes untouched with a 1-click Restart action.

## App Bundle, Icon & Isolation

- **Self-contained bundle:** `scripts/install` embeds the signed `headroom` CLI at `/Applications/Headroom.app/Contents/MacOS/cli`, verifies `codesign --verify --deep --strict`, and atomically symlinks `~/.local/bin/headroom` to it.
- **Optical-size AppIcon (`assets/icon/` + `scripts/build-icon`):** 1980s Sony PVM CRT squircle icon (`4B-2 PVM Venetian Spectrum`) tuned at three optical tiers (`128–1024px` hero, `32–64px` medium without scanlines, `16px` simplified 3-band micro).
- **Debug / Release isolation:** Local signing is configured via gitignored `apps/macos/Local.xcconfig` (defaulting to ad-hoc in `Signing.xcconfig` for contributors); Debug uses `dev.headroom.Headroom.Development` / `Headroom Dev`, Release uses `dev.headroom.Headroom` / `Headroom`.
