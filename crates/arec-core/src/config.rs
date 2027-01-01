//! Configuration: environment variables > optional JSON file > defaults.
//!
//! Empty environment values count as unset. JSON file keys are the same names
//! as the environment variables; unknown keys are rejected.

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};

/// All known setting names (env var names == JSON keys).
pub const KEYS: &[&str] = &[
    "STATE_DIR",
    "LIBRARY_DIR",
    "EXPORT_DIR",
    "WEB_PORT",
    "NMOS_PORT",
    "MEDIAMTX_RTSP_PORT",
    "MEDIAMTX_WHEP_PORT",
    "MEDIAMTX_ICE_UDP_PORT",
    "PREVIEW_PATH_PREFIX",
    "PREVIEW_PUBLISH_URL",
    "PREVIEW_WHEP_URL",
    "MEDIAMTX_API_URL",
    "MEDIAMTX_BIN",
    "NMOS_SEED",
    "NMOS_LABEL",
    "NMOS_TAGS",
    "NMOS_HOST_ADDRESS",
    "NMOS_REGISTRY_ADDRESS",
    "NMOS_REGISTRY_PORT",
    "NMOS_QUERY_ADDRESS",
    "NMOS_QUERY_PORT",
    "NMOS_DNS_SD",
    "MXL_LIB_PATH",
    "MXL_DOMAIN_SCAN_PATH",
    "MXL_OUTPUT_DOMAIN_DIR",
    "MXL_OUTPUT_DOMAIN_ID",
    "MXL_HISTORY_DURATION_NS",
    "MXL_CLEANUP_ON_EXIT",
    "SHUTDOWN_TIMEOUT_S",
    "RECORDER_RT_PRIORITY",
    "API_TOKEN",
    "WIDGET_FRAME_ANCESTORS",
    "WEB_ROOT",
];

/// Web port (decision by Jan, 31 Dec 2026; check against the real port overview of the stack).
pub const DEFAULT_WEB_PORT: u16 = 8210;
/// NMOS port; the NMOS WebSocket is planned on this port + 1 (3363).
pub const DEFAULT_NMOS_PORT: u16 = 3362;
/// Built-in MediaMTX RTSP port (stand-alone operation only).
pub const DEFAULT_MEDIAMTX_RTSP_PORT: u16 = 8974;
/// Built-in MediaMTX WHEP port (stand-alone operation only).
pub const DEFAULT_MEDIAMTX_WHEP_PORT: u16 = 8619;
/// Built-in MediaMTX ICE UDP port (stand-alone operation only).
pub const DEFAULT_MEDIAMTX_ICE_UDP_PORT: u16 = 8219;
/// Path prefix on MediaMTX for the monitoring streams.
pub const DEFAULT_PREVIEW_PATH_PREFIX: &str = "stack/audio-recorder";
/// Program of the built-in MediaMTX (looked up in `PATH`).
pub const DEFAULT_MEDIAMTX_BIN: &str = "mediamtx";
/// Highest allowed SCHED_FIFO priority for the recorder thread.
pub const MAX_RT_PRIORITY: u8 = 49;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError {
    pub key: String,
    pub message: String,
}

impl ConfigError {
    pub fn new(key: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid configuration: {}: {}", self.key, self.message)
    }
}

impl std::error::Error for ConfigError {}

/// A secret that never prints its value.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Secret(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(<redacted>)")
    }
}

impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

