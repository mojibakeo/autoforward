use anyhow::{bail, Result};

use crate::config::FilterConfig;

/// ポートレンジのパース済み表現
#[derive(Debug, Clone)]
struct PortRange {
    start: u16,
    end: u16,
}

impl PortRange {
    fn contains(&self, port: u16) -> bool {
        port >= self.start && port <= self.end
    }
}

/// FilterConfig からパースしたフィルタ
#[derive(Debug, Clone)]
pub struct PortFilter {
    ranges: Vec<PortRange>,
    whitelist: Vec<u16>,
    blacklist: Vec<u16>,
}

impl PortFilter {
    pub fn from_config(config: &FilterConfig) -> Result<Self> {
        let ranges = config
            .ranges
            .iter()
            .map(|s| parse_range(s))
            .collect::<Result<Vec<_>>>()?;

        Ok(Self {
            ranges,
            whitelist: config.whitelist.clone(),
            blacklist: config.blacklist.clone(),
        })
    }

    /// ポートが転送対象かどうか判定
    pub fn is_allowed(&self, port: u16) -> bool {
        // blacklist は最優先で除外
        if self.blacklist.contains(&port) {
            return false;
        }

        // whitelist に入っていれば無条件許可
        if self.whitelist.contains(&port) {
            return true;
        }

        // レンジが未設定なら全許可（blacklist 除く）
        if self.ranges.is_empty() {
            return true;
        }

        // いずれかのレンジに含まれるか
        self.ranges.iter().any(|r| r.contains(port))
    }
}

/// "3000-9000" や "5432" をパース
fn parse_range(s: &str) -> Result<PortRange> {
    let s = s.trim();
    match s.split_once('-') {
        Some((start_str, end_str)) => {
            let start: u16 = start_str.trim().parse()?;
            let end: u16 = end_str.trim().parse()?;
            if start > end {
                bail!("invalid port range: {start} > {end}");
            }
            Ok(PortRange { start, end })
        }
        None => {
            let port: u16 = s.parse()?;
            Ok(PortRange {
                start: port,
                end: port,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_range_filter() {
        let filter = PortFilter::from_config(&FilterConfig {
            ranges: vec!["3000-9000".to_string()],
            whitelist: vec![5432],
            blacklist: vec![4000],
        })
        .unwrap();

        assert!(filter.is_allowed(3000));
        assert!(filter.is_allowed(5173));
        assert!(filter.is_allowed(9000));
        assert!(!filter.is_allowed(2999));
        assert!(!filter.is_allowed(9001));

        // blacklist は range 内でも除外
        assert!(!filter.is_allowed(4000));

        // whitelist は range 外でも許可（5432 は 3000-9000 内だが blacklist でないので元々 true）
        assert!(filter.is_allowed(5432));
    }

    #[test]
    fn test_whitelist_outside_range() {
        let filter = PortFilter::from_config(&FilterConfig {
            ranges: vec!["3000-4000".to_string()],
            whitelist: vec![27017],
            blacklist: vec![],
        })
        .unwrap();

        assert!(!filter.is_allowed(27018));
        assert!(filter.is_allowed(27017)); // whitelist で許可
        assert!(filter.is_allowed(3500));
    }

    #[test]
    fn test_no_ranges_allows_all() {
        let filter = PortFilter::from_config(&FilterConfig {
            ranges: vec![],
            whitelist: vec![],
            blacklist: vec![22],
        })
        .unwrap();

        assert!(filter.is_allowed(3000));
        assert!(filter.is_allowed(8080));
        assert!(!filter.is_allowed(22));
    }

    #[test]
    fn test_single_port_range() {
        let filter = PortFilter::from_config(&FilterConfig {
            ranges: vec!["5432".to_string()],
            whitelist: vec![],
            blacklist: vec![],
        })
        .unwrap();

        assert!(filter.is_allowed(5432));
        assert!(!filter.is_allowed(5433));
    }

    #[test]
    fn test_blacklist_overrides_whitelist() {
        let filter = PortFilter::from_config(&FilterConfig {
            ranges: vec![],
            whitelist: vec![8080],
            blacklist: vec![8080],
        })
        .unwrap();

        assert!(!filter.is_allowed(8080));
    }

    #[test]
    fn test_inverted_range_error() {
        let result = PortFilter::from_config(&FilterConfig {
            ranges: vec!["9000-3000".to_string()],
            whitelist: vec![],
            blacklist: vec![],
        });

        assert!(result.is_err());
    }

    #[test]
    fn test_non_numeric_range_error() {
        let result = PortFilter::from_config(&FilterConfig {
            ranges: vec!["abc-def".to_string()],
            whitelist: vec![],
            blacklist: vec![],
        });

        assert!(result.is_err());
    }

    #[test]
    fn test_multiple_ranges() {
        let filter = PortFilter::from_config(&FilterConfig {
            ranges: vec!["3000-4000".to_string(), "8000-9000".to_string()],
            whitelist: vec![],
            blacklist: vec![],
        })
        .unwrap();

        assert!(filter.is_allowed(3000));
        assert!(filter.is_allowed(3500));
        assert!(filter.is_allowed(4000));
        assert!(!filter.is_allowed(5000));
        assert!(filter.is_allowed(8000));
        assert!(filter.is_allowed(8500));
        assert!(filter.is_allowed(9000));
        assert!(!filter.is_allowed(9001));
    }
}
