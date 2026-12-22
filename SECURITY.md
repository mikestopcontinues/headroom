# Security Policy

## Credential & Privacy Model

Headroom manages local AI subscription sessions strictly on your Mac:

- **No telemetry or cloud sync:** Headroom never sends credentials, usage telemetry, or account metadata to any server other than each provider's own usage/billing endpoints.
- **macOS Keychain storage:** Parked OAuth tokens and credentials are stored via Apple `Security.framework` (`headroom.vault.<provider>.<slot_id>`) and never written to `state.json`, logged, or passed in process `argv`.
- **Restricted local vault:** Targeted Electron session files are stored inside `~/Library/Application Support/Headroom/vault/` with `chmod 700` directory permissions and `chmod 600` files, replaced atomically via sibling staging directories.
- **No browser-cookie scraping:** Headroom never reads Safari, Chrome, Arc, or other browser cookie databases and does not require Full Disk Access.
- **No silent force-kills:** Running GUI apps are always given a graceful quit window first; if an app does not exit cleanly, switching aborts safely without mutating credentials until you explicitly choose Force Quit & Retry.

## Reporting a Vulnerability

Please report security issues privately via GitHub Security Advisories on the repository rather than opening a public issue. Include reproduction steps and affected macOS / Headroom versions.
