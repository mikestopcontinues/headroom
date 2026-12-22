use std::process::Command;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use headroom_core::handle::HeadroomCore;
use headroom_core::model::{Provider, ReserveHealth};

#[derive(Debug, Parser)]
#[command(
    name = "headroom",
    version,
    about = "Switch AI subscriptions, restart apps & idle Rex panes, and protect personal reserve capacity"
)]
struct Cli {
    /// Override data directory (defaults to ~/Library/Application Support/Headroom or `HEADROOM_DATA_DIR`)
    #[arg(long, global = true)]
    data_dir: Option<String>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum ProviderArg {
    Claude,
    Codex,
    Antigravity,
    #[value(name = "grok-build", alias = "grok")]
    GrokBuild,
}

impl From<ProviderArg> for Provider {
    fn from(value: ProviderArg) -> Self {
        match value {
            ProviderArg::Claude => Self::Claude,
            ProviderArg::Codex => Self::Codex,
            ProviderArg::Antigravity => Self::Antigravity,
            ProviderArg::GrokBuild => Self::GrokBuild,
        }
    }
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Show all providers, active accounts, remaining headroom, and busy Rex panes
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Refresh and display usage quotas and reset dates
    Usage {
        #[arg(long)]
        provider: Option<ProviderArg>,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        json: bool,
    },
    /// Park the current account (without revoking), sign into a new account, and auto-capture it
    Add {
        provider: ProviderArg,
        #[arg(short, long, default_value = "")]
        label: String,
        #[arg(short, long, default_value_t = 0)]
        floor: u8,
        #[arg(long)]
        force_quit: bool,
    },
    /// Capture the currently signed-in account for a provider into a named slot
    Capture {
        provider: ProviderArg,
        #[arg(short, long, default_value = "")]
        label: String,
        #[arg(short, long, default_value_t = 0)]
        floor: u8,
    },
    /// Switch to a saved account and restart running GUI apps and idle Rex CLI panes
    Switch {
        provider: ProviderArg,
        account: String,
        #[arg(long)]
        force_quit: bool,
    },
    /// Run a provider's official CLI login flow
    Login { provider: ProviderArg },
    /// Set an account's minimum remaining reserve floor (0-95%)
    Reserve {
        provider: ProviderArg,
        account: String,
        floor_percent: u8,
    },
    /// Set or clear an account's optional manual reset date (RFC3339 or YYYY-MM-DD)
    ResetDate {
        provider: ProviderArg,
        account: String,
        date: Option<String>,
    },
    /// Import existing accounts from cswap, cdswap, and codex-auth (non-destructive)
    Import,
    /// Inspect or restart matching Rex CLI panes
    Rex {
        #[arg(long)]
        provider: Option<ProviderArg>,
        #[arg(long, num_args = 2, value_names = ["SESSION_ID", "BLOCK_ID"])]
        restart: Option<Vec<String>>,
        #[arg(long)]
        json: bool,
    },
    /// Redeem a banked rate-limit reset credit for an account
    Reset {
        provider: ProviderArg,
        account: String,
        #[arg(long)]
        credit_id: Option<String>,
    },
    /// Remove a saved account slot from the vault
    Delete {
        provider: ProviderArg,
        account: String,
    },
}

fn health_badge(health: ReserveHealth) -> &'static str {
    match health {
        ReserveHealth::Healthy => "OK",
        ReserveHealth::Approaching => "NEAR FLOOR",
        ReserveHealth::Breached => "FLOOR HIT",
        ReserveHealth::Unknown => "--",
    }
}

