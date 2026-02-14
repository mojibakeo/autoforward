use std::collections::HashMap;
use std::net::SocketAddr;

use anyhow::{Context, Result};
use tokio::net::TcpListener;
use tokio::process::Child;

use autoforward_core::filter::PortFilter;
use autoforward_core::types::{ActiveTunnel, PortDiff, TunnelState};

use crate::ssh::SshSession;

/// ポートフォワーディングのライフサイクル管理
pub struct TunnelManager {
    filter: PortFilter,
    tunnels: HashMap<u16, ManagedTunnel>,
}

struct ManagedTunnel {
    info: ActiveTunnel,
    process: Child,
}

impl TunnelManager {
    pub fn new(filter: PortFilter) -> Self {
        Self {
            filter,
            tunnels: HashMap::new(),
        }
    }

    /// 差分に基づいてトンネルを追加・削除
    pub async fn apply_diff(&mut self, session: &SshSession, diff: &PortDiff) -> Result<()> {
        // 新規ポートのフォワーディング開始
        for port_info in &diff.added {
            if !self.filter.is_allowed(port_info.port) {
                tracing::debug!("port {} filtered out", port_info.port);
                continue;
            }

            if self.tunnels.contains_key(&port_info.port) {
                continue;
            }

            match self
                .start_forward(session, port_info.port, port_info.process_name.clone())
                .await
            {
                Ok(()) => {
                    tracing::info!(
                        "tunnel established: localhost:{} -> remote:{} {}",
                        port_info.port,
                        port_info.port,
                        port_info
                            .process_name
                            .as_deref()
                            .map(|n| format!("({})", n))
                            .unwrap_or_default()
                    );
                }
                Err(e) => {
                    tracing::error!("failed to forward port {}: {e:#}", port_info.port);
                }
            }
        }

        // 消えたポートのフォワーディング停止
        for port in &diff.removed {
            if let Some(tunnel) = self.tunnels.remove(port) {
                stop_process(tunnel.process);
                tracing::info!("tunnel closed: localhost:{}", port);
            }
        }

        Ok(())
    }

    /// 特定ポートのローカルフォワーディングを開始
    async fn start_forward(
        &mut self,
        session: &SshSession,
        remote_port: u16,
        process_name: Option<String>,
    ) -> Result<()> {
        let local_addr: SocketAddr = ([127, 0, 0, 1], remote_port).into();

        // ローカルポートがすでに使われていないか確認
        let listener = TcpListener::bind(local_addr)
            .await
            .with_context(|| format!("localhost:{remote_port} is already in use"))?;

        drop(listener);

        let process = session.spawn_local_forward(remote_port, remote_port)?;

        self.tunnels.insert(
            remote_port,
            ManagedTunnel {
                info: ActiveTunnel {
                    local_port: remote_port,
                    remote_port,
                    state: TunnelState::Active,
                    process_name,
                },
                process,
            },
        );

        Ok(())
    }

    pub fn reset(&mut self) {
        self.shutdown();
    }

    /// 全トンネル停止
    pub fn shutdown(&mut self) {
        for (port, tunnel) in self.tunnels.drain() {
            stop_process(tunnel.process);
            tracing::info!("tunnel closed: localhost:{port}");
        }
    }

    /// アクティブなトンネル一覧
    #[allow(dead_code)]
    pub fn active_tunnels(&self) -> Vec<&ActiveTunnel> {
        self.tunnels.values().map(|t| &t.info).collect()
    }
}

impl Drop for TunnelManager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn stop_process(mut process: Child) {
    process.start_kill().ok();
}
