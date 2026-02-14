use std::collections::HashMap;
use std::time::Duration;

use anyhow::{Context, Result};
use async_trait::async_trait;

use autoforward_core::protocol::AgentMessage;
use autoforward_core::types::{ListeningPort, PortDiff};

use crate::detector::PortDetector;
use crate::ssh::SshSession;

pub struct AgentDetector {
    agent_port: u16,
    known_ports: HashMap<u16, ListeningPort>,
    pending_messages: Vec<AgentMessage>,
}

impl AgentDetector {
    pub fn new(agent_port: u16) -> Self {
        Self {
            agent_port,
            known_ports: HashMap::new(),
            pending_messages: Vec::new(),
        }
    }

    fn process_message(&mut self, msg: AgentMessage) -> Option<PortDiff> {
        match msg {
            AgentMessage::PortsChanged { ports } => {
                let current_ports: Vec<ListeningPort> = ports
                    .into_iter()
                    .filter_map(|ap| ListeningPort::try_from(ap).ok())
                    .collect();

                let current_map: HashMap<u16, ListeningPort> =
                    current_ports.into_iter().map(|p| (p.port, p)).collect();

                let added: Vec<ListeningPort> = current_map
                    .iter()
                    .filter(|(port, _)| !self.known_ports.contains_key(port))
                    .map(|(_, info)| info.clone())
                    .collect();

                let removed: Vec<u16> = self
                    .known_ports
                    .keys()
                    .filter(|port| !current_map.contains_key(port))
                    .copied()
                    .collect();

                self.known_ports = current_map;

                let diff = PortDiff { added, removed };
                if diff.is_empty() {
                    None
                } else {
                    Some(diff)
                }
            }
            AgentMessage::Heartbeat { .. } => None,
        }
    }
}

#[async_trait]
impl PortDetector for AgentDetector {
    async fn detect(&mut self, session: &SshSession) -> Result<PortDiff> {
        let line = session
            .open_direct_tcpip_line(self.agent_port)
            .await
            .context("failed to connect to remote agent")?;

        if line.trim().is_empty() {
            return Ok(PortDiff {
                added: vec![],
                removed: vec![],
            });
        }

        let msg: AgentMessage =
            serde_json::from_str(line.trim()).context("failed to parse agent message")?;

        Ok(self.process_message(msg).unwrap_or(PortDiff {
            added: vec![],
            removed: vec![],
        }))
    }

    fn poll_interval(&self) -> Option<Duration> {
        None
    }

    fn reset_state(&mut self) {
        self.known_ports.clear();
        self.pending_messages.clear();
    }
}

#[cfg(test)]
mod tests {
    use autoforward_core::protocol::AgentPort;

    use super::*;

    #[test]
    fn test_process_ports_changed() {
        let mut detector = AgentDetector::new(9876);

        let msg = AgentMessage::PortsChanged {
            ports: vec![
                AgentPort {
                    port: 3000,
                    bind_address: "0.0.0.0".to_string(),
                    process_name: Some("node".to_string()),
                    pid: Some(1234),
                },
                AgentPort {
                    port: 5432,
                    bind_address: "127.0.0.1".to_string(),
                    process_name: Some("postgres".to_string()),
                    pid: Some(5678),
                },
            ],
        };

        let diff = detector.process_message(msg).unwrap();
        assert_eq!(diff.added.len(), 2);
        assert!(diff.removed.is_empty());
    }

    #[test]
    fn test_process_heartbeat_skip() {
        let mut detector = AgentDetector::new(9876);

        let msg = AgentMessage::Heartbeat {
            timestamp: 1700000000,
        };

        assert!(detector.process_message(msg).is_none());
    }

    #[test]
    fn test_process_ports_changed_diff() {
        let mut detector = AgentDetector::new(9876);

        // initial ports
        let msg1 = AgentMessage::PortsChanged {
            ports: vec![AgentPort {
                port: 3000,
                bind_address: "0.0.0.0".to_string(),
                process_name: Some("node".to_string()),
                pid: Some(1234),
            }],
        };
        detector.process_message(msg1);

        // port 3000 removed, 5432 added
        let msg2 = AgentMessage::PortsChanged {
            ports: vec![AgentPort {
                port: 5432,
                bind_address: "127.0.0.1".to_string(),
                process_name: Some("postgres".to_string()),
                pid: Some(5678),
            }],
        };
        let diff = detector.process_message(msg2).unwrap();
        assert_eq!(diff.added.len(), 1);
        assert_eq!(diff.added[0].port, 5432);
        assert_eq!(diff.removed, vec![3000]);
    }

    #[test]
    fn test_reset_state() {
        let mut detector = AgentDetector::new(9876);

        let msg = AgentMessage::PortsChanged {
            ports: vec![AgentPort {
                port: 3000,
                bind_address: "0.0.0.0".to_string(),
                process_name: None,
                pid: None,
            }],
        };
        detector.process_message(msg);
        assert!(!detector.known_ports.is_empty());

        detector.reset_state();
        assert!(detector.known_ports.is_empty());
    }
}
