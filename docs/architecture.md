# AI Swap Architecture

## Overview

AI Swap uses a native SwiftUI macOS menu bar shell (`LSUIElement`) backed by a single `#![forbid(unsafe_code)]` Rust core exposed via UniFFI (`0.32.2`), paired with a thin `ai-swap` CLI binary over the same Rust crate.

```text
┌──────────────────────────────┐     ┌─────────────────────────┐
│  apps/macos/AiSwap (SwiftUI) │     │ core/ai-swap-cli (clap) │
│  MenuBarExtra(.window)       │     └────────────┬────────────┘
│  SettingsView · AppModels    │                  │
└──────────────┬───────────────┘                  │
               │ UniFFI (AiSwapCoreFFI.xcframework)
               ▼                                  ▼
┌──────────────────────────────────────────────────────────────┐
│                  core/ai-swap-core (Rust)                    │
│  handle · model · reserve · store · process · rex · usage    │
│  providers/{claude,codex,antigravity,grok_build} · importers │
└──────────────────────────────────────────────────────────────┘
```

## Module Boundaries & Ownership

- **`model.rs`**: Closed domain enums (`Provider`, `ReserveHealth`, `QuotaWindowKind`, `RexPaneState`, `AppRestartPolicy`) and UniFFI-exported records (`AccountSummary`, `ProviderCard`, `UsageSnapshot`, `SwitchOutcome`, `ReserveAlert`, `AppSettings`). No catch-all wildcard matches on internal domain enums.
- **`reserve.rs`** (pure core): Evaluates tightest remaining quota window (`min(remaining_percent)` across active windows) against each account's single `%` reserve floor:
  - `Healthy`: `remaining > floor + 10%` (or `floor == 0`)
  - `Approaching`: `floor < remaining <= floor + 10%`
  - `Breached`: `remaining <= floor`
  - Alert hysteresis: fires once per reset window (`reset_at` key) when crossing into `Breached`; re-arms only when `reset_at` advances or `remaining >= floor + 5%`.
- **`store.rs`**:
  - Atomic JSON writes (`write temp -> fsync -> rename`) for `state.json` and `settings.json` inside the configuration-scoped data directory (`~/Library/Application Support/AI Swap` for Release, `~/Library/Application Support/AI Swap Dev` for Debug, or `AI_SWAP_DATA_DIR` override for tests/CLI).
  - Parked OAuth secrets are stored in macOS Keychain via `/usr/bin/security` under a scoped service (`ai-swap.<provider>.<slot_id>` — never logged or printed).
  - Targeted Electron session files are stored in a `chmod 700` vault directory (`<data_dir>/vault/<provider>/<slot_id>/`).
- **`providers/`**:
  - **Claude**: Swaps `~/.claude.json` (`oauthAccount` field only, preserving `projects`/`mcpServers`), macOS Keychain `"Claude Code-credentials"` (and NFC-hashed `CLAUDE_CONFIG_DIR` variant if set), and targeted `Claude.app` files in `~/Library/Application Support/Claude/` (`config.json`'s 5 login keys: `oauth:tokenCache`, `oauth:tokenCacheV2`, `lastKnownAccountUuid`, `bootSidebarPlaceholder`, `bootSideSessions`; `Cookies`, `Cookies-journal`, `cowork-enabled-cli-ops.json`, `IndexedDB/`). Leaves Electron `Local Storage` shared.
  - **Codex**: Swaps `~/.codex/auth.json`, targeted Electron auth files in `~/Library/Application Support/Codex/` (`Cookies`, `Cookies-journal`, `Preferences`, `Partitions/codex-browser-app/{Cookies,Cookies-journal,Preferences}`), and restarts `/Applications/ChatGPT.app` (`com.openai.codex`) + `~/.codex/packages/app-server-daemon/`.
  - **Antigravity**: Swaps targeted `Antigravity.app` files (`Cookies`, `Cookies-journal`, `Local Storage`, `Session Storage`, `app_storage.json`, `credential-user-scope`) and restarts `Antigravity.app` (`com.google.antigravity`).
  - **Grok Build**: Swaps `~/.grok/auth.json` and restarts `Grok Build.app` (`com.todesktop.230313mzl4w4u92`).
  - Every switch first **saves back** the outgoing active account's refreshed credentials into its vault slot before swapping in the target slot.
- **`process.rs`**:
  - Inspects running GUI apps by bundle ID via `NSRunningApplication.runningApplicationsWithBundleIdentifier` (through `osascript -l JavaScript`).
  - Graceful quit (`app.terminate()`) with a 5-second poll (`kill -0`). If the app is still alive after 5 seconds and `force_quit == false`, **aborts the switch safely** with `CoreError::AppQuitTimedOut { app_name, bundle_id }` so the UI can present a manual **Force Quit & Retry** button. Never performs silent `SIGKILL`.
  - Relaunches previously-running apps via `open -b <bundle_id>` after swap completes.
- **`rex.rs`**:
  - Enumerates Rex sessions (`rex ls --json`) and blocks (`rex block ls -s <session> --json`).
  - Calls `rex block call process`, `program_status`, and `program_resume_records` per terminal block to detect foreground `claude`, `codex`, `agy`, or `grok` processes and their live state (`idle`, `working`, `done`, `blocked`, `error`).
  - On provider switch: for `idle`/`done` panes, sends `ctrl+[KeyC]` / exit and relaunches using the trusted chosen `program_resume_records` command (appending `--allow-account-switch` for Claude when needed) or provider default (`claude --continue --allow-account-switch`, `codex resume --last`, `agy --continue`, `grok --continue`). Leaves `working` panes untouched and returns them in `SwitchOutcome.busy_rex_panes` for a 1-click "Restart when ready" action.
- **`usage.rs`**:
  - Conservative polling (default 5 min, configurable 5–10 min, HTTP 429 exponential backoff, manual refresh, sleep/wake aware in Swift `AppModel`).
  - Zero browser-cookie scraping: uses official `agy usage --json` for active Antigravity and OAuth endpoints (`api.anthropic.com/api/oauth/usage`, `chatgpt.com/backend-api/wham/usage`, `cli-chat-proxy.grok.com/v1/billing?format=credits` + `/v1/billing`) for active and parked tokens, with graceful unavailable/cached fallback and optional manual reset date override.
- **`importers.rs`**:
  - Non-destructive, idempotent one-time importers for `cswap` (`~/.claude-swap-backup/`), `cdswap` (`~/.local/state/cdswap/logins/`), and `codex-auth` (`~/.codex/accounts/registry.json`).

## Debug / Release Isolation & Signing

- Both Debug and Release sign with `CODE_SIGN_STYLE: Automatic`, `CODE_SIGN_IDENTITY: "Apple Development"`, `DEVELOPMENT_TEAM: B3ZYRMP783` for stable Keychain ACLs across rebuilds.
- Debug uses `dev.aiswap.AiSwap.Development` (`AI Swap Dev`, data folder `AI Swap Dev`) and Release uses `dev.aiswap.AiSwap` (`AI Swap`, data folder `AI Swap`).
- Unit tests run in `cargo test`, `swift test` (`apps/shared`), and `AppModelsTests` (mocked `CoreClient`), never touching live credentials or Keychain items.
