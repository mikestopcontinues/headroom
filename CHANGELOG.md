# Changelog

All notable changes to **Headroom** are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.0] - 2026-12-22

### Added
- Native macOS menu bar app (`Headroom.app`) and embedded companion CLI (`headroom`) backed by a `#![forbid(unsafe_code)]` Rust core over UniFFI.
- Subscription switching, graceful GUI app restarts (with safe abort on timeout and manual Force Quit & Retry), and fail-closed Rex terminal pane restarts for **Claude**, **Codex**, **Antigravity**, and **Grok Build**.
- Live per-window quota usage bars (`1w` before `5h`), compact reset countdowns, minimum personal reserve floors with 20% amber warning band and once-per-window macOS notifications, and 60-second stale-while-revalidate open-popover polling.
- Banked rate-limit reset credit detection and one-click redemption (`Reset (N)`) for Codex, Claude, and Grok Build.
- One-step zero-revocation account enrollment (`+` button / `headroom add <provider>`) launching in the default terminal (preferring Rex).
- Optical-size 1980s CRT studio monitor macOS `AppIcon` (`scripts/build-icon`), Sparkle 2 auto-updates, GitHub Releases packaging, and Homebrew Cask distribution.
