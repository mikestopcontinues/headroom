# Headroom Plan

## Current State

- Core architecture, 4 providers (`Claude`, `Codex`, `Antigravity`, `Grok Build`), automatic OAuth token refresh + live parked-account polling across all providers (including isolated file-storage `agy` polling), banked reset credits (`Reset (N)`), Rex CLI pane restarts, one-step zero-revocation `add` flow (in Rex / default terminal), dual vertical menu bar meters (`1w` before `5h`), configurable global `Caution`/`Low` meter thresholds, live countdown timers, 60s open-view SWR refresh, and canonical single-pane Settings are implemented and verified.
- Branded as **Headroom** (Max Headroom 1980s CRT inspired) with optical-size `4B-2 PVM Venetian Spectrum` macOS AppIcon and self-contained `/Applications/Headroom.app` + embedded `~/.local/bin/headroom` CLI symlink.

## Optional Future Enhancements

- External release packaging (`scripts/release` with `Developer ID Application` signing, `.dmg`, and Apple `notarytool` notarization) if distributing outside this Mac.
