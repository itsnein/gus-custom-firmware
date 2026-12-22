use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

pub const DEFAULT_CONFIG_PATHS: &[&str] = &[
    "/etc/cmsp-alsa-driver.toml",
    "/usr/local/etc/cmsp-alsa-driver.toml",
    "/musicapps/celmusper/etc/cmsp_driver.toml",
    "/musicapps/custom/cmsp/cmsp_driver.toml",
    "/celmusper/etc.default/cmsp_driver.toml",
];

pub const VALID_PAYLOAD_SIZES: &[usize] = &[96, 192, 288, 360, 720, 1440];
/// Exact `report_interval_ms` values accepted by `celmusper-transport` (`5 | 10 | 20 | 50` ms;
/// any other value is rejected with `audio_setting_ack: invalid_report_interval`).
pub const VALID_REPORT_INTERVALS_MS: &[u32] = &[5, 10, 20, 50];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DriverConfig {
    /// Automatically discover `_celmusper-transport._tcp.local.` endpoints on the LAN via mDNS.
    pub auto_discover: bool,
    /// Exclude endpoints running on this host's own IPv4 addresses (prevents loopback to local transport).
    pub exclude_local: bool,
    /// Receiver pre-roll buffer in milliseconds (`start_play_time_ms` in `audio_setting`, default 200).
    pub start_play_time_ms: u32,
    /// ALSA period size requested on receiver (`period_size` in `audio_setting`, 0 or 64..=16384, default 1024).
    pub period_size: u32,
    /// Receiver TCP `report` telemetry interval in milliseconds (default 50).
    pub report_interval_ms: u32,
    /// UDP audio payload size in bytes (must be one of 96, 192, 288, 360, 720, 1440; default 1440).
    pub payload_size: usize,
    /// Number of recently sent UDP packets retained for NACK retransmission (default 1024).
    pub retransmit_window: usize,
    /// Optional log file path for diagnostics (can also be overridden via `CMSP_DRIVER_LOG`).
    pub log_file: Option<String>,
    /// Optional log level filter (e.g. `"info"`, `"debug"`, `"warn"`; overridden by `CMSP_DRIVER_LOG_LEVEL` / `RUST_LOG`).
    pub log_level: Option<String>,
    /// Optional static/pinned CMSP endpoints (registered immediately before mDNS replies arrive).
    pub targets: Vec<TargetEndpointConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TargetEndpointConfig {
    /// Friendly name shown in ALSA / Roon Audio Settings (e.g., "Gustard R30").
    pub name: String,
    /// `IP:port` of the `celmusper-transport` endpoint (default port is `5700`).
    pub addr: SocketAddr,
    /// Optional short ALSA card ID suffix (ASCII alphanumeric, max 9 chars, e.g. "R30").
    pub id: Option<String>,
    /// Optional receiver ALSA `card_index` override (default: first DAC from `hello_ack`).
    pub card_index: Option<u8>,
}

impl Default for DriverConfig {
    fn default() -> Self {
        Self {
            auto_discover: true,
            exclude_local: true,
            start_play_time_ms: 200,
            period_size: 1024,
            report_interval_ms: 50,
            payload_size: 1440,
            retransmit_window: 1024,
            log_file: std::env::var("CMSP_DRIVER_LOG").ok().filter(|s| !s.is_empty()),
            log_level: std::env::var("CMSP_DRIVER_LOG_LEVEL")
                .ok()
                .filter(|s| !s.is_empty()),
            targets: Vec::new(),
        }
    }
}

impl DriverConfig {
    pub fn load() -> Self {
        if let Ok(env_path) = std::env::var("CMSP_DRIVER_CONFIG") {
            let p = PathBuf::from(env_path);
            if p.is_file()
                && let Ok(cfg) = Self::load_from_path(&p)
            {
                return cfg;
            }
        }
        for candidate in DEFAULT_CONFIG_PATHS {
            let p = Path::new(candidate);
            if p.is_file()
                && let Ok(cfg) = Self::load_from_path(p)
            {
                return cfg;
            }
        }
        Self::default()
    }

    pub fn load_from_path(path: &Path) -> Result<Self, String> {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("failed reading {}: {e}", path.display()))?;
        let mut cfg: Self = toml::from_str(&raw)
            .map_err(|e| format!("failed parsing {}: {e}", path.display()))?;
        cfg.start_play_time_ms = cfg.start_play_time_ms.clamp(50, 5000);
        if cfg.period_size != 0 {
            cfg.period_size = cfg.period_size.clamp(64, 16384);
        }
        // celmusper-transport strictly accepts only {5, 10, 20, 50} ms (else invalid_report_interval)
        if !VALID_REPORT_INTERVALS_MS.contains(&cfg.report_interval_ms) {
            cfg.report_interval_ms = 50;
        }
        if !VALID_PAYLOAD_SIZES.contains(&cfg.payload_size) {
            cfg.payload_size = 1440;
        }
        cfg.retransmit_window = cfg.retransmit_window.clamp(128, 16384);
        if let Ok(env_log) = std::env::var("CMSP_DRIVER_LOG")
            && !env_log.is_empty()
        {
            cfg.log_file = Some(env_log);
        }
        if let Ok(env_lvl) = std::env::var("CMSP_DRIVER_LOG_LEVEL")
            && !env_lvl.is_empty()
        {
            cfg.log_level = Some(env_lvl);
        }
        Ok(cfg)
    }
}