/// Where libmxl comes from (`MXL_LIB_PATH`, SPECIFICATION.md 11).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum MxlLib {
    /// Not set: `libmxl.so.1` through the dynamic linker (`LD_LIBRARY_PATH`).
    #[default]
    Linker,
    /// A directory that contains `libmxl.so.1`.
    Dir(PathBuf),
    /// `off`: do not load libmxl (development and tests); the engine is unavailable.
    Off,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub state_dir: PathBuf,
    pub library_dir: PathBuf,
    /// Results of the export jobs (`EXPORT_DIR`, proposal, SPECIFICATION.md 9.4); `None` =
    /// `<LIBRARY_DIR>/.export`.
    pub export_dir: Option<PathBuf>,
    pub web_port: u16,
    pub nmos_port: u16,
    pub mediamtx_rtsp_port: u16,
    pub mediamtx_whep_port: u16,
    pub mediamtx_ice_udp_port: u16,
    pub preview_path_prefix: String,
    /// RTSP base of the shared MediaMTX (`PREVIEW_PUBLISH_URL`); `None` = built-in MediaMTX.
    pub preview_publish_url: Option<String>,
    /// WHEP base of the MediaMTX (`PREVIEW_WHEP_URL`).
    pub preview_whep_url: Option<String>,
    /// API of the MediaMTX (`MEDIAMTX_API_URL`); read and checked only.
    pub mediamtx_api_url: Option<String>,
    /// Program of the built-in MediaMTX (`MEDIAMTX_BIN`).
    pub mediamtx_bin: String,
    pub nmos_seed: Option<String>,
    pub nmos_label: Option<String>,
    pub nmos_tags: serde_json::Map<String, serde_json::Value>,
    pub nmos_host_address: Option<String>,
    pub nmos_registry_address: Option<String>,
    pub nmos_registry_port: Option<u16>,
    pub nmos_query_address: Option<String>,
    pub nmos_query_port: Option<u16>,
    pub nmos_dns_sd: bool,
    pub mxl_lib: MxlLib,
    pub mxl_domain_scan_path: PathBuf,
    pub mxl_output_domain_dir: Option<PathBuf>,
    pub mxl_output_domain_id: Option<String>,
    pub mxl_history_duration_ns: u64,
    pub mxl_cleanup_on_exit: bool,
    pub shutdown_timeout_s: u64,
    /// `None` = off.
    pub recorder_rt_priority: Option<u8>,
    pub api_token: Option<Secret>,
    pub widget_frame_ancestors: String,
    /// Directory of the built web UI (`WEB_ROOT`, proposal, SPECIFICATION.md 12.6); `None` = not served.
    pub web_root: Option<PathBuf>,
}

impl Settings {
    /// Where the export jobs put their results (SPECIFICATION.md 9.4).
    pub fn export_dir(&self) -> PathBuf {
        self.export_dir
            .clone()
            .unwrap_or_else(|| self.library_dir.join(".export"))
    }

    /// Load from the process environment and an optional JSON file.
    pub fn load(file: Option<&Path>) -> Result<Self, ConfigError> {
        let file_map = match file {
            Some(p) => Some(read_file(p)?),
            None => None,
        };
        Self::from_sources(|k| std::env::var(k).ok(), file_map.as_ref())
    }

