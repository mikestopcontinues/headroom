# Headroom Plan

## Current State

- Core architecture, 4 providers (`Claude`, `Codex`, `Antigravity`, `Grok Build`), banked reset credits (`Reset (N)`), Rex CLI pane restarts, one-step zero-revocation `add` flow (in Rex / default terminal), dual vertical menu bar meters (`1w` before `5h`), per-meter popover bars, 60s open-view SWR refresh, and canonical single-pane Settings are implemented and verified.
- Branded as **Headroom** (Max Headroom 1980s CRT inspired) with optical-size `4B-2 PVM Venetian Spectrum` macOS AppIcon and self-contained `/Applications/Headroom.app` + embedded `~/.local/bin/headroom` CLI symlink.

## Optional Future Enhancements

- Live usage polling for parked Antigravity accounts via isolated `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true agy usage --json`.
- External release packaging (`scripts/release` with `Developer ID Application` signing, `.dmg`, and Apple `notarytool` notarization) if distributing outside this Mac.
- Auto-switch along a fallback order when a reserve floor is crossed (layering onto existing reserve alerts).
