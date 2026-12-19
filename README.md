# AI Swap

`ai-swap` is a native macOS menu bar utility and companion CLI for switching between AI subscriptions, restarting running GUI apps and idle Rex CLI panes cleanly, monitoring per-plan remaining usage and refresh dates, and protecting personal subscription capacity with configurable minimum reserve floors.

## Supported Providers

| Provider | GUI App | CLI / Daemon | Usage Source |
| :--- | :--- | :--- | :--- |
| **Claude** | `Claude.app` (`com.anthropic.claudefordesktop`) | `claude` | `api.anthropic.com/api/oauth/usage` |
| **Codex** | `ChatGPT.app` (`com.openai.codex`) | `codex` + `app-server-daemon` | `chatgpt.com/backend-api/wham/usage` |
| **Antigravity** | `Antigravity.app` (`com.google.antigravity`) | `agy` | `agy usage --json` |
| **Grok Build** | `Grok Build.app` (`com.todesktop.230313mzl4w4u92`) | `grok` | `cli-chat-proxy.grok.com/v1/billing` |

Out of scope by design: `Grok Bot`, `Gemini`, `Zed`, and `pi` (personal chat apps remain pinned to personal plans and are protected by the minimum reserve floor; `pi` manages its own switcher).

## Architecture

- **`core/ai-swap-core`**: `#![forbid(unsafe_code)]` Rust library owning account vault storage, Keychain & targeted Electron session swaps, GUI process lifecycle, Rex terminal pane scripting, usage polling with 429 backoff, reserve-floor evaluation with notification hysteresis, and importers (`cswap`, `cdswap`, `codex-auth`), exported over `uniffi` (`0.32.2`).
- **`core/ai-swap-cli`**: Thin `ai-swap` CLI binary (`status`, `accounts`, `switch`, `capture`, `login`, `import`, `usage`, `reserve`, `rex`).
- **`core/swift`**: SwiftPM package wrapping the generated `AiSwapCoreFFI.xcframework` and Swift bindings.
- **`apps/shared`**: Pure Swift `AiSwapKit` formatting and presentation helpers (`swift test`).
- **`apps/macos`**: Native SwiftUI `MenuBarExtra(.window)` app + Settings window (`AiSwap`), unit-tested `AppModels` behind protocol ports, Apple Development signing, and Debug/Release data isolation.

## Development & Verification

```bash
scripts/check      # Rust fmt/clippy/test, XCFramework build, Swift tests/format, XcodeGen, Xcode Debug build+test
scripts/install    # Release build, codesign verify, atomic swap into /Applications/AI Swap.app + ~/.local/bin/ai-swap
```

See `docs/architecture.md` and `docs/plan.md` for details.