    /// Pure resolution: `env` > `file` > defaults.
    pub fn from_sources(
        env: impl Fn(&str) -> Option<String>,
        file: Option<&HashMap<String, String>>,
    ) -> Result<Self, ConfigError> {
        if let Some(f) = file {
            let mut unknown: Vec<&String> =
                f.keys().filter(|k| !KEYS.contains(&k.as_str())).collect();
            unknown.sort();
            if let Some(k) = unknown.first() {
                return Err(ConfigError::new(
                    k.as_str(),
                    "unknown setting in config file",
                ));
            }
        }
        let get = |k: &str| -> Option<String> {
            env(k).filter(|v| !v.is_empty()).or_else(|| {
                file.and_then(|f| f.get(k))
                    .filter(|v| !v.is_empty())
                    .cloned()
            })
        };

        let nmos_tags = match get("NMOS_TAGS") {
            None => serde_json::Map::new(),
            Some(v) => parse_tags(&v).map_err(|m| ConfigError::new("NMOS_TAGS", m))?,
        };

        Ok(Settings {
            state_dir: path(&get, "STATE_DIR")?.unwrap_or_else(|| "/config".into()),
            library_dir: path(&get, "LIBRARY_DIR")?.unwrap_or_else(|| "/data/library".into()),
            export_dir: path(&get, "EXPORT_DIR")?,
            web_port: port(&get, "WEB_PORT")?.unwrap_or(DEFAULT_WEB_PORT),
            nmos_port: port(&get, "NMOS_PORT")?.unwrap_or(DEFAULT_NMOS_PORT),
            mediamtx_rtsp_port: port(&get, "MEDIAMTX_RTSP_PORT")?
                .unwrap_or(DEFAULT_MEDIAMTX_RTSP_PORT),
            mediamtx_whep_port: port(&get, "MEDIAMTX_WHEP_PORT")?
                .unwrap_or(DEFAULT_MEDIAMTX_WHEP_PORT),
            mediamtx_ice_udp_port: port(&get, "MEDIAMTX_ICE_UDP_PORT")?
                .unwrap_or(DEFAULT_MEDIAMTX_ICE_UDP_PORT),
            preview_path_prefix: path_prefix(&get)?,
            preview_publish_url: url(&get, "PREVIEW_PUBLISH_URL", &["rtsp://"])?,
            preview_whep_url: url(&get, "PREVIEW_WHEP_URL", &["http://", "https://"])?,
            mediamtx_api_url: url(&get, "MEDIAMTX_API_URL", &["http://", "https://"])?,
            mediamtx_bin: text(&get, "MEDIAMTX_BIN")?
                .unwrap_or_else(|| DEFAULT_MEDIAMTX_BIN.into()),
            nmos_seed: text(&get, "NMOS_SEED")?,
            nmos_label: text(&get, "NMOS_LABEL")?,
            nmos_tags,
            nmos_host_address: text(&get, "NMOS_HOST_ADDRESS")?,
            nmos_registry_address: text(&get, "NMOS_REGISTRY_ADDRESS")?,
            nmos_registry_port: port(&get, "NMOS_REGISTRY_PORT")?,
            nmos_query_address: text(&get, "NMOS_QUERY_ADDRESS")?,
            nmos_query_port: port(&get, "NMOS_QUERY_PORT")?,
            nmos_dns_sd: boolean(&get, "NMOS_DNS_SD")?.unwrap_or(false),
            mxl_lib: match text(&get, "MXL_LIB_PATH")? {
                None => MxlLib::Linker,
                Some(v) if v == "off" => MxlLib::Off,
                Some(v) => MxlLib::Dir(PathBuf::from(v)),
            },
            mxl_domain_scan_path: path(&get, "MXL_DOMAIN_SCAN_PATH")?
                .unwrap_or_else(|| "/Volumes/mxl".into()),
            mxl_output_domain_dir: path(&get, "MXL_OUTPUT_DOMAIN_DIR")?,
            mxl_output_domain_id: text(&get, "MXL_OUTPUT_DOMAIN_ID")?,
            mxl_history_duration_ns: unsigned(&get, "MXL_HISTORY_DURATION_NS")?
                .unwrap_or(200_000_000),
            mxl_cleanup_on_exit: boolean(&get, "MXL_CLEANUP_ON_EXIT")?.unwrap_or(false),
            shutdown_timeout_s: match unsigned(&get, "SHUTDOWN_TIMEOUT_S")? {
                Some(0) => {
                    return Err(ConfigError::new("SHUTDOWN_TIMEOUT_S", "must be at least 1"))
                }
                Some(v) => v,
                None => 10,
            },
            recorder_rt_priority: rt_priority(&get)?,
            api_token: api_token(&get)?,
            widget_frame_ancestors: text(&get, "WIDGET_FRAME_ANCESTORS")?
                .unwrap_or_else(|| "'self'".into()),
            web_root: path(&get, "WEB_ROOT")?,
        })
    }
}

fn read_file(p: &Path) -> Result<HashMap<String, String>, ConfigError> {
    let name = "config file";
    let raw = std::fs::read_to_string(p)
        .map_err(|e| ConfigError::new(name, format!("cannot read {}: {e}", p.display())))?;
    let v: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|e| ConfigError::new(name, format!("{}: not valid JSON: {e}", p.display())))?;
    let obj = v
        .as_object()
        .ok_or_else(|| ConfigError::new(name, "top level must be a JSON object"))?;
    let mut out = HashMap::new();
    for (k, v) in obj {
        let s = match v {
            serde_json::Value::Null => continue,
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Bool(_)
            | serde_json::Value::Number(_)
            | serde_json::Value::Object(_) => v.to_string(),
            serde_json::Value::Array(_) => {
                return Err(ConfigError::new(k.as_str(), "arrays are not allowed here"))
            }
        };
        out.insert(k.clone(), s);
    }
    Ok(out)
}

type Getter<'a> = &'a dyn Fn(&str) -> Option<String>;

fn text(get: Getter, key: &str) -> Result<Option<String>, ConfigError> {
    match get(key) {
        None => Ok(None),
        Some(v) if v.trim() != v => Err(ConfigError::new(key, "leading/trailing whitespace")),
        Some(v) => Ok(Some(v)),
    }
}

