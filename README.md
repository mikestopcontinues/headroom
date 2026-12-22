# Headroom

**Headroom** is a native macOS menu bar utility and companion CLI for switching between AI subscriptions, restarting running GUI apps and idle Rex CLI panes cleanly, monitoring per-plan remaining usage and refresh times, redeeming banked rate-limit resets, and protecting personal subscription capacity with configurable minimum reserve floors.

## Supported Providers

| Provider | GUI App | CLI / Daemon | Usage & Resets |
| :--- | :--- | :--- | :--- |
| **Claude** | `Claude.app` (`com.anthropic.claudefordesktop`) | `claude` | `api.anthropic.com/api/oauth/usage` + `cedar_ember` / `juniper_tide` resets |
| **Codex** | `ChatGPT.app` (`com.openai.codex`) | `codex` + `app-server-daemon` | `chatgpt.com/backend-api/wham/usage` + `rate-limit-reset-credits` |
| **Antigravity** | `Antigravity.app` (`com.google.antigravity`) | `agy` | `agy usage --json` |
| **Grok Build** | `Grok Build.app` (`com.todesktop.230313mzl4w4u92`) | `grok` | `cli-chat-proxy.grok.com/v1/billing` + auto OIDC refresh + gRPC-Web resets |

Out of scope by design: `Grok Bot`, `Gemini`, `Zed`, and `pi` (personal chat apps remain pinned to personal plans and are protected by the minimum reserve floor; `pi` manages its own switcher).

## Architecture

- **`core/headroom-core`**: `#![forbid(unsafe_code)]` Rust library owning account vault storage, macOS Keychain (`Security.framework`) & targeted Electron session swaps, GUI process lifecycle, Rex terminal pane scripting, usage polling with 429 backoff, banked reset redemption, and reserve-floor evaluation with notification hysteresis, exported over `uniffi` (`0.32.2`).
- **`core/headroom-cli`**: Thin `headroom` CLI binary (`status`, `usage`, `add`, `capture`, `switch`, `reset`, `reserve`, `rex`, `delete`), bundled inside `/Applications/Headroom.app/Contents/MacOS/headroom` and symlinked from `~/.local/bin/headroom`.
- **`core/swift`**: SwiftPM package wrapping the generated `HeadroomCoreFFI.xcframework` and Swift bindings.
- **`apps/shared`**: Pure Swift `HeadroomKit` formatting, ordering, and presentation helpers (`swift test`).
- **`apps/macos`**: Native SwiftUI `MenuBarExtra(.window)` app + single-pane Settings window (`Headroom`), unit-tested `AppModels`, optical-size 1980s PVM CRT `AppIcon.appiconset` (`scripts/build-icon`), Apple Development signing, and Debug/Release data isolation.

## Development & Install

```bash
scripts/build-icon # Regenerate optical-size macOS AppIcon.appiconset PNGs from assets/icon/
scripts/check      # Rust fmt/clippy/test, XCFramework build, Swift tests/format, XcodeGen, Xcode Debug build+test
scripts/install    # Release build, embed CLI inside Headroom.app, deep codesign verify, atomic install + symlink
```

See `docs/architecture.md` and `docs/plan.md` for details.
