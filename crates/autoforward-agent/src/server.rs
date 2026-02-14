use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::sync::{broadcast, RwLock};

use autoforward_core::protocol::{AgentMessage, AgentPort};
use autoforward_core::types::ListeningPort;

pub struct AgentServer {
    listener: TcpListener,
    tx: broadcast::Sender<AgentMessage>,
    latest_ports: std::sync::Arc<RwLock<Vec<AgentPort>>>,
}

impl AgentServer {
    pub async fn bind(addr: &str) -> Result<Self> {
        let listener = TcpListener::bind(addr).await?;
        let (tx, _) = broadcast::channel(64);
        let latest_ports = std::sync::Arc::new(RwLock::new(Vec::new()));
        tracing::info!("agent server listening on {addr}");
        Ok(Self {
            listener,
            tx,
            latest_ports,
        })
    }

    pub fn sender(&self) -> broadcast::Sender<AgentMessage> {
        self.tx.clone()
    }

    pub fn latest_ports_handle(&self) -> std::sync::Arc<RwLock<Vec<AgentPort>>> {
        self.latest_ports.clone()
    }

    pub async fn serve(self) {
        loop {
            match self.listener.accept().await {
                Ok((stream, peer)) => {
                    tracing::info!("client connected: {peer}");
                    let mut rx = self.tx.subscribe();
                    let latest_ports = self.latest_ports.clone();
                    tokio::spawn(async move {
                        let (_, mut writer) = stream.into_split();

                        let snapshot = { latest_ports.read().await.clone() };
                        if !snapshot.is_empty() {
                            let initial = AgentMessage::PortsChanged { ports: snapshot };
                            if write_message(&mut writer, &initial).await.is_err() {
                                tracing::info!(
                                    "client disconnected before initial snapshot: {peer}"
                                );
                                return;
                            }
                        }

                        loop {
                            match rx.recv().await {
                                Ok(msg) => {
                                    if write_message(&mut writer, &msg).await.is_err() {
                                        break;
                                    }
                                }
                                Err(broadcast::error::RecvError::Lagged(n)) => {
                                    tracing::warn!("client lagged by {n} messages");
                                }
                                Err(broadcast::error::RecvError::Closed) => break,
                            }
                        }
                        tracing::info!("client disconnected: {peer}");
                    });
                }
                Err(e) => {
                    tracing::error!("accept error: {e}");
                }
            }
        }
    }
}

async fn write_message(
    writer: &mut tokio::net::tcp::OwnedWriteHalf,
    msg: &AgentMessage,
) -> Result<()> {
    let json = serde_json::to_string(msg)?;
    writer.write_all(json.as_bytes()).await?;
    writer.write_all(b"\n").await?;
    Ok(())
}

pub fn build_ports_changed(ports: &[&ListeningPort]) -> AgentMessage {
    AgentMessage::PortsChanged {
        ports: ports.iter().map(|p| AgentPort::from(*p)).collect(),
    }
}

pub fn build_heartbeat() -> AgentMessage {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    AgentMessage::Heartbeat { timestamp }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, BufReader};
    use tokio::net::TcpStream;

    #[tokio::test]
    async fn test_server_ports_changed() {
        let server = AgentServer::bind("127.0.0.1:0").await.unwrap();
        let addr = server.listener.local_addr().unwrap();
        let tx = server.sender();

        tokio::spawn(async move {
            server.serve().await;
        });

        tokio::time::sleep(std::time::Duration::from_millis(50)).await;

        let stream = TcpStream::connect(addr).await.unwrap();
        let mut reader = BufReader::new(stream);

        // wait for server to accept and subscribe
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;

        let ports = [ListeningPort {
            port: 3000,
            bind_address: std::net::Ipv4Addr::UNSPECIFIED,
            process_name: Some("node".to_string()),
            pid: Some(1234),
        }];
        let port_refs: Vec<&ListeningPort> = ports.iter().collect();
        let msg = build_ports_changed(&port_refs);
        tx.send(msg).unwrap();

        let mut line = String::new();
        reader.read_line(&mut line).await.unwrap();

        let received: AgentMessage = serde_json::from_str(line.trim()).unwrap();
        match received {
            AgentMessage::PortsChanged { ports } => {
                assert_eq!(ports.len(), 1);
                assert_eq!(ports[0].port, 3000);
            }
            _ => panic!("expected PortsChanged"),
        }
    }

    #[tokio::test]
    async fn test_server_heartbeat() {
        let server = AgentServer::bind("127.0.0.1:0").await.unwrap();
        let addr = server.listener.local_addr().unwrap();
        let tx = server.sender();

        tokio::spawn(async move {
            server.serve().await;
        });

        tokio::time::sleep(std::time::Duration::from_millis(50)).await;

        let stream = TcpStream::connect(addr).await.unwrap();
        let mut reader = BufReader::new(stream);

        // wait for server to accept and subscribe
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;

        let msg = build_heartbeat();
        tx.send(msg).unwrap();

        let mut line = String::new();
        reader.read_line(&mut line).await.unwrap();

        let received: AgentMessage = serde_json::from_str(line.trim()).unwrap();
        match received {
            AgentMessage::Heartbeat { timestamp } => {
                assert!(timestamp > 0);
            }
            _ => panic!("expected Heartbeat"),
        }
    }
}