/// `API_TOKEN`: absent, or 16 to 128 characters of a safe alphabet (SPECIFICATION 14.1).
/// The error never contains the value.
fn api_token(get: Getter) -> Result<Option<Secret>, ConfigError> {
    match text(get, "API_TOKEN")? {
        None => Ok(None),
        Some(v) => {
            crate::auth::validate_token(&v).map_err(|why| ConfigError::new("API_TOKEN", why))?;
            Ok(Some(Secret(v)))
        }
    }
}

fn path(get: Getter, key: &str) -> Result<Option<PathBuf>, ConfigError> {
    Ok(text(get, key)?.map(PathBuf::from))
}

fn port(get: Getter, key: &str) -> Result<Option<u16>, ConfigError> {
    match get(key) {
        None => Ok(None),
        Some(v) => match v.parse::<u16>() {
            Ok(p) if p > 0 => Ok(Some(p)),
            _ => Err(ConfigError::new(
                key,
                format!("'{v}' is not a port (1-65535)"),
            )),
        },
    }
}

/// `PREVIEW_PATH_PREFIX`: letters `a-z`, digits, `- . _` and `/` between the parts; leading and
/// trailing `/` are dropped. Becomes part of the MediaMTX paths and of the WHEP URL.
fn path_prefix(get: Getter) -> Result<String, ConfigError> {
    let key = "PREVIEW_PATH_PREFIX";
    let Some(v) = text(get, key)? else {
        return Ok(DEFAULT_PREVIEW_PATH_PREFIX.into());
    };
    let v = v.trim_matches('/').to_string();
    let ok = !v.is_empty()
        && v.split('/')
            .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
        && v.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-._/".contains(&b));
    if ok {
        Ok(v)
    } else {
        Err(ConfigError::new(
            key,
            format!("'{v}': use a-z 0-9 - . _ and / between non-empty parts"),
        ))
    }
}

/// A URL with one of the `schemes`, without credentials, query or fragment; a trailing `/`
/// is dropped (the paths are appended to it).
fn url(get: Getter, key: &str, schemes: &[&str]) -> Result<Option<String>, ConfigError> {
    let Some(v) = text(get, key)? else {
        return Ok(None);
    };
    if !schemes.iter().any(|s| v.starts_with(s)) {
        return Err(ConfigError::new(
            key,
            format!("'{v}' must start with {}", schemes.join(" or ")),
        ));
    }
    if v.contains('@') || v.contains('?') || v.contains('#') || v.chars().any(char::is_whitespace) {
        return Err(ConfigError::new(
            key,
            "must not contain credentials, a query, a fragment or spaces",
        ));
    }
    Ok(Some(v.trim_end_matches('/').to_string()))
}

fn unsigned(get: Getter, key: &str) -> Result<Option<u64>, ConfigError> {
    match get(key) {
        None => Ok(None),
        Some(v) => v
            .parse::<u64>()
            .map(Some)
            .map_err(|_| ConfigError::new(key, format!("'{v}' is not a non-negative integer"))),
    }
}

fn boolean(get: Getter, key: &str) -> Result<Option<bool>, ConfigError> {
    match get(key) {
        None => Ok(None),
        Some(v) => match v.to_ascii_lowercase().as_str() {
            "true" | "1" => Ok(Some(true)),
            "false" | "0" => Ok(Some(false)),
            _ => Err(ConfigError::new(
                key,
                format!("'{v}' is not a boolean (true/false/1/0)"),
            )),
        },
    }
}

fn rt_priority(get: Getter) -> Result<Option<u8>, ConfigError> {
    let key = "RECORDER_RT_PRIORITY";
    match get(key) {
        None => Ok(None),
        Some(v) if v.eq_ignore_ascii_case("off") => Ok(None),
        Some(v) => match v.parse::<u8>() {
            Ok(p) if (1..=MAX_RT_PRIORITY).contains(&p) => Ok(Some(p)),
            _ => Err(ConfigError::new(
                key,
                format!("'{v}' is not 'off' or an integer 1-{MAX_RT_PRIORITY}"),
            )),
        },
    }
}

