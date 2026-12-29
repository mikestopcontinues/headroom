<p align="center">
  <img src="assets/icon/headroom-hero.svg" width="128" height="128" alt="Headroom app icon" />
</p>

<h1 align="center">Headroom</h1>

<p align="center">
  Native macOS menu bar utility &amp; CLI to switch AI subscriptions, restart running desktop apps and idle Rex panes, redeem banked resets, and track usage headroom across accounts.
</p>

<p align="center">
  <img src="assets/screenshots/headroom.webp" width="385" alt="Headroom menu bar meters and popover showing Claude, Codex, Antigravity, and Grok Build accounts and usage bars" />
</p>

---

## Features

- **Per-provider account switching** for **Claude**, **Codex**, **Antigravity**, and **Grok Build** — saves refreshed tokens back to the vault before switching, quits and relaunches running desktop apps cleanly (aborting safely on timeout with manual **Force Quit & Retry**), and restarts idle [Rex](https://rex.superlogical.com) CLI panes with session resume while leaving busy panes untouched.
- **Condensed menu bar meters:** Flat monochrome service icons paired with dual thin vertical bars (**`1w`** left, **`5h`** right) colored with Apple's adaptive system colors (green / yellow **Caution** / orange **Low** / red **Out**). When unpinned, displays a compact AI pinched star + status dot.
- **Configurable usage thresholds:** Set global **Caution** (default 40%, yellow) and **Low** (default 20%, orange) bar thresholds in Settings, with red reserved for 0% exhausted limits and live countdown timers that roll over to `Reset` once a window expires.
- **Live parked-account polling & automatic token refresh:** Refreshes OAuth tokens automatically across Claude, Codex, Grok Build, and parked Antigravity slots (using isolated file token storage for parked `agy` accounts without touching the live Keychain).
- **Banked rate-limit resets (`Reset (N)`):** Detects and redeems available banked rate-limit reset credits on Codex, Claude, and Grok Build directly from the popover or CLI.
- **Zero-revocation enrollment (`+` / `headroom add`):** Parks your active account safely, clears only local credentials without calling server-side logout/revocation, runs the official login flow in your default terminal, and auto-captures the new account.
- **Private & local-first:** Parked OAuth secrets are encrypted at rest (`AES-256-GCM-SIV`) inside a `chmod 700` vault unlocked by a single 256-bit master key in macOS Keychain, targeted Electron session files stay local, and no browser cookies are ever read.

## Supported Providers

| Provider | Desktop App | CLI / Daemon | Usage & Resets |
| :--- | :--- | :--- | :--- |
| **Claude** | `Claude.app` | `claude` | OAuth usage endpoint + `cedar_ember` / `juniper_tide` resets |
| **Codex** | `ChatGPT.app` (`com.openai.codex`) | `codex` + `app-server-daemon` | ChatGPT Codex usage endpoint + `rate-limit-reset-credits` |
| **Antigravity** | `Antigravity.app` | `agy` | Official `agy usage --json` |
| **Grok Build** | `Grok Build.app` | `grok` | xAI billing endpoint (auto OIDC refresh) + gRPC-Web resets |

## Installation

### Homebrew (Recommended)

Requires macOS 15 Sequoia or later on Apple Silicon and [Homebrew](https://brew.sh). Installs `/Applications/Headroom.app` and links the bundled `headroom` CLI onto your `PATH`:

```bash
brew install --cask mikestopcontinues/tap/headroom
xattr -dr com.apple.quarantine /Applications/Headroom.app
open /Applications/Headroom.app
```

> **Important:** Always use the full `mikestopcontinues/tap/headroom` name — official `homebrew/cask` has an unrelated app also named `headroom`, so bare `brew install --cask headroom` will install the wrong app.
>
> **Why the `xattr` step?** Releases are currently ad-hoc signed (not Apple-notarized), so macOS Gatekeeper blocks first launch until you clear the quarantine attribute once.

### Updating

- **In-app updates (easiest):** Headroom automatically checks GitHub Releases via EdDSA-signed Sparkle 2 updates (or click the menu bar icon → **Settings (⚙) → Check Now…**). In-app updates clear quarantine automatically.
- **Via Homebrew:** Because the cask declares `auto_updates true`, plain `brew upgrade` skips Headroom unless you pass `--greedy` (or add `export HOMEBREW_UPGRADE_GREEDY=1` to `~/.zshrc`):

  ```bash
  brew update
  brew upgrade --cask --greedy mikestopcontinues/tap/headroom
  xattr -dr com.apple.quarantine /Applications/Headroom.app
  ```

*(If Homebrew 7 prompts about tap trust, run `brew trust mikestopcontinues/tap` once. While releases remain ad-hoc signed, macOS may prompt once after an update to re-allow Keychain access for stored accounts — click **Always Allow**.)*

### Direct Download

Download the latest `Headroom-<version>-arm64.dmg` from [GitHub Releases](https://github.com/mikestopcontinues/headroom/releases/latest), drag **Headroom** to **Applications**, and run `xattr -dr com.apple.quarantine /Applications/Headroom.app` before first launch. Releases include EdDSA-signed Sparkle auto-updates.

### Build from Source

Requires macOS 15+ (`arm64`), Xcode 16+, Rust `1.99+`, and `xcodegen` (`brew install xcodegen`):

```bash
git clone https://github.com/mikestopcontinues/headroom.git
cd headroom
scripts/check      # Run Rust + Swift lints, tests, and Debug Xcode build
scripts/dev        # Build & launch side-by-side /Applications/Headroom Dev.app (light-gray icons, inherits prod settings, no login item)
scripts/install    # Build Release Headroom.app + embedded CLI symlink (~/.local/bin/headroom)
```

## CLI Usage

The `headroom` CLI shares the exact same Rust core and file-locked store as the menu bar app:

```bash
headroom status                                    # Active accounts, usage & busy Rex panes
headroom usage --force                             # Force-refresh usage across all accounts
headroom add antigravity                           # Park current account, sign into a new one & auto-capture
headroom login antigravity --slot user@example.com # Re-auth a parked Antigravity slot in isolation (app untouched)
headroom switch claude user@example.com            # Switch account, restart app & idle Rex panes
headroom reset codex user@example.com              # Redeem an available banked rate-limit reset credit
headroom rex                                       # Inspect active AI CLI panes in Rex
```

## Architecture

- **`core/headroom-core`**: `#![forbid(unsafe_code)]` Rust library exported via UniFFI (`0.32.2`).
- **`core/headroom-cli`**: Thin `clap` CLI embedded at `Headroom.app/Contents/MacOS/cli`.
- **`apps/shared`**: Pure Swift `HeadroomKit` formatting, ordering, and presentation helpers.
- **`apps/macos`**: Native SwiftUI `MenuBarExtra(.window)` menu bar app, single-pane Settings window, optical-size `AppIcon.appiconset`, and Sparkle 2 updater.

See [`docs/architecture.md`](docs/architecture.md), [`docs/releasing.md`](docs/releasing.md), [`CONTRIBUTING.md`](CONTRIBUTING.md), and [`SECURITY.md`](SECURITY.md).

## License

MIT — see [`LICENSE`](LICENSE).
