use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::types::DetectionMode;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub connection: ConnectionConfig,
    #[serde(default)]
    pub detection: DetectionConfig,
    #[serde(default)]
    pub filter: FilterConfig,
    #[serde(default)]
    pub log: LogConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionConfig {
    /// ~/.ssh/config の Host 名
    pub host: String,
    /// SSH ユーザー名（省略時は ssh_config から解決）
    pub user: Option<String>,
    /// SSH ポート（省略時は ssh_config から解決、デフォルト 22）
    pub port: Option<u16>,
    /// 秘密鍵パス（省略時は ssh-agent or デフォルトキー）
    pub identity_file: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectionConfig {
    /// "polling" or "agent"
    #[serde(default = "default_detection_mode")]
    pub mode: DetectionMode,
    /// polling モード時のインターバル（秒）
    #[serde(default = "default_poll_interval")]
    pub poll_interval_secs: u64,
    /// agent モード時に agent がリッスンするポート
    #[serde(default = "default_agent_port")]
    pub agent_port: u16,
}

impl Default for DetectionConfig {
    fn default() -> Self {
        Self {
            mode: default_detection_mode(),
            poll_interval_secs: default_poll_interval(),
            agent_port: default_agent_port(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FilterConfig {
    /// 対象ポートレンジ（例: ["3000-9000", "27017"]）
    #[serde(default)]
    pub ranges: Vec<String>,
    /// レンジ外でも許可するポート
    #[serde(default)]
    pub whitelist: Vec<u16>,
    /// レンジ内でも除外するポート
    #[serde(default)]
    pub blacklist: Vec<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogConfig {
    /// tracing のレベル（"info", "debug", "trace" など）
    #[serde(default = "default_log_level")]
    pub level: String,
}

impl Default for LogConfig {
    fn default() -> Self {
        Self {
            level: default_log_level(),
        }
    }
}

fn default_detection_mode() -> DetectionMode {
    DetectionMode::Polling
}

fn default_poll_interval() -> u64 {
    3
}

fn default_agent_port() -> u16 {
    9876
}

fn default_log_level() -> String {
    "info".to_string()
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let content = std::fs::read_to_string(path)
            .with_context(|| format!("failed to read config: {}", path.display()))?;
        let config: Self =
            toml::from_str(&content).with_context(|| "failed to parse config TOML")?;
        Ok(config)
    }

    pub fn default_path() -> PathBuf {
        if let Some(xdg_config_home) = std::env::var_os("XDG_CONFIG_HOME") {
            return PathBuf::from(xdg_config_home)
                .join("autoforward")
                .join("config.toml");
        }

        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home)
                .join(".config")
                .join("autoforward")
                .join("config.toml");
        }

        dirs_next::config_dir()
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join("autoforward")
            .join("config.toml")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn test_load_valid_toml() {
        let dir = std::env::temp_dir().join("autoforward-test-config");
        std::fs::create_dir_all(&dir).ok();
        let path = dir.join("valid.toml");

        let mut f = std::fs::File::create(&path).unwrap();
        writeln!(
            f,
            r#"
[connection]
host = "test-host"
user = "testuser"
port = 2222

[detection]
mode = "polling"
poll_interval_secs = 5

[filter]
ranges = ["3000-9000"]
whitelist = [5432]
blacklist = [4000]

[log]
level = "debug"
"#
        )
        .unwrap();

        let config = Config::load(&path).unwrap();
        assert_eq!(config.connection.host, "test-host");
        assert_eq!(config.connection.user.as_deref(), Some("testuser"));
        assert_eq!(config.connection.port, Some(2222));
        assert_eq!(config.detection.mode, DetectionMode::Polling);
        assert_eq!(config.detection.poll_interval_secs, 5);
        assert_eq!(config.filter.ranges, vec!["3000-9000"]);
        assert_eq!(config.log.level, "debug");

        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn test_load_file_not_found() {
        let result = Config::load(Path::new("/nonexistent/path/config.toml"));
        assert!(result.is_err());
    }

    #[test]
    fn test_load_invalid_toml() {
        let dir = std::env::temp_dir().join("autoforward-test-config");
        std::fs::create_dir_all(&dir).ok();
        let path = dir.join("invalid.toml");

        std::fs::write(&path, "this is not valid toml [[[").unwrap();

        let result = Config::load(&path);
        assert!(result.is_err());

        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn test_default_values() {
        let dir = std::env::temp_dir().join("autoforward-test-config");
        std::fs::create_dir_all(&dir).ok();
        let path = dir.join("minimal.toml");

        std::fs::write(
            &path,
            r#"
[connection]
host = "minimal-host"
"#,
        )
        .unwrap();

        let config = Config::load(&path).unwrap();
        assert_eq!(config.detection.mode, DetectionMode::Polling);
        assert_eq!(config.detection.poll_interval_secs, 3);
        assert_eq!(config.detection.agent_port, 9876);
        assert_eq!(config.log.level, "info");
        assert!(config.filter.ranges.is_empty());
        assert!(config.filter.whitelist.is_empty());
        assert!(config.filter.blacklist.is_empty());
        assert!(config.connection.user.is_none());
        assert!(config.connection.port.is_none());

        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn test_default_path() {
        let path = Config::default_path();
        let path_str = path.to_string_lossy();
        assert!(path_str.contains("autoforward"));
        assert!(path_str.ends_with("config.toml"));
    }
}
