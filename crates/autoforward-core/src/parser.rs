use std::net::Ipv4Addr;

use anyhow::Result;

use crate::types::ListeningPort;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteOs {
    MacOs,
    Linux,
}

pub const DETECT_OS_COMMAND: &str = "uname -s";

pub fn parse_os(output: &str) -> RemoteOs {
    match output.trim() {
        "Darwin" => RemoteOs::MacOs,
        _ => RemoteOs::Linux,
    }
}

pub fn listening_ports_command(os: RemoteOs) -> &'static str {
    match os {
        RemoteOs::MacOs => "lsof -iTCP -sTCP:LISTEN -nP -F pcn 2>/dev/null",
        RemoteOs::Linux => "ss -tlnp 2>/dev/null",
    }
}

pub fn parse_listening_ports(output: &str, os: RemoteOs) -> Result<Vec<ListeningPort>> {
    match os {
        RemoteOs::MacOs => parse_lsof(output),
        RemoteOs::Linux => parse_ss(output),
    }
}

/// lsof -F pcn output format:
/// p<pid>
/// c<command>
/// n<bind_addr>:<port>
fn parse_lsof(output: &str) -> Result<Vec<ListeningPort>> {
    let mut ports = Vec::new();
    let mut current_pid: Option<u32> = None;
    let mut current_command: Option<String> = None;

    for line in output.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }

        match line.as_bytes().first() {
            Some(b'p') => {
                current_pid = line[1..].parse().ok();
            }
            Some(b'c') => {
                current_command = Some(line[1..].to_string());
            }
            Some(b'n') => {
                let addr_str = &line[1..];
                if let Some(port_info) = parse_lsof_address(addr_str) {
                    ports.push(ListeningPort {
                        port: port_info.1,
                        bind_address: port_info.0,
                        process_name: current_command.clone(),
                        pid: current_pid,
                    });
                }
            }
            _ => {}
        }
    }

    ports.sort_by_key(|p| p.port);
    ports.dedup_by_key(|p| p.port);

    Ok(ports)
}

fn parse_lsof_address(addr: &str) -> Option<(Ipv4Addr, u16)> {
    let (host, port_str) = addr.rsplit_once(':')?;
    let port: u16 = port_str.parse().ok()?;

    let bind_addr = match host {
        "*" | "0.0.0.0" | "" => Ipv4Addr::UNSPECIFIED,
        "127.0.0.1" | "localhost" => Ipv4Addr::LOCALHOST,
        _ => host.parse().unwrap_or(Ipv4Addr::UNSPECIFIED),
    };

    Some((bind_addr, port))
}

/// ss -tlnp output format (after header):
/// LISTEN 0 128 0.0.0.0:3000 0.0.0.0:* users:(("node",pid=1234,fd=3))
fn parse_ss(output: &str) -> Result<Vec<ListeningPort>> {
    let mut ports = Vec::new();

    for line in output.lines().skip(1) {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 5 {
            continue;
        }

        let local_addr = parts[3];

        if local_addr.starts_with('[') {
            continue;
        }

        let Some((host, port_str)) = local_addr.rsplit_once(':') else {
            continue;
        };
        let Ok(port) = port_str.parse::<u16>() else {
            continue;
        };

        let bind_address = match host {
            "*" | "0.0.0.0" | "" => Ipv4Addr::UNSPECIFIED,
            "127.0.0.1" => Ipv4Addr::LOCALHOST,
            _ => host.parse().unwrap_or(Ipv4Addr::UNSPECIFIED),
        };

        let (process_name, pid) = parts
            .get(5)
            .map(|s| parse_ss_users(s))
            .unwrap_or((None, None));

        ports.push(ListeningPort {
            port,
            bind_address,
            process_name,
            pid,
        });
    }

    ports.sort_by_key(|p| p.port);
    ports.dedup_by_key(|p| p.port);

    Ok(ports)
}

