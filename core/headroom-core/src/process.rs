#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::wildcard_enum_match_arm
)]

use std::path::PathBuf;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use crate::error::{CoreError, CoreResult};

pub const DEFAULT_QUIT_TIMEOUT: Duration = Duration::from_secs(10);

pub trait ProcessController: Send + Sync {
    fn is_bundle_running(&self, bundle_id: &str) -> CoreResult<bool>;
    fn quit_bundle(
        &self,
        bundle_id: &str,
        app_name: &str,
        timeout: Duration,
        force_quit: bool,
    ) -> CoreResult<bool>;
    fn relaunch_bundle(&self, bundle_id: &str) -> CoreResult<()>;
    fn terminate_matching_daemon(&self, pattern: &str) -> CoreResult<bool>;
    fn cli_available(&self, binary: &str) -> bool;
}

#[derive(Debug, Default)]
pub struct MacOsProcessController;

impl MacOsProcessController {
    fn running_pids_for_bundle(bundle_id: &str) -> CoreResult<Vec<i32>> {
        let script = r#"
ObjC.import("AppKit");
function run(argv) {
  const bundleId = argv[0];
  const apps = $.NSRunningApplication.runningApplicationsWithBundleIdentifier(bundleId);
  const pids = [];
  for (let i = 0; i < apps.count; i++) {
    pids.push(apps.objectAtIndex(i).processIdentifier);
  }
  return JSON.stringify(pids);
}
"#;
        let output = Command::new("/usr/bin/osascript")
            .args(["-l", "JavaScript", "-e", script, bundle_id])
            .output()
            .map_err(|err| CoreError::Process {
                message: format!("failed to query running apps for {bundle_id}: {err}"),
            })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(CoreError::Process {
                message: format!("osascript bundle query failed for {bundle_id}: {stderr}"),
            });
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let pids: Vec<i32> = serde_json::from_str(stdout.trim()).unwrap_or_default();
        Ok(pids)
    }

    fn terminate_bundle_script(force: bool) -> &'static str {
        // In JXA's Objective-C bridge, zero-argument NSRunningApplication methods
        // (`terminate` and `forceTerminate`) are invoked via property access, not `()`.
        if force {
            r#"
ObjC.import("AppKit");
function run(argv) {
  const bundleId = argv[0];
  const apps = $.NSRunningApplication.runningApplicationsWithBundleIdentifier(bundleId);
  for (let i = 0; i < apps.count; i++) {
    void apps.objectAtIndex(i).forceTerminate;
  }
  return "ok";
}
"#
        } else {
            r#"
ObjC.import("AppKit");
function run(argv) {
  const bundleId = argv[0];
  const apps = $.NSRunningApplication.runningApplicationsWithBundleIdentifier(bundleId);
  for (let i = 0; i < apps.count; i++) {
    void apps.objectAtIndex(i).terminate;
  }
  return "ok";
}
"#
        }
    }

    fn terminate_bundle_via_jxa(bundle_id: &str, force: bool) -> CoreResult<()> {
        let script = Self::terminate_bundle_script(force);
        let output = Command::new("/usr/bin/osascript")
            .args(["-l", "JavaScript", "-e", script, bundle_id])
            .output()
            .map_err(|err| CoreError::Process {
                message: format!("failed to terminate {bundle_id}: {err}"),
            })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(CoreError::Process {
                message: format!("osascript terminate failed for {bundle_id}: {stderr}"),
            });
        }
        Ok(())
    }

    fn pid_alive(pid: i32) -> bool {
        Command::new("/bin/kill")
            .args(["-0", &pid.to_string()])
            .status()
            .is_ok_and(|s| s.success())
    }

    fn wait_for_pids_exit(pids: &[i32], timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if pids.iter().all(|&pid| !Self::pid_alive(pid)) {
                return true;
            }
            thread::sleep(Duration::from_millis(120));
        }
        pids.iter().all(|&pid| !Self::pid_alive(pid))
    }
}

impl ProcessController for MacOsProcessController {
    fn is_bundle_running(&self, bundle_id: &str) -> CoreResult<bool> {
        Ok(!Self::running_pids_for_bundle(bundle_id)?.is_empty())
    }

    fn quit_bundle(
        &self,
        bundle_id: &str,
        app_name: &str,
        timeout: Duration,
        force_quit: bool,
    ) -> CoreResult<bool> {
        let pids = Self::running_pids_for_bundle(bundle_id)?;
        if pids.is_empty() {
            return Ok(false);
        }

        Self::terminate_bundle_via_jxa(bundle_id, false)?;
        if Self::wait_for_pids_exit(&pids, timeout) {
            return Ok(true);
        }

        if !force_quit {
            return Err(CoreError::AppQuitTimedOut {
                app_name: app_name.to_owned(),
                bundle_id: bundle_id.to_owned(),
            });
        }

        Self::terminate_bundle_via_jxa(bundle_id, true)?;
        if Self::wait_for_pids_exit(&pids, Duration::from_secs(3)) {
            return Ok(true);
        }

        Err(CoreError::Process {
            message: format!("{app_name} ({bundle_id}) did not exit even after force quit"),
        })
    }

    fn relaunch_bundle(&self, bundle_id: &str) -> CoreResult<()> {
        let output = Command::new("/usr/bin/open")
            .args(["-b", bundle_id])
            .output()
            .map_err(|err| CoreError::Process {
                message: format!("failed to relaunch {bundle_id}: {err}"),
            })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(CoreError::Process {
                message: format!("open -b {bundle_id} failed: {stderr}"),
            });
        }
        Ok(())
    }

    fn terminate_matching_daemon(&self, pattern: &str) -> CoreResult<bool> {
        let check = Command::new("/usr/bin/pgrep")
            .args(["-f", pattern])
            .output()
            .map_err(|err| CoreError::Process {
                message: format!("pgrep failed: {err}"),
            })?;
        if !check.status.success() {
            return Ok(false);
        }
        let _ = Command::new("/usr/bin/pkill")
            .args(["-TERM", "-f", pattern])
            .status();
        thread::sleep(Duration::from_millis(350));
        Ok(true)
    }

    fn cli_available(&self, binary: &str) -> bool {
        resolve_cli_binary(binary).is_some()
    }
}

pub fn resolve_cli_binary(binary: &str) -> Option<PathBuf> {
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(binary);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut extras = vec![
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/Applications/Rex.app/Contents/Helpers/Rex Server.rex/Contents/MacOS"),
    ];
    if let Some(h) = home {
        extras.push(h.join(".local/bin"));
        extras.push(h.join(".grok/bin"));
        extras.push(h.join("Library/Application Support/com.superlogical.rex/RexServer/Versions/Current/Rex Server.app/Contents/MacOS"));
    }
    for dir in extras {
        let candidate = dir.join(binary);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jxa_terminate_scripts_use_property_access_not_call_syntax() {
        let graceful = MacOsProcessController::terminate_bundle_script(false);
        assert!(graceful.contains(".terminate;"));
        assert!(!graceful.contains(".terminate()"));

        let forced = MacOsProcessController::terminate_bundle_script(true);
        assert!(forced.contains(".forceTerminate;"));
        assert!(!forced.contains(".forceTerminate()"));
    }
}
