#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::wildcard_enum_match_arm
)]

use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::Duration;

use serde::Deserialize;

use crate::error::{CoreError, CoreResult};
use crate::model::{Provider, RexPaneInfo, RexPaneState};
use crate::process::resolve_cli_binary;

pub trait RexController: Send + Sync {
    fn discover_panes(&self, filter_provider: Option<Provider>) -> CoreResult<Vec<RexPaneInfo>>;
    fn restart_pane(&self, pane: &RexPaneInfo) -> CoreResult<()>;
}

#[derive(Debug, Default)]
pub struct CliRexController;

#[derive(Debug, Deserialize)]
struct RexSessionsResponse {
    #[serde(default)]
    sessions: Vec<RexSession>,
}

#[derive(Debug, Deserialize)]
struct RexSession {
    session_id: String,
    #[serde(default)]
    label: String,
}

#[derive(Debug, Deserialize)]
struct RexBlocksResponse {
    #[serde(default)]
    blocks: Vec<RexBlock>,
}

#[derive(Debug, Deserialize)]
struct RexBlock {
    block_id: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    flavor: String,
}

#[derive(Debug, Deserialize)]
struct RexProcessResponse {
    foreground: Option<RexForeground>,
}

#[derive(Debug, Deserialize)]
struct RexForeground {
    #[serde(default)]
    pid: u32,
    #[serde(default)]
    name: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    argv0: String,
    cwd: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RexProgramStatusResponse {
    #[serde(default)]
    records: Vec<RexProgramStatusRecord>,
}

#[derive(Debug, Deserialize)]
struct RexProgramStatusRecord {
    #[serde(default)]
    state: String,
    #[serde(default)]
    app: String,
    #[serde(default)]
    effective_app: String,
}

#[derive(Debug, Deserialize)]
struct RexResumeRecordsResponse {
    #[serde(default)]
    records: Vec<RexResumeRecord>,
}

#[derive(Debug, Deserialize)]
struct RexResumeRecord {
    #[serde(default)]
    program: String,
    #[serde(default)]
    chosen: bool,
    #[serde(default)]
    trusted: bool,
    #[serde(default)]
    command: Vec<String>,
}

pub fn match_provider_for_cli(name: &str, argv0: &str, path: &str) -> Option<(Provider, String)> {
    let candidates = [
        basename_lower(argv0),
        basename_lower(name),
        basename_lower(path),
    ];
    for candidate in candidates {
        match candidate.as_str() {
            "claude" => return Some((Provider::Claude, "claude".to_owned())),
            "codex" => return Some((Provider::Codex, "codex".to_owned())),
            "agy" | "antigravity" => return Some((Provider::Antigravity, "agy".to_owned())),
            "grok" => return Some((Provider::GrokBuild, "grok".to_owned())),
            _ => {}
        }
    }
    None
}

fn basename_lower(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches('-');
    Path::new(trimmed)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(trimmed)
        .to_ascii_lowercase()
}

pub fn default_resume_command(provider: Provider) -> Vec<String> {
    match provider {
        Provider::Claude => vec![
            "claude".to_owned(),
            "--continue".to_owned(),
            "--allow-account-switch".to_owned(),
        ],
        Provider::Codex => vec!["codex".to_owned(), "resume".to_owned(), "--last".to_owned()],
        Provider::Antigravity => vec!["agy".to_owned(), "--continue".to_owned()],
        Provider::GrokBuild => vec!["grok".to_owned(), "--continue".to_owned()],
    }
}

pub fn normalize_resume_command(provider: Provider, mut cmd: Vec<String>) -> Vec<String> {
    if cmd.is_empty() {
        return default_resume_command(provider);
    }
    if provider == Provider::Claude && !cmd.iter().any(|arg| arg == "--allow-account-switch") {
        cmd.push("--allow-account-switch".to_owned());
    }
    cmd
}

pub fn shell_join(args: &[String]) -> String {
    args.iter()
        .map(|arg| {
            if arg.is_empty() {
                "''".to_owned()
            } else if arg
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/' | b':'))
            {
                arg.clone()
            } else {
                format!("'{}'", arg.replace('\'', "'\\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl CliRexController {
    fn rex_bin() -> Option<std::path::PathBuf> {
        resolve_cli_binary("rex")
    }

    fn run_rex(args: &[&str]) -> CoreResult<String> {
        let Some(rex) = Self::rex_bin() else {
            return Err(CoreError::Rex {
                message: "rex CLI not found on PATH".to_owned(),
            });
        };
        let output = Command::new(rex)
            .args(args)
            .output()
            .map_err(|err| CoreError::Rex {
                message: format!("failed to run rex: {err}"),
            })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(CoreError::Rex {
                message: format!("rex {:?} failed: {}", args, stderr.trim()),
            });
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    fn query_pane_state(session_id: &str, block_id: &str) -> RexPaneState {
        // Fail closed: return Unknown (never Idle) on error, parse failure, or empty status
        // so we never interrupt an active AI CLI pane.
        let Ok(raw) = Self::run_rex(&[
            "block",
            "call",
            "program_status",
            "-b",
            block_id,
            "-s",
            session_id,
        ]) else {
            return RexPaneState::Unknown;
        };
        let Ok(resp) = serde_json::from_str::<RexProgramStatusResponse>(&raw) else {
            return RexPaneState::Unknown;
        };
        if let Some(rec) = resp.records.first() {
            let _ = (&rec.app, &rec.effective_app);
            return RexPaneState::from_rex_str(&rec.state);
        }
        RexPaneState::Unknown
    }

    fn query_resume_command(session_id: &str, block_id: &str, provider: Provider) -> Vec<String> {
        let Ok(raw) = Self::run_rex(&[
            "block",
            "call",
            "program_resume_records",
            "-b",
            block_id,
            "-s",
            session_id,
        ]) else {
            return default_resume_command(provider);
        };
        let Ok(resp) = serde_json::from_str::<RexResumeRecordsResponse>(&raw) else {
            return default_resume_command(provider);
        };

        let expected = provider.cli_binary();
        if let Some(rec) = resp
            .records
            .into_iter()
            .find(|r| r.chosen && r.trusted && !r.command.is_empty() && r.program == expected)
        {
            return normalize_resume_command(provider, rec.command);
        }
        default_resume_command(provider)
    }

    fn is_cli_still_foreground(
        session_id: &str,
        block_id: &str,
        provider: Provider,
    ) -> CoreResult<bool> {
        let raw = Self::run_rex(&["block", "call", "process", "-b", block_id, "-s", session_id])?;
        let resp: RexProcessResponse =
            serde_json::from_str(&raw).map_err(|err| CoreError::Rex {
                message: format!("failed to parse rex process response for {block_id}: {err}"),
            })?;
        let Some(fg) = resp.foreground else {
            return Ok(false);
        };
        Ok(match_provider_for_cli(&fg.name, &fg.argv0, &fg.path)
            .is_some_and(|(found, _)| found == provider))
    }
}

impl RexController for CliRexController {
    fn discover_panes(&self, filter_provider: Option<Provider>) -> CoreResult<Vec<RexPaneInfo>> {
        if Self::rex_bin().is_none() {
            return Ok(Vec::new());
        }
        let sessions_raw = Self::run_rex(&["ls", "--json"])?;
        let sessions_resp: RexSessionsResponse =
            serde_json::from_str(&sessions_raw).map_err(|err| CoreError::Rex {
                message: format!("failed to parse rex ls --json: {err}"),
            })?;

        let mut panes = Vec::new();
        for session in sessions_resp.sessions {
            let Ok(blocks_raw) =
                Self::run_rex(&["block", "ls", "-s", &session.session_id, "--json"])
            else {
                continue;
            };
            let blocks_resp: RexBlocksResponse = serde_json::from_str(&blocks_raw)
                .unwrap_or(RexBlocksResponse { blocks: Vec::new() });

            for block in blocks_resp.blocks {
                if !block.flavor.contains("terminal") {
                    continue;
                }
                let Ok(proc_raw) = Self::run_rex(&[
                    "block",
                    "call",
                    "process",
                    "-b",
                    &block.block_id,
                    "-s",
                    &session.session_id,
                ]) else {
                    continue;
                };
                let Ok(proc_resp) = serde_json::from_str::<RexProcessResponse>(&proc_raw) else {
                    continue;
                };
                let Some(fg) = proc_resp.foreground else {
                    continue;
                };
                let Some((provider, cli_name)) =
                    match_provider_for_cli(&fg.name, &fg.argv0, &fg.path)
                else {
                    continue;
                };
                if let Some(expected) = filter_provider
                    && expected != provider
                {
                    continue;
                }

                let state = Self::query_pane_state(&session.session_id, &block.block_id);
                let resume_command =
                    Self::query_resume_command(&session.session_id, &block.block_id, provider);

                panes.push(RexPaneInfo {
                    session_id: session.session_id.clone(),
                    session_label: session.label.clone(),
                    block_id: block.block_id,
                    block_label: block.label,
                    provider,
                    cli_name,
                    pid: fg.pid,
                    cwd: fg.cwd,
                    state,
                    resume_command,
                });
            }
        }
        Ok(panes)
    }

    fn restart_pane(&self, pane: &RexPaneInfo) -> CoreResult<()> {
        // Send Ctrl-C twice to cleanly exit interactive TUIs, falling back to Ctrl-D if still attached.
        let _ = Self::run_rex(&[
            "send-key",
            "-s",
            &pane.session_id,
            "-b",
            &pane.block_id,
            "ctrl+[KeyC]",
        ]);
        thread::sleep(Duration::from_millis(200));
        let _ = Self::run_rex(&[
            "send-key",
            "-s",
            &pane.session_id,
            "-b",
            &pane.block_id,
            "ctrl+[KeyC]",
        ]);
        thread::sleep(Duration::from_millis(350));

        if Self::is_cli_still_foreground(&pane.session_id, &pane.block_id, pane.provider)? {
            let _ = Self::run_rex(&[
                "send-key",
                "-s",
                &pane.session_id,
                "-b",
                &pane.block_id,
                "ctrl+[KeyD]",
            ]);
            thread::sleep(Duration::from_millis(450));
        }

        if Self::is_cli_still_foreground(&pane.session_id, &pane.block_id, pane.provider)? {
            return Err(CoreError::Rex {
                message: format!(
                    "Rex pane {} ({}) did not exit {} cleanly; skipped relaunch",
                    pane.block_id, pane.session_label, pane.cli_name
                ),
            });
        }

        let cmd_str = shell_join(&normalize_resume_command(
            pane.provider,
            pane.resume_command.clone(),
        ));
        Self::run_rex(&[
            "send",
            "-s",
            &pane.session_id,
            "-b",
            &pane.block_id,
            &cmd_str,
        ])?;
        Self::run_rex(&[
            "send-key",
            "-s",
            &pane.session_id,
            "-b",
            &pane.block_id,
            "enter",
        ])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_cli_matching_and_resume_normalization() {
        assert_eq!(
            match_provider_for_cli("node", "claude", "/Users/mike/.local/bin/claude"),
            Some((Provider::Claude, "claude".to_owned()))
        );
        assert_eq!(
            match_provider_for_cli("codex", "codex", "/opt/homebrew/bin/codex"),
            Some((Provider::Codex, "codex".to_owned()))
        );
        assert_eq!(
            match_provider_for_cli("agy", "agy", "/opt/homebrew/bin/agy"),
            Some((Provider::Antigravity, "agy".to_owned()))
        );
        assert_eq!(
            match_provider_for_cli("grok", "grok", "/Users/mike/.grok/bin/grok"),
            Some((Provider::GrokBuild, "grok".to_owned()))
        );
        assert_eq!(
            match_provider_for_cli("node", "pi", "/Users/mike/.local/bin/pi"),
            None
        );

        let normalized = normalize_resume_command(
            Provider::Claude,
            vec!["claude".to_owned(), "--resume".to_owned(), "abc".to_owned()],
        );
        assert_eq!(
            normalized,
            vec!["claude", "--resume", "abc", "--allow-account-switch"]
        );
    }

    #[test]
    fn shell_join_quotes_spaces_safely() {
        let cmd = vec![
            "claude".to_owned(),
            "--resume".to_owned(),
            "my thread's id".to_owned(),
        ];
        assert_eq!(shell_join(&cmd), "claude --resume 'my thread'\\''s id'");
    }
}
