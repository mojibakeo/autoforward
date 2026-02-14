use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::types::ActiveTunnel;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum IpcRequest {
    GetStatus,
    Shutdown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum IpcResponse {
    Status {
        tunnels: Vec<TunnelInfo>,
        uptime_secs: u64,
        connected: bool,
    },
    ShutdownAck,
    Error {
        message: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TunnelInfo {
    pub local_port: u16,
    pub remote_port: u16,
    pub process_name: Option<String>,
}

impl From<&ActiveTunnel> for TunnelInfo {
    fn from(tunnel: &ActiveTunnel) -> Self {
        Self {
            local_port: tunnel.local_port,
            remote_port: tunnel.remote_port,
            process_name: tunnel.process_name.clone(),
        }
    }
}

pub fn socket_path() -> PathBuf {
    let runtime_dir = dirs_next::runtime_dir()
        .or_else(|| std::env::var("TMPDIR").ok().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    runtime_dir.join("autoforward.sock")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ipc_request_json_roundtrip() {
        let requests = vec![IpcRequest::GetStatus, IpcRequest::Shutdown];

        for req in &requests {
            let json = serde_json::to_string(req).unwrap();
            let deserialized: IpcRequest = serde_json::from_str(&json).unwrap();
            assert_eq!(
                std::mem::discriminant(req),
                std::mem::discriminant(&deserialized)
            );
        }
    }

    #[test]
    fn test_ipc_response_json_roundtrip() {
        let responses = vec![
            IpcResponse::Status {
                tunnels: vec![TunnelInfo {
                    local_port: 3000,
                    remote_port: 3000,
                    process_name: Some("node".to_string()),
                }],
                uptime_secs: 120,
                connected: true,
            },
            IpcResponse::ShutdownAck,
            IpcResponse::Error {
                message: "something went wrong".to_string(),
            },
        ];

        for resp in &responses {
            let json = serde_json::to_string(resp).unwrap();
            let deserialized: IpcResponse = serde_json::from_str(&json).unwrap();
            assert_eq!(
                std::mem::discriminant(resp),
                std::mem::discriminant(&deserialized)
            );
        }
    }

    #[test]
    fn test_tunnel_info_from_active_tunnel() {
        use crate::types::TunnelState;

        let tunnel = ActiveTunnel {
            local_port: 3000,
            remote_port: 3000,
            state: TunnelState::Active,
            process_name: Some("node".to_string()),
        };

        let info = TunnelInfo::from(&tunnel);
        assert_eq!(info.local_port, 3000);
        assert_eq!(info.remote_port, 3000);
        assert_eq!(info.process_name.as_deref(), Some("node"));
    }

    #[test]
    fn test_tunnel_info_from_active_tunnel_no_process() {
        use crate::types::TunnelState;

        let tunnel = ActiveTunnel {
            local_port: 5432,
            remote_port: 5432,
            state: TunnelState::Failed {
                reason: "err".to_string(),
            },
            process_name: None,
        };

        let info = TunnelInfo::from(&tunnel);
        assert_eq!(info.local_port, 5432);
        assert!(info.process_name.is_none());
    }

    #[test]
    fn test_socket_path_returns_valid_path() {
        let path = socket_path();
        assert!(path.to_str().unwrap().ends_with("autoforward.sock"));
    }
}