fn open_core(data_dir: Option<String>) -> Result<HeadroomCore> {
    if let Some(dir) = data_dir {
        Ok(HeadroomCore::open(dir)?)
    } else {
        Ok(HeadroomCore::open_default()?)
    }
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();

    let cli = Cli::parse();
    let core = open_core(cli.data_dir)?;

    match cli.command {
        Commands::Status { json } => {
            let dash = core.dashboard()?;
            if json {
                println!("{}", serde_json::to_string_pretty(&dash)?);
                return Ok(());
            }
            print_dashboard(&dash);
        }
        Commands::Usage {
            provider,
            force,
            json,
        } => {
            let dash = core.refresh_usage(provider.map(Into::into), force)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&dash)?);
                return Ok(());
            }
            print_dashboard(&dash);
            for alert in &dash.pending_alerts {
                println!(
                    "ALERT: {} ({}) at {:.0}% remaining (floor {}%){}",
                    alert.provider.display_name(),
                    alert.account_label,
                    alert.remaining_percent,
                    alert.reserve_floor_percent,
                    alert
                        .fallback_account_label
                        .as_ref()
                        .map_or_else(String::new, |fb| format!(" -> switch to {fb}"))
                );
            }
        }
        Commands::Add {
            provider,
            label,
            floor,
            force_quit,
        } => {
            let prov: Provider = provider.into();
            let prep = core.prepare_add_account(prov, force_quit)?;
            if let Some(parked) = &prep.parked_account_label {
                println!(
                    "Parked {} account '{}' safely (tokens preserved).",
                    prov.display_name(),
                    parked
                );
            }
            let parts: Vec<&str> = prep.login_command.split_whitespace().collect();
            let Some((bin, args)) = parts.split_first() else {
                bail!("empty login command for {}", prov.display_name());
            };
            let resolved = headroom_core::process::resolve_cli_binary(bin)
                .unwrap_or_else(|| std::path::PathBuf::from(bin));
            println!("Running `{}`...", prep.login_command);
            let status = Command::new(&resolved)
                .args(args)
                .status()
                .with_context(|| format!("failed to invoke `{bin}`"))?;
            if !status.success() {
                bail!("`{}` exited with status {status}", prep.login_command);
            }

            let view = core.capture_current_account(prov, label, floor)?;
            println!(
                "Added {} account '{}' (floor: {}%)",
                view.provider.display_name(),
                view.label,
                view.reserve_floor_percent
            );
            let _ = core.refresh_usage(Some(prov), true);
            if prep.gui_app_was_running {
                let _ = core.relaunch_provider_app(prov);
            }
        }
        Commands::Capture {
            provider,
            label,
            floor,
        } => {
            let view = core.capture_current_account(provider.into(), label, floor)?;
            println!(
                "Captured {} slot '{}' (id: {}, floor: {}%)",
                view.provider.display_name(),
                view.label,
                view.id,
                view.reserve_floor_percent
            );
        }
        Commands::Switch {
            provider,
            account,
            force_quit,
        } => {
            let outcome = core.switch_account(provider.into(), account, force_quit)?;
            println!(
                "Switched {} to '{}'",
                outcome.provider.display_name(),
                outcome.account_label
            );
            if !outcome.restarted_gui_apps.is_empty() {
                println!(
                    "  Restarted apps: {}",
                    outcome.restarted_gui_apps.join(", ")
                );
            }
            if !outcome.restarted_rex_panes.is_empty() {
                println!(
                    "  Restarted {} idle Rex pane(s)",
                    outcome.restarted_rex_panes.len()
                );
            }
            if !outcome.busy_rex_panes.is_empty() {
                println!(
                    "  Busy Rex pane(s) left running ({}):",
                    outcome.busy_rex_panes.len()
                );
                for pane in &outcome.busy_rex_panes {
                    println!(
                        "    - {} / {} ({}) -> headroom rex --restart {} {}",
                        pane.session_label,
                        pane.block_label,
                        pane.cli_name,
                        pane.session_id,
                        pane.block_id
                    );
                }
            }
            for warning in &outcome.warnings {
                eprintln!("  Warning: {warning}");
            }
        }
        Commands::Login { provider } => {
            let prov: Provider = provider.into();
            let cmd_str = core.cli_login_command(prov);
            let parts: Vec<&str> = cmd_str.split_whitespace().collect();
            let Some((bin, args)) = parts.split_first() else {
                bail!("empty login command for {}", prov.display_name());
            };
            let resolved = headroom_core::process::resolve_cli_binary(bin)
                .unwrap_or_else(|| std::path::PathBuf::from(bin));
            println!("Running `{cmd_str}`...");
            let status = Command::new(&resolved)
                .args(args)
                .status()
                .with_context(|| format!("failed to invoke `{bin}`"))?;
            if !status.success() {
                bail!("`{cmd_str}` exited with status {status}");
            }
            println!(
                "Login finished. Run `headroom capture {} --label <name>` to save this account.",
                prov.slug()
            );
        }
        Commands::Reserve {
            provider,
            account,
            floor_percent,
        } => {
            let view = core.set_reserve_floor(provider.into(), account, floor_percent)?;
            println!(
                "Updated {} '{}' reserve floor to {}%",
                view.provider.display_name(),
                view.label,
                view.reserve_floor_percent
            );
        }
        Commands::ResetDate {
            provider,
            account,
            date,
        } => {
            let view = core.set_manual_reset_date(provider.into(), account, date)?;
            println!(
                "Updated {} '{}' manual reset date to {}",
                view.provider.display_name(),
                view.label,
                view.manual_reset_at_iso.as_deref().unwrap_or("(cleared)")
            );
        }
        Commands::Import => {
            let report = core.import_existing_switchers()?;
            println!(
                "Import complete: {} Claude CLI, {} Claude Desktop, {} Codex, {} Antigravity, {} Grok Build ({} skipped)",
                report.claude_cli_imported,
                report.claude_desktop_imported,
                report.codex_imported,
                report.antigravity_imported,
                report.grok_build_imported,
                report.skipped_existing
            );
            for w in &report.warnings {
                eprintln!("  Note: {w}");
            }
        }
        Commands::Rex {
            provider,
            restart,
            json,
        } => {
            if let Some(pair) = restart {
                if pair.len() != 2 {
                    bail!("--restart requires SESSION_ID and BLOCK_ID");
                }
                core.restart_rex_pane(pair[0].clone(), pair[1].clone())?;
                println!("Restarted Rex pane {}", pair[1]);
                return Ok(());
            }
            let panes = core.discover_rex_panes(provider.map(Into::into))?;
            if json {
                println!("{}", serde_json::to_string_pretty(&panes)?);
                return Ok(());
            }
            if panes.is_empty() {
                println!("No active AI CLI panes detected in Rex.");
            } else {
                for p in panes {
                    println!(
                        "{} [{:?}] {} / {} (pid {}, cwd: {})",
                        p.provider.display_name(),
                        p.state,
                        p.session_label,
                        p.block_label,
                        p.pid,
                        p.cwd.as_deref().unwrap_or("-")
                    );
                }
            }
        }
        Commands::Reset {
            provider,
            account,
            credit_id,
        } => {
            let outcome = core.redeem_rate_limit_reset(provider.into(), account, credit_id)?;
            println!(
                "{} ({}): {} [{}]",
                outcome.provider.display_name(),
                outcome.account_label,
                outcome.message,
                outcome.code
            );
        }
        Commands::Delete { provider, account } => {
            core.delete_account(provider.into(), account.clone())?;
            println!("Deleted account '{account}'");
        }
    }

    Ok(())
}

