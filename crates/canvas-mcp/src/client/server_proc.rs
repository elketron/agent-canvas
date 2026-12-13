//! Background `canvas-server` probing and auto-spawn lifecycle.

use std::fs::{OpenOptions, create_dir_all};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

use super::McpClient;

impl McpClient {
    /// Check whether `canvas-server` is reachable, starting it in the background if needed.
    ///
    /// # Errors
    ///
    /// Returns a human-readable error string if `canvas-server` cannot be reached or started.
    pub async fn ensure_server(&self) -> Result<(), String> {
        let mut ready = self.server_lock.lock().await;
        if *ready {
            return Ok(());
        }
        if self.is_up().await {
            *ready = true;
            return Ok(());
        }
        if self.explicit_url {
            return Err(format!("canvas server not reachable at {}", self.base_url));
        }

        let data_dir = self.root_dir.join("data");
        create_dir_all(&data_dir).map_err(|e| format!("could not create data dir: {e}"))?;
        let log_path = data_dir.join("server.log");
        let log_out = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
            .map_err(|e| format!("could not open {}: {e}", log_path.display()))?;
        let log_err = log_out
            .try_clone()
            .map_err(|e| format!("could not clone log file handle: {e}"))?;

        let bin = find_server_binary();
        let mut cmd = Command::new(&bin);
        cmd.current_dir(&self.root_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log_out))
            .stderr(Stdio::from(log_err));

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("could not spawn {} ({e})", bin.display()))?;

        for _ in 0..60 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if let Ok(Some(status)) = child.try_wait() {
                return Err(format!(
                    "canvas server exited with {status} (see {})",
                    log_path.display()
                ));
            }
            if self.is_up().await {
                *ready = true;
                tracing::info!(url = %self.base_url, "started canvas server");
                return Ok(());
            }
        }

        Err(format!(
            "could not start canvas server (see {})",
            log_path.display()
        ))
    }

    pub(super) async fn server_gone(&self) {
        *self.server_lock.lock().await = false;
    }

    async fn is_up(&self) -> bool {
        self.http
            .get(format!("{}/api/canvases", self.base_url))
            .timeout(Duration::from_millis(800))
            .send()
            .await
            .is_ok_and(|r| r.status().is_success())
    }
}

fn find_server_binary() -> PathBuf {
    if let Ok(explicit) = std::env::var("CANVAS_SERVER_BIN")
        && !explicit.trim().is_empty()
    {
        return PathBuf::from(explicit);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join(format!("canvas-server{}", std::env::consts::EXE_SUFFIX));
        if sibling.exists() {
            return sibling;
        }
    }
    Path::new("canvas-server").to_path_buf()
}
