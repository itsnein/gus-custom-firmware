pub mod config;
pub mod convert;
pub mod protocol;
pub mod registry;
pub mod sender;

#[cfg(target_os = "linux")]
pub mod alsa_ffi;

use std::sync::Once;
use tracing_subscriber::EnvFilter;

static LOG_INIT: Once = Once::new();

pub fn init_logging() {
    LOG_INIT.call_once(|| {
        let cfg = config::DriverConfig::load();
        let fallback_lvl = cfg
            .log_level
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("info");
        let filter = EnvFilter::try_from_env("CMSP_DRIVER_LOG_LEVEL")
            .or_else(|_| EnvFilter::try_from_default_env())
            .unwrap_or_else(|_| EnvFilter::new(fallback_lvl));

        if let Some(ref log_path) = cfg.log_file
            && let Ok(file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(log_path)
        {
            let _ = tracing_subscriber::fmt()
                .with_env_filter(filter)
                .with_ansi(false)
                .with_writer(std::sync::Mutex::new(file))
                .try_init();
            return;
        }

        let _ = tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_writer(std::io::stderr)
            .try_init();
    });
}