fn print_dashboard(dash: &headroom_core::model::DashboardSnapshot) {
    for card in &dash.providers {
        let app_tag = if card.gui_app_running {
            "app running"
        } else {
            "app stopped"
        };
        println!(
            "== {} [{}] ({}) ==",
            card.provider.display_name(),
            health_badge(card.worst_health),
            app_tag
        );
        if card.accounts.is_empty() {
            println!("  (no accounts captured yet)");
            continue;
        }
        for acct in &card.accounts {
            let marker = if acct.is_active { "*" } else { " " };
            let rem = acct
                .tightest_remaining_percent
                .map_or_else(|| "--".to_owned(), |v| format!("{v:.0}% left"));
            let floor = if acct.reserve_floor_percent > 0 {
                format!(" | floor {}%", acct.reserve_floor_percent)
            } else {
                String::new()
            };
            let reset = acct
                .next_reset_at_iso
                .as_deref()
                .map_or_else(String::new, |r| format!(" | resets {r}"));
            let resets_avail = if acct.usage.available_resets_count > 0 {
                format!(" | Reset ({})", acct.usage.available_resets_count)
            } else {
                String::new()
            };
            println!(
                "  {marker} {} [{}]: {rem}{floor}{reset}{resets_avail}",
                acct.label,
                health_badge(acct.reserve_health)
            );
        }
    }
    if !dash.busy_rex_panes.is_empty() {
        println!("\nBusy Rex panes ({}):", dash.busy_rex_panes.len());
        for pane in &dash.busy_rex_panes {
            println!(
                "  - {} ({}) in {} / {}",
                pane.cli_name,
                pane.provider.display_name(),
                pane.session_label,
                pane.block_label
            );
        }
    }
}
