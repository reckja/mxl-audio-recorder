use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use arec_core::config::Settings;
use arec_core::control::{self, Recorder};
use arec_core::http::{self, serve_router, AppState, Outcome};
use arec_core::nmos;
use arec_core::webui::{self, WebRoot};
use arec_core::{api, exit, AppError, VERSION};

const USAGE: &str = "Usage: arec [--config <file.json>] [--version] [--help]\n\
Settings are read from environment variables, then the optional JSON file, then defaults.\n";

fn main() {
    let code = match run() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("arec: {e}");
            e.exit_code()
        }
    };
    std::process::exit(code);
}

fn run() -> Result<i32, AppError> {
    let mut config_file: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--version" | "-V" => {
                println!("arec {VERSION}");
                return Ok(0);
            }
            "--help" | "-h" => {
                print!("{USAGE}");
                return Ok(0);
            }
            "--config" => match args.next() {
                Some(p) => config_file = Some(p.into()),
                None => return Err(usage_error("--config needs a path")),
            },
            other => return Err(usage_error(&format!("unknown argument '{other}'"))),
        }
    }

    let settings = Settings::load(config_file.as_deref())?;
    // Invalid NMOS values are a configuration error (exit 78) before anything is bound.
    nmos::node_settings(&settings)?;
    arec_core::state::check_state_dir(&settings.state_dir)
        .map_err(|m| arec_core::config::ConfigError::new("STATE_DIR", m))?;
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_max_level(tracing::Level::INFO)
        .init();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| AppError::Bind {
            addr: "runtime".into(),
            source: e,
        })?;
    let result = rt.block_on(async {
        let addr = format!("0.0.0.0:{}", settings.web_port);
        let listener = tokio::net::TcpListener::bind(&addr)
            .await
            .map_err(|source| AppError::Bind {
                addr: addr.clone(),
                source,
            })?;

        // The engine runs without libmxl too (it then says why nothing connects).
        let state = AppState::new();
        let (engine, mxl) = control::engine_from_settings(&settings);
        let recorder = Recorder::build(&settings, engine, mxl, state.clone())?;
        let nmos_node = recorder.node().clone();
        let nmos_addr: SocketAddr = ([0, 0, 0, 0], settings.nmos_port).into();
        let nmos_server = nmos_node.bind(nmos_addr).await?;
        // Saved connections come back through IS-05 restore; armed was given to the
        // engine when the recorder was built.
        nmos_node.restore().await;
        let nmos_task = tokio::spawn(nmos_server.run());
        nmos_node.node().start_registration();
        let retry_task = nmos::spawn_pending_retry(nmos_node.inputs().clone());
        recorder.start_background();
        // The built-in MediaMTX (without PREVIEW_PUBLISH_URL); taken ports exit with 75.
        recorder.start_mediamtx()?;
        let readiness = recorder.spawn_readiness();
        // The UI router has only a fallback, so it is merged last (probes and API win).
        let web_root = settings.web_root.as_deref().and_then(|dir| {
            let root = WebRoot::open(dir);
            if root.is_none() {
                eprintln!(
                    "arec: WEB_ROOT {} is missing or has no index.html; the web UI is not served",
                    dir.display()
                );
            }
            root
        });
        if let Some(r) = &web_root {
            eprintln!("arec: serving the web UI from {}", r.dir().display());
        }
        eprintln!(
            "arec: {}",
            arec_core::auth::startup_notice(settings.api_token.as_ref())
        );
        let app = http::router(state.clone())
            .merge(api::router(recorder.clone(), settings.api_token.clone()))
            .merge(webui::router(web_root));
        eprintln!(
            "arec {VERSION}: listening on {addr}, NMOS node {} on {nmos_addr}",
            nmos_node.node().node_id()
        );

        let timeout = Duration::from_secs(settings.shutdown_timeout_s);
        let (signal_tx, signal_rx) = tokio::sync::watch::channel(None::<i32>);
        tokio::spawn(async move {
            let _ = signal_tx.send(Some(wait_for_signal().await));
        });
        // The running take is closed first (files complete), then the NMOS node
        // withdraws its resources. Both run next to the HTTP drain, so together they
        // stay within SHUTDOWN_TIMEOUT_S.
        let nmos_shutdown = {
            let mut rx = signal_rx.clone();
            let node = nmos_node.clone();
            let recorder = recorder.clone();
            tokio::spawn(async move {
                let _ = rx.wait_for(|s| s.is_some()).await;
                let started = std::time::Instant::now();
                recorder.shutdown(timeout).await;
                node.shutdown(
                    timeout
                        .saturating_sub(started.elapsed())
                        .max(Duration::from_secs(1)),
                )
                .await;
                let _ = nmos_task.await;
            })
        };
        let mut code = exit::SIGTERM;
        let shutdown = async {
            let mut rx = signal_rx.clone();
            code = rx
                .wait_for(|s| s.is_some())
                .await
                .ok()
                .and_then(|s| *s)
                .unwrap_or(exit::SIGTERM);
            readiness.abort();
            retry_task.abort();
            state_not_ready(&state);
            // WebSocket clients are closed and changes refused from now on.
            recorder.begin_shutdown();
        };
        match serve_router(listener, app, shutdown, timeout).await {
            Ok(Outcome::Graceful) => {}
            Ok(Outcome::TimedOut) => {
                eprintln!("arec: shutdown timeout reached, dropping connections")
            }
            Err(e) => eprintln!("arec: server error: {e}"),
        }
        let _ = tokio::time::timeout(timeout, nmos_shutdown).await;
        Ok(code)
    });
    // A reader or writer thread that still runs on the blocking pool must not hold the
    // process up past the timeout.
    rt.shutdown_timeout(Duration::from_secs(1));
    result
}

fn state_not_ready(state: &AppState) {
    state.set_ready(false);
}

fn usage_error(msg: &str) -> AppError {
    AppError::Config(arec_core::config::ConfigError::new("arguments", msg))
}

async fn wait_for_signal() -> i32 {
    use tokio::signal::unix::{signal, SignalKind};
    let mut term = signal(SignalKind::terminate()).expect("install SIGTERM handler");
    let mut int = signal(SignalKind::interrupt()).expect("install SIGINT handler");
    tokio::select! {
        _ = term.recv() => exit::SIGTERM,
        _ = int.recv() => exit::SIGINT,
    }
}
