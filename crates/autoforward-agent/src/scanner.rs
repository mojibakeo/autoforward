use std::collections::HashMap;

use anyhow::{bail, Result};

use autoforward_core::parser::{listening_ports_command, parse_listening_ports, RemoteOs};
use autoforward_core::types::{ListeningPort, PortDiff};

pub struct LocalScanner {
    known_ports: HashMap<u16, ListeningPort>,
    os: RemoteOs,
}

impl LocalScanner {
    pub fn new() -> Self {
        let os_output = std::env::consts::OS;
        let os = match os_output {
            "macos" => RemoteOs::MacOs,
            _ => RemoteOs::Linux,
        };

        Self {
            known_ports: HashMap::new(),
            os,
        }
    }

    pub async fn scan(&mut self) -> Result<PortDiff> {
        let command = listening_ports_command(self.os);
        let output = tokio::process::Command::new("sh")
            .arg("-c")
            .arg(command)
            .output()
            .await?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            bail!(
                "port scan command failed: `{command}` status={:?} stderr={}",
                output.status.code(),
                stderr.trim()
            );
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let current_ports = parse_listening_ports(&stdout, self.os)?;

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

        Ok(PortDiff { added, removed })
    }

    #[allow(dead_code)]
    pub fn current_ports(&self) -> Vec<&ListeningPort> {
        self.known_ports.values().collect()
    }
}
