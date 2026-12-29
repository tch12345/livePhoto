//! Tells the user about a newer version. Nothing is asked unless the user presses the button or turned the daily
//! check on, and the request says nothing about the user or their files.

use serde::{Deserialize, Serialize};
use std::process::Command;
use tauri::State;

use crate::error::CommandError;
use crate::state::AppState;

const LATEST: &str = "https://api.github.com/repos/tch12345/livePhoto/releases/latest";
const DOWNLOAD_PAGE: &str = "https://github.com/tch12345/livePhoto/releases/latest";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct UpdateCheck {
    pub current: String,
    /// `None` when this is the newest version.
    pub newer: Option<String>,
}

/// `v0.10.1` is newer than `0.9`. A name that is no version is never newer.
fn newer(tag: &str, current: &str) -> Option<String> {
    let parts = |text: &str| -> Option<Vec<u32>> {
        let mut parts = text.trim_start_matches('v').split('.').map(|part| part.parse().ok()).collect::<Option<Vec<u32>>>()?;
        parts.resize(3.max(parts.len()), 0);
        Some(parts)
    };
    (parts(tag)? > parts(current)?).then(|| tag.trim_start_matches('v').to_string())
}

fn run(program: &str, args: &[&str]) -> Command {
    let mut command = Command::new(program);
    command.args(args);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// Asks GitHub with `curl`, which macOS and Windows 10 and later bring along.
#[tauri::command]
pub async fn check_for_update() -> Result<UpdateCheck, CommandError> {
    tauri::async_runtime::spawn_blocking(|| {
        let args = ["-sSfL", "--proto", "=https", "--max-time", "15", "-A", "LivePhotoStudio", LATEST];
        let answer = run("curl", &args).output().map_err(|err| CommandError::new("update_failed", err))?;
        if !answer.status.success() {
            return Err(CommandError::new("update_failed", String::from_utf8_lossy(&answer.stderr)));
        }
        let release: Release = serde_json::from_slice(&answer.stdout).map_err(|err| CommandError::new("update_failed", err))?;
        let current = env!("CARGO_PKG_VERSION");
        Ok(UpdateCheck { newer: newer(&release.tag_name, current), current: current.into() })
    })
    .await
    .map_err(CommandError::internal)?
}

/// Opens the download page in the browser. The address is fixed, never one that was sent to the app.
#[tauri::command]
pub fn open_download_page() -> Result<(), CommandError> {
    let program = if cfg!(target_os = "windows") { "explorer" } else { "open" };
    run(program, &[DOWNLOAD_PAGE]).spawn().map(drop).map_err(|err| CommandError::new("open_failed", err))
}

#[tauri::command]
pub fn set_check_updates(enabled: bool, state: State<'_, AppState>) -> Result<(), CommandError> {
    state.settings.lock().map_err(CommandError::internal)?.set_check_updates(enabled)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_higher_version_is_newer() {
        assert_eq!(newer("v0.10.0", "0.9.9"), Some("0.10.0".into()));
        assert_eq!(newer("v1", "0.9.9"), Some("1".into()));
        for (tag, current) in [("v0.7.1", "0.7.1"), ("0.7", "0.7.0"), ("v0.6.9", "0.7.0"), ("nightly", "0.7.0")] {
            assert_eq!(newer(tag, current), None, "{tag} {current}");
        }
    }
}
