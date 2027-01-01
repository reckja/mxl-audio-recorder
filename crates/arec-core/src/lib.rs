//! aRec core library (configuration, HTTP surface, recording engine).

pub mod api;
pub mod auth;
pub mod config;
pub mod control;
pub mod engine;
pub mod export;
pub mod http;
pub mod inputs;
pub mod monitor;
pub mod nmos;
pub mod project;
pub mod ring;
pub mod senders;
pub mod state;
pub mod takes;
pub mod webui;

/// Version from Cargo.toml.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Process exit codes (sysexits-style plus signal convention).
pub mod exit {
    /// Invalid configuration (EX_CONFIG).
    pub const CONFIG: i32 = 78;
    /// Port bind failure (EX_TEMPFAIL).
    pub const BIND: i32 = 75;
    /// Terminated by SIGTERM (128 + 15).
    pub const SIGTERM: i32 = 143;
    /// Terminated by SIGINT (128 + 2).
    pub const SIGINT: i32 = 130;
}

/// Fatal startup errors and their exit codes.
#[derive(Debug)]
pub enum AppError {
    Config(config::ConfigError),
    Bind {
        addr: String,
        source: std::io::Error,
    },
}

impl AppError {
    pub fn exit_code(&self) -> i32 {
        match self {
            AppError::Config(_) => exit::CONFIG,
            AppError::Bind { .. } => exit::BIND,
        }
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AppError::Config(e) => write!(f, "{e}"),
            AppError::Bind { addr, source } => write!(f, "cannot bind {addr}: {source}"),
        }
    }
}

impl std::error::Error for AppError {}

impl From<config::ConfigError> for AppError {
    fn from(e: config::ConfigError) -> Self {
        AppError::Config(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_code_mapping() {
        let c = AppError::Config(config::ConfigError::new("X", "bad"));
        assert_eq!(c.exit_code(), 78);
        let b = AppError::Bind {
            addr: "0.0.0.0:1".into(),
            source: std::io::Error::from(std::io::ErrorKind::AddrInUse),
        };
        assert_eq!(b.exit_code(), 75);
        assert_eq!(exit::SIGTERM, 143);
    }
}
