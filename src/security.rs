use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ApiSecurityConfig {
    pub enabled: bool,
    pub read_token: String,
    pub mutate_token: String,
    #[serde(default)]
    pub extension_tokens: BTreeMap<String, String>,
    #[serde(default)]
    pub plugin_tokens: BTreeMap<String, String>,
    #[serde(default)]
    pub pairing_code: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ApiScope {
    Read,
    Mutate,
    Admin,
}

pub fn random_token() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

fn pairing_code() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..12].to_uppercase()
}

pub fn security_path() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("aerie")
        .join("security.json")
}

pub fn load_or_create() -> ApiSecurityConfig {
    let path = security_path();
    if let Ok(text) = std::fs::read_to_string(&path) {
        if let Ok(mut config) = serde_json::from_str::<ApiSecurityConfig>(&text) {
            if config.read_token.len() >= 32 && config.mutate_token.len() >= 32 {
                config.extension_tokens.retain(|origin, token| {
                    (origin.starts_with("chrome-extension://")
                        || origin.starts_with("moz-extension://"))
                        && token.len() >= 32
                });
                config.plugin_tokens.retain(|label, token| {
                    label.bytes().all(|byte| {
                        byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
                    }) && token.len() >= 32
                });
                if config.pairing_code.len() < 12 {
                    config.pairing_code = pairing_code();
                    let _ = save(&config);
                }
                return config;
            }
        }
    }
    let config = ApiSecurityConfig {
        enabled: false,
        read_token: random_token(),
        mutate_token: random_token(),
        extension_tokens: BTreeMap::new(),
        plugin_tokens: BTreeMap::new(),
        pairing_code: pairing_code(),
    };
    let _ = save(&config);
    config
}

pub fn save(config: &ApiSecurityConfig) -> std::io::Result<()> {
    let path = security_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(config)?;
    std::fs::write(&temporary, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&temporary, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(temporary, path)?;
    Ok(())
}

pub fn token_matches(left: &str, right: &str) -> bool {
    let left = left.as_bytes();
    let right = right.as_bytes();
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0_u8, |acc, (left, right)| acc | (left ^ right))
        == 0
}

impl ApiSecurityConfig {
    pub fn master_scope(&self, candidate: &str) -> Option<ApiScope> {
        if token_matches(candidate, &self.mutate_token) {
            Some(ApiScope::Admin)
        } else if token_matches(candidate, &self.read_token) {
            Some(ApiScope::Read)
        } else {
            None
        }
    }

    pub fn pairing_code_matches(&self, candidate: &str) -> bool {
        token_matches(candidate.trim(), &self.pairing_code)
    }

    pub fn pair_extension(&mut self, origin: &str) -> String {
        if let Some(existing) = self.extension_tokens.get(origin) {
            return existing.clone();
        }
        let paired = random_token();
        self.extension_tokens
            .insert(origin.to_string(), paired.clone());
        paired
    }

    pub fn plugin_token(&mut self, label: &str) -> String {
        if let Some(existing) = self.plugin_tokens.get(label) {
            return existing.clone();
        }
        let paired = random_token();
        self.plugin_tokens.insert(label.to_string(), paired.clone());
        paired
    }
}

#[derive(Default)]
pub struct ApiRateLimiter {
    windows: std::collections::HashMap<String, std::collections::VecDeque<std::time::Instant>>,
}

impl ApiRateLimiter {
    pub fn allow(&mut self, key: &str, limit: usize) -> bool {
        let now = std::time::Instant::now();
        let cutoff = now - std::time::Duration::from_secs(60);
        let window = self.windows.entry(key.to_string()).or_default();
        while window.front().is_some_and(|instant| *instant < cutoff) {
            window.pop_front();
        }
        if window.len() >= limit {
            return false;
        }
        window.push_back(now);
        true
    }

    pub fn prune(&mut self) {
        let cutoff = std::time::Instant::now() - std::time::Duration::from_secs(120);
        self.windows.retain(|_, window| {
            while window.front().is_some_and(|instant| *instant < cutoff) {
                window.pop_front();
            }
            !window.is_empty()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_tokens_without_length_oracle_in_equal_lengths() {
        assert!(token_matches("abc", "abc"));
        assert!(!token_matches("abc", "abd"));
        assert!(!token_matches("abc", "abcd"));
    }

    #[test]
    fn extension_pairing_is_stable() {
        let mut config = ApiSecurityConfig {
            enabled: true,
            read_token: "r".repeat(32),
            mutate_token: "m".repeat(32),
            extension_tokens: BTreeMap::new(),
            plugin_tokens: BTreeMap::new(),
            pairing_code: "ABCDEF123456".into(),
        };
        assert!(config.pairing_code_matches("ABCDEF123456"));
        assert!(!config.pairing_code_matches("ABCDEF123457"));
        let first = config.pair_extension("chrome-extension://fixture");
        assert_eq!(first, config.pair_extension("chrome-extension://fixture"));
        assert_ne!(first, config.pair_extension("chrome-extension://other"));
    }

    #[test]
    fn plugin_tokens_are_stable_per_label() {
        let mut config = ApiSecurityConfig {
            enabled: true,
            read_token: "r".repeat(32),
            mutate_token: "m".repeat(32),
            extension_tokens: BTreeMap::new(),
            plugin_tokens: BTreeMap::new(),
            pairing_code: "ABCDEF123456".into(),
        };
        let first = config.plugin_token("pfixture-abcdef12");
        assert_eq!(first, config.plugin_token("pfixture-abcdef12"));
        assert_ne!(first, config.plugin_token("pother-abcdef12"));
    }

    #[test]
    fn rate_limiter_bounds_sliding_minute() {
        let mut limiter = ApiRateLimiter::default();
        assert!(limiter.allow("fixture", 2));
        assert!(limiter.allow("fixture", 2));
        assert!(!limiter.allow("fixture", 2));
        assert!(limiter.allow("other", 2));
    }
}
