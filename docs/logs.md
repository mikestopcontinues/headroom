# AI Swap Log

## 2026-12-19

- Completed full design interview (`grilling`) settling scope and architecture:
  - macOS-only native SwiftUI `MenuBarExtra(.window)` + UniFFI (`0.32.2`) + `#![forbid(unsafe_code)]` Rust core (`Emdasher` pattern without Terrazzo or event sourcing), plus companion `ai-swap` CLI and Launch at Login (`SMAppService`).
  - 4 providers in scope: Claude (`Claude.app` + `claude`), Codex (`ChatGPT.app` / `com.openai.codex` + `codex` + `app-server-daemon`), Antigravity (`Antigravity.app` + `agy`), Grok Build (`Grok Build.app` + `grok`). Out of scope: Zed, Grok Bot, Gemini, `pi`.
  - Targeted Electron auth/session file swaps + macOS Keychain for parked OAuth tokens, graceful 5s quit with abort-on-timeout + manual Force Quit & Retry, and Rex scripting (`idle`/`done` panes auto-restarted with resume; `working` panes flagged).
  - Single `% remaining` reserve floor per account against tightest active window, amber approaching (`+10%`), single macOS notification at floor crossing per reset window, conservative OAuth + `agy usage --json` polling for active and parked accounts (no browser-cookie scraping).
  - Non-destructive importers for `cswap`, `cdswap`, and `codex-auth`; hold uninstall of old tools until live switching is verified.
- Initialized `~/Code/ai-swap` on `master`.
- Built initial implementation across `core/ai-swap-core`, `core/ai-swap-cli`, `core/uniffi-bindgen-swift`, `core/swift`, `apps/shared` (`AiSwapKit`), `apps/macos` (`AppModels`, `AiSwap`), and `scripts/{build-core,check,install}`.
- Ran `hydrogen` security & architecture review and resolved all 11 findings:
  - Cross-process advisory file locking (`File::lock()`) + fresh disk reloads so `AI Swap.app` and `ai-swap` CLI never clobber state.
  - Fail-closed Rex pane state (`Unknown` on error/missing status) and foreground process verification before relaunch.
  - Zero Keychain secrets in process `argv` (`Security.framework` for `ai-swap.vault.*` and large items; `/usr/bin/security -i` stdin for small external CLI items).
  - Staged atomic directory replacement (`replace_dir_atomic`), complete credential layer clearing for partial slots, and rollback on `restore_slot` failure.
  - Live-first credential lookup for active-account usage polling, 5-minute timestamp bucketing + monotonic reset-window alert re-arming.
  - Off-main-actor UniFFI calls in `AppModel`, coalesced pending refreshes, `NSAppleEventsUsageDescription`, and atomic CLI staging in `scripts/install`.
- Verified end-to-end with `scripts/check` (Rust fmt/clippy/12 tests, XCFramework + UniFFI Swift bindings, `AiSwapKit` 3 tests, `swift-format --strict`, XcodeGen, and Xcode Debug build + `AppModelsTests` with `SWIFT_TREAT_WARNINGS_AS_ERRORS=YES`).

## 2026-12-20 — 2026-12-22

- Added Antigravity & Grok Build auto-import, automatic xAI OIDC token refresh, banked rate-limit reset credit discovery & redemption (`Reset (N)`), flat backdrop-free monochrome vector service icons, dual vertical menu bar meters (`1w` before `5h`, green/amber/red at 20% amber threshold, AI pinched star when unpinned), per-meter popover progress rows, 10s auto-hiding warning bar, 60s open-popover SWR refresh, canonical single-pane Settings, and stable alphabetical account sorting.
- Added one-step always-capture zero-revocation add flow (`+` button and `headroom add <provider>`) launching in default terminal (Rex via `rex run -s <active_session>`).
- Uninstalled old switchers (`claude-swap`, `cdswap`, `@loongphy/codex-auth`).
- Rebranded from `AI Swap` to **Headroom** (`~/Code/headroom`, `/Applications/Headroom.app`, embedded CLI symlinked at `~/.local/bin/headroom`), built optical-size 1980s PVM CRT `AppIcon.appiconset` (`4B-2 PVM Venetian Spectrum`), and migrated live data & Keychain vault entries cleanly.
