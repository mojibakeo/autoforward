use std::fmt;
use std::net::Ipv4Addr;

use serde::{Deserialize, Serialize};

/// リモートホストでリッスン中のポート情報
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ListeningPort {
    pub port: u16,
    pub bind_address: Ipv4Addr,
    pub process_name: Option<String>,
    pub pid: Option<u32>,
}

impl fmt::Display for ListeningPort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.process_name {
            Some(name) => write!(f, "{}:{} ({})", self.bind_address, self.port, name),
            None => write!(f, "{}:{}", self.bind_address, self.port),
        }
    }
}

/// ポート検知モード
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DetectionMode {
    Polling,
    Agent,
}

/// トンネルの状態
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TunnelState {
    Active,
    Failed { reason: String },
    Closing,
}

/// 転送中のトンネル情報
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveTunnel {
    pub local_port: u16,
    pub remote_port: u16,
    pub state: TunnelState,
    pub process_name: Option<String>,
}

impl fmt::Display for ActiveTunnel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "localhost:{} -> remote:{}",
            self.local_port, self.remote_port
        )?;
        if let Some(name) = &self.process_name {
            write!(f, " ({})", name)?;
        }
        Ok(())
    }
}

/// PortDetector から返されるポート変化の差分
#[derive(Debug, Clone)]
pub struct PortDiff {
    pub added: Vec<ListeningPort>,
    pub removed: Vec<u16>,
}

impl PortDiff {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_listening_port_display_with_process() {
        let port = ListeningPort {
            port: 3000,
            bind_address: Ipv4Addr::UNSPECIFIED,
            process_name: Some("node".to_string()),
            pid: Some(1234),
        };
        assert_eq!(format!("{port}"), "0.0.0.0:3000 (node)");
    }

    #[test]
    fn test_listening_port_display_without_process() {
        let port = ListeningPort {
            port: 8080,
            bind_address: Ipv4Addr::LOCALHOST,
            process_name: None,
            pid: None,
        };
        assert_eq!(format!("{port}"), "127.0.0.1:8080");
    }

    #[test]
    fn test_active_tunnel_display_with_process() {
        let tunnel = ActiveTunnel {
            local_port: 3000,
            remote_port: 3000,
            state: TunnelState::Active,
            process_name: Some("node".to_string()),
        };
        assert_eq!(format!("{tunnel}"), "localhost:3000 -> remote:3000 (node)");
    }

    #[test]
    fn test_active_tunnel_display_without_process() {
        let tunnel = ActiveTunnel {
            local_port: 5432,
            remote_port: 5432,
            state: TunnelState::Active,
            process_name: None,
        };
        assert_eq!(format!("{tunnel}"), "localhost:5432 -> remote:5432");
    }

    #[test]
    fn test_port_diff_is_empty() {
        let empty = PortDiff {
            added: vec![],
            removed: vec![],
        };
        assert!(empty.is_empty());

        let with_added = PortDiff {
            added: vec![ListeningPort {
                port: 3000,
                bind_address: Ipv4Addr::UNSPECIFIED,
                process_name: None,
                pid: None,
            }],
            removed: vec![],
        };
        assert!(!with_added.is_empty());

        let with_removed = PortDiff {
            added: vec![],
            removed: vec![4000],
        };
        assert!(!with_removed.is_empty());
    }

    #[test]
    fn test_tunnel_state_variants() {
        let active = TunnelState::Active;
        let failed = TunnelState::Failed {
            reason: "timeout".to_string(),
        };
        let closing = TunnelState::Closing;

        assert_eq!(active, TunnelState::Active);
        assert_ne!(active, closing);
        match failed {
            TunnelState::Failed { reason } => assert_eq!(reason, "timeout"),
            _ => panic!("expected Failed"),
        }
    }

    #[test]
    fn test_tunnel_state_serialization() {
        let active = TunnelState::Active;
        let json = serde_json::to_string(&active).unwrap();
        let deserialized: TunnelState = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized, TunnelState::Active);

        let failed = TunnelState::Failed {
            reason: "err".to_string(),
        };
        let json = serde_json::to_string(&failed).unwrap();
        let deserialized: TunnelState = serde_json::from_str(&json).unwrap();
        assert_eq!(
            deserialized,
            TunnelState::Failed {
                reason: "err".to_string()
            }
        );
    }

    #[test]
    fn test_detection_mode_serialization() {
        let polling = DetectionMode::Polling;
        let json = serde_json::to_string(&polling).unwrap();
        assert_eq!(json, "\"polling\"");

        let agent = DetectionMode::Agent;
        let json = serde_json::to_string(&agent).unwrap();
        assert_eq!(json, "\"agent\"");

        let deserialized: DetectionMode = serde_json::from_str("\"polling\"").unwrap();
        assert_eq!(deserialized, DetectionMode::Polling);
    }
}