fn parse_ss_users(s: &str) -> (Option<String>, Option<u32>) {
    let inner = s
        .strip_prefix("users:((\"")
        .and_then(|s| s.strip_suffix("))"));

    let Some(inner) = inner else {
        return (None, None);
    };

    let name = inner.split('"').next().map(String::from);

    let pid = inner
        .split(',')
        .find_map(|part| part.strip_prefix("pid="))
        .and_then(|p| p.parse().ok());

    (name, pid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_lsof() {
        let output = r#"p1234
cnode
n*:3000
n127.0.0.1:3001
p5678
cvite
n*:5173
"#;
        let ports = parse_lsof(output).unwrap();
        assert_eq!(ports.len(), 3);
        assert_eq!(ports[0].port, 3000);
        assert_eq!(ports[0].process_name.as_deref(), Some("node"));
        assert_eq!(ports[1].port, 3001);
        assert_eq!(ports[2].port, 5173);
        assert_eq!(ports[2].process_name.as_deref(), Some("vite"));
    }

    #[test]
    fn test_parse_ss() {
        let output = r#"State  Recv-Q Send-Q Local Address:Port  Peer Address:Port Process
LISTEN 0      128    0.0.0.0:3000       0.0.0.0:*     users:(("node",pid=1234,fd=3))
LISTEN 0      128    0.0.0.0:5173       0.0.0.0:*     users:(("vite",pid=5678,fd=4))
LISTEN 0      128    [::]:3000          [::]:*        users:(("node",pid=1234,fd=4))
"#;
        let ports = parse_ss(output).unwrap();
        assert_eq!(ports.len(), 2);
        assert_eq!(ports[0].port, 3000);
        assert_eq!(ports[0].process_name.as_deref(), Some("node"));
        assert_eq!(ports[1].port, 5173);
    }

    #[test]
    fn test_parse_os() {
        assert_eq!(parse_os("Darwin\n"), RemoteOs::MacOs);
        assert_eq!(parse_os("Linux\n"), RemoteOs::Linux);
    }

    #[test]
    fn test_parse_empty_output() {
        let lsof_ports = parse_lsof("").unwrap();
        assert!(lsof_ports.is_empty());

        let ss_ports = parse_ss("").unwrap();
        assert!(ss_ports.is_empty());
    }

    #[test]
    fn test_parse_lsof_dedup() {
        let output = "p1234\ncnode\nn*:3000\nn127.0.0.1:3000\n";
        let ports = parse_lsof(output).unwrap();
        assert_eq!(ports.len(), 1);
        assert_eq!(ports[0].port, 3000);
    }

    #[test]
    fn test_parse_lsof_localhost_address() {
        let output = "p1234\ncnode\nn127.0.0.1:3000\n";
        let ports = parse_lsof(output).unwrap();
        assert_eq!(ports[0].bind_address, Ipv4Addr::LOCALHOST);
    }

    #[test]
    fn test_parse_lsof_unspecified_address() {
        let output = "p1234\ncnode\nn0.0.0.0:3000\n";
        let ports = parse_lsof(output).unwrap();
        assert_eq!(ports[0].bind_address, Ipv4Addr::UNSPECIFIED);
    }

    #[test]
    fn test_parse_ss_no_users_column() {
        let output = "State  Recv-Q Send-Q Local Address:Port  Peer Address:Port Process\nLISTEN 0      128    0.0.0.0:8080       0.0.0.0:*\n";
        let ports = parse_ss(output).unwrap();
        assert_eq!(ports.len(), 1);
        assert_eq!(ports[0].port, 8080);
        assert!(ports[0].process_name.is_none());
        assert!(ports[0].pid.is_none());
    }

    #[test]
    fn test_parse_ss_invalid_users_format() {
        let output = "State  Recv-Q Send-Q Local Address:Port  Peer Address:Port Process\nLISTEN 0      128    0.0.0.0:8080       0.0.0.0:*     badformat\n";
        let ports = parse_ss(output).unwrap();
        assert_eq!(ports.len(), 1);
        assert!(ports[0].process_name.is_none());
    }

    #[test]
    fn test_parse_ss_dedup() {
        let output = "State  Recv-Q Send-Q Local Address:Port  Peer Address:Port Process\nLISTEN 0      128    0.0.0.0:3000       0.0.0.0:*\nLISTEN 0      128    127.0.0.1:3000     0.0.0.0:*\n";
        let ports = parse_ss(output).unwrap();
        assert_eq!(ports.len(), 1);
    }
}
