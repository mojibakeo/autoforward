use std::collections::HashMap;
use std::time::Duration;

use anyhow::Result;
use async_trait::async_trait;

use crate::ssh::SshSession;
use autoforward_core::parser::{
    listening_ports_command, parse_listening_ports, parse_os, RemoteOs, DETECT_OS_COMMAND,
};
use autoforward_core::types::{ListeningPort, PortDiff};

/// ポート検知の抽象
#[async_trait]
pub trait PortDetector: Send {
    /// リモートのポート変化を検知して差分を返す
    async fn detect(&mut self, session: &SshSession) -> Result<PortDiff>;

    /// ポーリング間隔（None ならイベント駆動）
    fn poll_interval(&self) -> Option<Duration>;

    /// 内部状態をリセット（再接続時に呼ぶ）
    fn reset_state(&mut self);
}

/// SSH 経由のポーリングによるポート検知
pub struct PollingDetector {
    interval: Duration,
    known_ports: HashMap<u16, ListeningPort>,
    remote_os: Option<RemoteOs>,
}

impl PollingDetector {
    pub fn new(interval_secs: u64) -> Self {
        Self {
            interval: Duration::from_secs(interval_secs),
            known_ports: HashMap::new(),
            remote_os: None,
        }
    }

    pub fn reset(&mut self) {
        self.known_ports.clear();
        self.remote_os = None;
    }

    async fn detect_remote_os(&self, session: &SshSession) -> Result<RemoteOs> {
        let output = session.exec(DETECT_OS_COMMAND).await?;
        Ok(parse_os(&output))
    }
}

#[async_trait]
impl PortDetector for PollingDetector {
    async fn detect(&mut self, session: &SshSession) -> Result<PortDiff> {
        // 初回のみ OS 検出
        let os = match self.remote_os {
            Some(os) => os,
            None => {
                let os = self.detect_remote_os(session).await?;
                tracing::info!("remote OS detected: {:?}", os);
                self.remote_os = Some(os);
                os
            }
        };

        let command = listening_ports_command(os);
        let output = session.exec(command).await?;
        let current_ports = parse_listening_ports(&output, os)?;

        let current_map: HashMap<u16, ListeningPort> =
            current_ports.into_iter().map(|p| (p.port, p)).collect();

        // 新規ポートを検出
        let added: Vec<ListeningPort> = current_map
            .iter()
            .filter(|(port, _)| !self.known_ports.contains_key(port))
            .map(|(_, info)| info.clone())
            .collect();

        // 消えたポートを検出
        let removed: Vec<u16> = self
            .known_ports
            .keys()
            .filter(|port| !current_map.contains_key(port))
            .copied()
            .collect();

        self.known_ports = current_map;

        Ok(PortDiff { added, removed })
    }

    fn poll_interval(&self) -> Option<Duration> {
        Some(self.interval)
    }

    fn reset_state(&mut self) {
        self.reset();
    }
}
