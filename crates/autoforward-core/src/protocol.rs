use std::net::Ipv4Addr;

use serde::{Deserialize, Serialize};

use crate::types::ListeningPort;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum AgentMessage {
    PortsChanged { ports: Vec<AgentPort> },
    Heartbeat { timestamp: u64 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentPort {
    pub port: u16,
    pub bind_address: String,
    pub process_name: Option<String>,
    pub pid: Option<u32>,
}

impl TryFrom<AgentPort> for ListeningPort {
    type Error = anyhow::Error;

    fn try_from(ap: AgentPort) -> Result<Self, Self::Error> {
        let bind_address: Ipv4Addr = match ap.bind_address.as_str() {
            "*" | "0.0.0.0" | "" => Ipv4Addr::UNSPECIFIED,
            "127.0.0.1" | "localhost" => Ipv4Addr::LOCALHOST,
            other => other.parse()?,
        };

        Ok(Self {
            port: ap.port,
            bind_address,
            process_name: ap.process_name,
            pid: ap.pid,
        })
    }
}

impl From<&ListeningPort> for AgentPort {
    fn from(lp: &ListeningPort) -> Self {
        Self {
            port: lp.port,
            bind_address: lp.bind_address.to_string(),
            process_name: lp.process_name.clone(),
            pid: lp.pid,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_agent_message_ports_changed_roundtrip() {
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

        let json = serde_json::to_string(&msg).unwrap();
        let deserialized: AgentMessage = serde_json::from_str(&json).unwrap();

        match deserialized {
            AgentMessage::PortsChanged { ports } => {
                assert_eq!(ports.len(), 2);
                assert_eq!(ports[0].port, 3000);
                assert_eq!(ports[1].port, 5432);
            }
            _ => panic!("expected PortsChanged"),
        }
    }

    #[test]
    fn test_agent_message_heartbeat_roundtrip() {
        let msg = AgentMessage::Heartbeat {
            timestamp: 1700000000,
        };

        let json = serde_json::to_string(&msg).unwrap();
        let deserialized: AgentMessage = serde_json::from_str(&json).unwrap();

        match deserialized {
            AgentMessage::Heartbeat { timestamp } => {
                assert_eq!(timestamp, 1700000000);
            }
            _ => panic!("expected Heartbeat"),
        }
    }

    #[test]
    fn test_agent_port_to_listening_port() {
        let ap = AgentPort {
            port: 3000,
            bind_address: "0.0.0.0".to_string(),
            process_name: Some("node".to_string()),
            pid: Some(1234),
        };

        let lp = ListeningPort::try_from(ap).unwrap();
        assert_eq!(lp.port, 3000);
        assert_eq!(lp.bind_address, Ipv4Addr::UNSPECIFIED);
        assert_eq!(lp.process_name.as_deref(), Some("node"));
        assert_eq!(lp.pid, Some(1234));
    }

    #[test]
    fn test_agent_port_wildcard_address() {
        let ap = AgentPort {
            port: 8080,
            bind_address: "*".to_string(),
            process_name: None,
            pid: None,
        };

        let lp = ListeningPort::try_from(ap).unwrap();
        assert_eq!(lp.bind_address, Ipv4Addr::UNSPECIFIED);
    }

    #[test]
    fn test_agent_port_localhost_address() {
        let ap = AgentPort {
            port: 8080,
            bind_address: "127.0.0.1".to_string(),
            process_name: None,
            pid: None,
        };

        let lp = ListeningPort::try_from(ap).unwrap();
        assert_eq!(lp.bind_address, Ipv4Addr::LOCALHOST);
    }

    #[test]
    fn test_agent_port_invalid_address() {
        let ap = AgentPort {
            port: 8080,
            bind_address: "not-an-ip".to_string(),
            process_name: None,
            pid: None,
        };

        assert!(ListeningPort::try_from(ap).is_err());
    }

    #[test]
    fn test_agent_port_from_listening_port() {
        let lp = ListeningPort {
            port: 3000,
            bind_address: Ipv4Addr::UNSPECIFIED,
            process_name: Some("node".to_string()),
            pid: Some(1234),
        };

        let ap = AgentPort::from(&lp);
        assert_eq!(ap.port, 3000);
        assert_eq!(ap.bind_address, "0.0.0.0");
        assert_eq!(ap.process_name.as_deref(), Some("node"));
    }
}