/// NMOS tags: JSON object mapping string -> array of strings.
fn parse_tags(v: &str) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let val: serde_json::Value =
        serde_json::from_str(v).map_err(|e| format!("not valid JSON: {e}"))?;
    let obj = val.as_object().ok_or("must be a JSON object")?;
    for (k, vals) in obj {
        let ok = vals
            .as_array()
            .map(|a| a.iter().all(|x| x.is_string()))
            .unwrap_or(false);
        if !ok {
            return Err(format!("tag '{k}' must map to an array of strings"));
        }
    }
    Ok(obj.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let m: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k| m.get(k).cloned()
    }

    fn file(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn mxl_lib_path_is_a_directory_or_off() {
        let dir = Settings::from_sources(env(&[("MXL_LIB_PATH", "/opt/mxl/lib")]), None).unwrap();
        assert_eq!(dir.mxl_lib, MxlLib::Dir(PathBuf::from("/opt/mxl/lib")));
        let off = Settings::from_sources(env(&[("MXL_LIB_PATH", "off")]), None).unwrap();
        assert_eq!(off.mxl_lib, MxlLib::Off);
        let f = file(&[("MXL_LIB_PATH", "/x")]);
        let from_file = Settings::from_sources(env(&[]), Some(&f)).unwrap();
        assert_eq!(from_file.mxl_lib, MxlLib::Dir(PathBuf::from("/x")));
    }

    #[test]
    fn web_root_from_env_and_file_empty_is_unset() {
        let s = Settings::from_sources(env(&[("WEB_ROOT", "/app/web")]), None).unwrap();
        assert_eq!(s.web_root, Some(PathBuf::from("/app/web")));
        let f = file(&[("WEB_ROOT", "/from/file")]);
        let s = Settings::from_sources(env(&[]), Some(&f)).unwrap();
        assert_eq!(s.web_root, Some(PathBuf::from("/from/file")));
        let s = Settings::from_sources(env(&[("WEB_ROOT", "")]), None).unwrap();
        assert_eq!(s.web_root, None);
    }

    #[test]
    fn preview_urls_are_checked() {
        let s = Settings::from_sources(
            env(&[
                ("PREVIEW_PUBLISH_URL", "rtsp://192.0.2.5:8554/"),
                ("PREVIEW_WHEP_URL", "http://192.0.2.5:8889"),
                ("MEDIAMTX_API_URL", "http://127.0.0.1:9997"),
                ("MEDIAMTX_BIN", "/usr/local/bin/mediamtx"),
            ]),
            None,
        )
        .unwrap();
        assert_eq!(
            s.preview_publish_url.as_deref(),
            Some("rtsp://192.0.2.5:8554")
        );
        assert_eq!(s.preview_whep_url.as_deref(), Some("http://192.0.2.5:8889"));
        assert_eq!(s.mediamtx_api_url.as_deref(), Some("http://127.0.0.1:9997"));
        assert_eq!(s.mediamtx_bin, "/usr/local/bin/mediamtx");
        let bad = |k: &str, v: &str| {
            Settings::from_sources(env(&[(k, v)]), None)
                .unwrap_err()
                .key
                == k
        };
        assert!(bad("PREVIEW_PUBLISH_URL", "http://192.0.2.5:8554"));
        assert!(bad("PREVIEW_PUBLISH_URL", "rtsp://user:pw@192.0.2.5:8554"));
        assert!(bad("PREVIEW_WHEP_URL", "rtsp://192.0.2.5"));
        assert!(bad("PREVIEW_WHEP_URL", "192.0.2.5:8889"));
        assert!(bad("MEDIAMTX_API_URL", "ftp://192.0.2.5"));
        // the file takes them, too; empty counts as unset
        let f = file(&[("PREVIEW_PUBLISH_URL", "rtsp://192.0.2.9:8554")]);
        let s = Settings::from_sources(env(&[("PREVIEW_WHEP_URL", "")]), Some(&f)).unwrap();
        assert_eq!(
            s.preview_publish_url.as_deref(),
            Some("rtsp://192.0.2.9:8554")
        );
        assert_eq!(s.preview_whep_url, None);
    }

    #[test]
    fn the_path_prefix_is_checked_and_trimmed() {
        let ok = |v: &str| {
            Settings::from_sources(env(&[("PREVIEW_PATH_PREFIX", v)]), None)
                .unwrap()
                .preview_path_prefix
        };
        assert_eq!(ok("stack/audio-recorder"), "stack/audio-recorder");
        assert_eq!(ok("/a.b/c_d/"), "a.b/c_d");
        for bad in ["A", "a b", "a//b", "a/../b", "//", "ä", "a?b"] {
            let e =
                Settings::from_sources(env(&[("PREVIEW_PATH_PREFIX", bad)]), None).expect_err(bad);
            assert_eq!(e.key, "PREVIEW_PATH_PREFIX", "{bad}");
        }
    }

    #[test]
    fn defaults() {
        let s = Settings::from_sources(env(&[]), None).unwrap();
        assert_eq!(s.state_dir, PathBuf::from("/config"));
        assert_eq!(s.library_dir, PathBuf::from("/data/library"));
        assert_eq!(s.export_dir(), PathBuf::from("/data/library/.export"));
        assert_eq!(s.web_port, 8210);
        assert_eq!(s.nmos_port, 3362);
        assert_eq!(s.mediamtx_rtsp_port, 8974);
        assert_eq!(s.mediamtx_whep_port, 8619);
        assert_eq!(s.mediamtx_ice_udp_port, 8219);
        assert_eq!(s.preview_path_prefix, "stack/audio-recorder");
        assert_eq!(s.preview_publish_url, None);
        assert_eq!(s.preview_whep_url, None);
        assert_eq!(s.mediamtx_api_url, None);
        assert_eq!(s.mediamtx_bin, "mediamtx");
        assert!(s.nmos_tags.is_empty());
        assert!(!s.nmos_dns_sd);
        assert_eq!(s.mxl_domain_scan_path, PathBuf::from("/Volumes/mxl"));
        assert_eq!(s.mxl_history_duration_ns, 200_000_000);
        assert_eq!(s.mxl_lib, MxlLib::Linker);
        assert!(!s.mxl_cleanup_on_exit);
        assert_eq!(s.shutdown_timeout_s, 10);
        assert_eq!(s.recorder_rt_priority, None);
        assert!(s.api_token.is_none());
        assert_eq!(s.widget_frame_ancestors, "'self'");
        assert_eq!(s.web_root, None);
    }

    #[test]
    fn env_beats_file_beats_default() {
        let f = file(&[("WEB_PORT", "9000"), ("SHUTDOWN_TIMEOUT_S", "20")]);
        let s = Settings::from_sources(env(&[("WEB_PORT", "9100")]), Some(&f)).unwrap();
        assert_eq!(s.web_port, 9100);
        assert_eq!(s.shutdown_timeout_s, 20);
        assert_eq!(s.state_dir, PathBuf::from("/config"));
    }

    #[test]
    fn empty_env_counts_as_unset() {
        let f = file(&[("WEB_PORT", "9000")]);
        let s = Settings::from_sources(env(&[("WEB_PORT", "")]), Some(&f)).unwrap();
        assert_eq!(s.web_port, 9000);
    }

    #[test]
    fn parses_all_types() {
        let s = Settings::from_sources(
            env(&[
                ("NMOS_PORT", "8080"),
                ("MEDIAMTX_WHEP_PORT", "8700"),
                ("PREVIEW_PATH_PREFIX", "x/y"),
                ("NMOS_DNS_SD", "TRUE"),
                ("MXL_CLEANUP_ON_EXIT", "1"),
                ("RECORDER_RT_PRIORITY", "49"),
                ("NMOS_TAGS", r#"{"a":["b"]}"#),
                ("API_TOKEN", "s3cret-s3cret-s3cret"),
            ]),
            None,
        )
        .unwrap();
        assert_eq!(s.nmos_port, 8080);
        assert_eq!(s.mediamtx_whep_port, 8700);
        assert_eq!(s.preview_path_prefix, "x/y");
        assert!(s.nmos_dns_sd && s.mxl_cleanup_on_exit);
        assert_eq!(s.recorder_rt_priority, Some(49));
        assert_eq!(s.nmos_tags.len(), 1);
        assert_eq!(
            s.api_token.as_ref().unwrap().expose(),
            "s3cret-s3cret-s3cret"
        );
    }

    #[test]
    fn rt_priority_off_and_bounds() {
        let ok = |v| Settings::from_sources(env(&[("RECORDER_RT_PRIORITY", v)]), None);
        assert_eq!(ok("off").unwrap().recorder_rt_priority, None);
        assert_eq!(ok("1").unwrap().recorder_rt_priority, Some(1));
        assert!(ok("0").is_err());
        assert!(ok("50").is_err());
        assert!(ok("high").is_err());
    }

    #[test]
    fn invalid_values_are_rejected_with_key() {
        for (k, v) in [
            ("WEB_PORT", "0"),
            ("WEB_PORT", "70000"),
            ("WEB_PORT", "abc"),
            ("MEDIAMTX_RTSP_PORT", "0"),
            ("MEDIAMTX_ICE_UDP_PORT", "x"),
            ("NMOS_DNS_SD", "maybe"),
            ("MXL_HISTORY_DURATION_NS", "-1"),
            ("SHUTDOWN_TIMEOUT_S", "0"),
            ("NMOS_TAGS", "[1]"),
            ("NMOS_TAGS", r#"{"a":"b"}"#),
            ("NMOS_TAGS", "{"),
            ("STATE_DIR", " /x"),
        ] {
            let e = Settings::from_sources(env(&[(k, v)]), None).unwrap_err();
            assert_eq!(e.key, k, "{k}={v}");
            assert!(e.to_string().contains(k));
        }
    }

    #[test]
    fn invalid_file_value_is_rejected() {
        let f = file(&[("NMOS_PORT", "x")]);
        assert!(Settings::from_sources(env(&[]), Some(&f)).is_err());
    }

    #[test]
    fn unknown_file_key_is_rejected() {
        let f = file(&[("NOPE", "1")]);
        let e = Settings::from_sources(env(&[]), Some(&f)).unwrap_err();
        assert_eq!(e.key, "NOPE");
    }

    #[test]
    fn api_token_never_in_debug_or_display() {
        let s = Settings::from_sources(env(&[("API_TOKEN", "topsecret-topsecret")]), None).unwrap();
        assert!(!format!("{s:?}").contains("topsecret"));
        assert!(!format!("{}", s.api_token.as_ref().unwrap()).contains("topsecret"));
    }

    #[test]
    fn api_token_format_is_checked_and_not_echoed() {
        for bad in [
            "qx-7",
            "has space in it, long enough",
            "ümlaut-ümlaut-ümlaut",
        ] {
            let e = Settings::from_sources(env(&[("API_TOKEN", bad)]), None).unwrap_err();
            assert_eq!(e.key, "API_TOKEN");
            assert!(!format!("{e}").contains(bad), "{e}");
            assert_eq!(crate::AppError::from(e).exit_code(), 78);
        }
        let long = "a".repeat(129);
        assert!(Settings::from_sources(env(&[("API_TOKEN", &long)]), None).is_err());
        let ok = "a".repeat(16);
        assert!(Settings::from_sources(env(&[("API_TOKEN", &ok)]), None).is_ok());
        // Empty counts as not set (open API).
        assert!(Settings::from_sources(env(&[("API_TOKEN", "")]), None)
            .unwrap()
            .api_token
            .is_none());
    }

    #[test]
    fn config_error_maps_to_exit_78() {
        let e = Settings::from_sources(env(&[("WEB_PORT", "x")]), None).unwrap_err();
        assert_eq!(crate::AppError::from(e).exit_code(), 78);
    }

    #[test]
    fn json_file_roundtrip() {
        let dir = std::env::temp_dir().join(format!("arec-cfg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("c.json");
        std::fs::write(
            &p,
            r#"{"WEB_PORT": 9001, "NMOS_DNS_SD": true, "NMOS_TAGS": {"x":["y"]}, "NMOS_LABEL": null}"#,
        )
        .unwrap();
        let m = read_file(&p).unwrap();
        let s = Settings::from_sources(env(&[]), Some(&m)).unwrap();
        assert_eq!(s.web_port, 9001);
        assert!(s.nmos_dns_sd);
        assert_eq!(s.nmos_tags.len(), 1);
        assert_eq!(s.nmos_label, None);
        std::fs::write(&p, "[1]").unwrap();
        assert!(read_file(&p).is_err());
        assert!(read_file(&dir.join("missing.json")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
