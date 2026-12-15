//! Warm headless Chromium child process and CDP target helpers.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};

use crate::cdp::CdpClient;
use crate::error::{Error, Result};

/// A running headless Chromium instance connected over CDP.
pub struct WarmBrowser {
    child: Child,
    cdp: CdpClient,
    _user_data_dir: tempfile::TempDir,
}

impl std::fmt::Debug for WarmBrowser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WarmBrowser")
            .field("alive", &self.cdp.is_alive())
            .finish_non_exhaustive()
    }
}

impl WarmBrowser {
    /// Locate a Chromium/Chrome binary on this machine.
    #[must_use]
    pub fn find_executable() -> Option<PathBuf> {
        let candidates = [
            std::env::var("CANVAS_CHROMIUM_PATH").ok(),
            std::env::var("CHROME_PATH").ok(),
            Some("/usr/bin/chromium".to_owned()),
            Some("/usr/bin/chromium-browser".to_owned()),
            Some("/usr/bin/google-chrome".to_owned()),
            Some("/usr/bin/google-chrome-stable".to_owned()),
            Some("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome".to_owned()),
            Some("/Applications/Chromium.app/Contents/MacOS/Chromium".to_owned()),
        ];
        for path_str in candidates.into_iter().flatten() {
            let p = Path::new(&path_str);
            if p.exists() {
                return Some(p.to_path_buf());
            }
        }
        None
    }

    /// Launch a headless Chromium process and connect to its browser CDP WebSocket.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Launch`] or [`Error::Cdp`] if spawning or connecting fails.
    pub async fn launch() -> Result<Self> {
        let exe = Self::find_executable().ok_or_else(|| {
            Error::Launch(
                "Failed to locate Chromium for headless rendering. Set CANVAS_CHROMIUM_PATH or install chromium."
                    .to_owned(),
            )
        })?;
        let user_data_dir = tempfile::tempdir()?;

        let mut child = Command::new(&exe)
            .arg("--headless=new")
            .arg("--remote-debugging-port=0")
            .arg("--no-sandbox")
            .arg("--disable-gpu")
            .arg("--disable-dev-shm-usage")
            .arg("--mute-audio")
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .arg(format!("--user-data-dir={}", user_data_dir.path().display()))
            .arg("about:blank")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| Error::Launch(format!("Failed to spawn {}: {e}", exe.display())))?;

        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| Error::Launch("Chromium stderr not captured".to_owned()))?;
        let mut lines = BufReader::new(stderr).lines();

        let ws_url = tokio::time::timeout(Duration::from_secs(30), async {
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(pos) = line.find("DevTools listening on ") {
                    let url = line[pos + "DevTools listening on ".len()..].trim().to_owned();
                    tokio::spawn(async move {
                        while let Ok(Some(_)) = lines.next_line().await {}
                    });
                    return Some(url);
                }
            }
            None
        })
        .await
        .map_err(|_| Error::Launch("Timed out waiting for Chromium DevTools URL".to_owned()))?
        .ok_or_else(|| {
            Error::Launch("Chromium exited before reporting DevTools URL".to_owned())
        })?;

        let cdp = CdpClient::connect(&ws_url, Duration::from_secs(5)).await?;
        tracing::info!(exe = %exe.display(), ws = %ws_url, "warm headless Chromium started");

        Ok(Self {
            child,
            cdp,
            _user_data_dir: user_data_dir,
        })
    }

    /// Whether the process and CDP WebSocket are still running.
    pub fn is_alive(&mut self) -> bool {
        self.cdp.is_alive() && matches!(self.child.try_wait(), Ok(None))
    }

    /// Borrow the CDP client handle.
    #[must_use]
    pub fn cdp(&self) -> CdpClient {
        self.cdp.clone()
    }

    /// Terminate the Chromium process.
    pub async fn kill(&mut self) {
        let _ = self.child.kill().await;
    }
}

pub(crate) async fn create_target(cdp: &CdpClient, url: &str) -> Result<String> {
    let res = cdp
        .call(
            None,
            "Target.createTarget",
            json!({ "url": url }),
            Duration::from_secs(5),
        )
        .await?;
    res.get("targetId")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| Error::Cdp("Target.createTarget missing targetId".to_owned()))
}

pub(crate) async fn attach_target(cdp: &CdpClient, target_id: &str) -> Result<String> {
    let res = cdp
        .call(
            None,
            "Target.attachToTarget",
            json!({ "targetId": target_id, "flatten": true }),
            Duration::from_secs(5),
        )
        .await?;
    res.get("sessionId")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| Error::Cdp("Target.attachToTarget missing sessionId".to_owned()))
}

pub(crate) async fn close_target(cdp: &CdpClient, target_id: &str) -> Result<()> {
    let _ = cdp
        .call(
            None,
            "Target.closeTarget",
            json!({ "targetId": target_id }),
            Duration::from_secs(3),
        )
        .await?;
    Ok(())
}
