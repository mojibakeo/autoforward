use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};

use autoforward_core::config::ConnectionConfig;

#[derive(Clone)]
pub struct SshSession {
    host: String,
    user: Option<String>,
    port: Option<u16>,
    identity_file: Option<PathBuf>,
}

impl SshSession {
    pub async fn connect(config: &ConnectionConfig) -> Result<Self> {
        let session = Self {
            host: config.host.clone(),
            user: config.user.clone(),
            port: config.port,
            identity_file: config
                .identity_file
                .as_ref()
                .map(|p| expand_home_path(p.as_path())),
        };

        // 起動時点で認証/到達性だけ確認する
        session.exec("true").await?;
        Ok(session)
    }

    pub async fn exec(&self, command: &str) -> Result<String> {
        let mut cmd = self.base_ssh_command();
        cmd.arg(command);
        let output = cmd
            .output()
            .await
            .context("failed to execute ssh command")?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            bail!(
                "remote command failed (status {:?}): {}",
                output.status.code(),
                stderr.trim()
            );
        }

        String::from_utf8(output.stdout).context("command output is not valid UTF-8")
    }

    pub async fn open_direct_tcpip_line(&self, remote_port: u16) -> Result<String> {
        let mut cmd = self.base_ssh_command();
        cmd.arg("-W")
            .arg(format!("127.0.0.1:{remote_port}"))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .stdin(Stdio::null());

        let mut child = cmd.spawn().context("failed to spawn ssh -W process")?;
        let stdout = child
            .stdout
            .take()
            .context("failed to capture ssh stdout")?;

        let mut reader = BufReader::new(stdout);
        let mut line = String::new();

        let read_result =
            tokio::time::timeout(Duration::from_secs(10), reader.read_line(&mut line))
                .await
                .context("timeout waiting for agent message over ssh -W")??;

        child.start_kill().ok();

        if read_result == 0 {
            bail!("no data received from remote agent");
        }

        Ok(line)
    }

    pub fn spawn_local_forward(&self, local_port: u16, remote_port: u16) -> Result<Child> {
        let mut cmd = self.base_ssh_command();
        cmd.arg("-N")
            .arg("-o")
            .arg("ExitOnForwardFailure=yes")
            .arg("-L")
            .arg(format!("127.0.0.1:{local_port}:127.0.0.1:{remote_port}"))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .stdin(Stdio::null());

        cmd.spawn().context("failed to spawn ssh local forward")
    }

    #[allow(dead_code)]
    pub async fn is_connected(&self) -> bool {
        self.exec("true").await.is_ok()
    }

    fn base_ssh_command(&self) -> Command {
        let mut cmd = Command::new("ssh");
        cmd.arg("-o").arg("BatchMode=yes");

        if let Some(port) = self.port {
            cmd.arg("-p").arg(port.to_string());
        }
        if let Some(user) = &self.user {
            cmd.arg("-l").arg(user);
        }
        if let Some(identity_file) = &self.identity_file {
            cmd.arg("-i").arg(identity_file);
        }

        cmd.arg(&self.host);
        cmd
    }
}

fn expand_home_path(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    if raw == "~" {
        return std::env::var("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| path.to_path_buf());
    }
    if let Some(suffix) = raw.strip_prefix("~/") {
        return std::env::var("HOME")
            .map(|home| PathBuf::from(home).join(suffix))
            .unwrap_or_else(|_| path.to_path_buf());
    }
    path.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_expand_home_path() {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
        let expanded = expand_home_path(Path::new("~/.ssh/id_ed25519"));
        assert_eq!(expanded, PathBuf::from(home).join(".ssh/id_ed25519"));
    }
}
