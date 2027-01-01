use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use arec_core::config::Settings;
use arec_core::http::{serve, AppState, Outcome};
use arec_core::inputs::AllowAll;
use arec_core::nmos::{self, Deps, InputNode, NoEngine};
use arec_core::{exit, AppError, VERSION};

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
    rt.block_on(async move {
        let addr = format!("0.0.0.0:{}", settings.web_port);
        let listener = tokio::net::TcpListener::bind(&addr)
            .await
            .map_err(|source| AppError::Bind {
                addr: addr.clone(),
                source,
            })?;

        // The engine (milestone 1) replaces `NoEngine` and `AllowAll` when it is wired in.
        let nmos_node = InputNode::build(
            &settings,
            Deps {
                attach: Arc::new(NoEngine),
                policy: Arc::new(AllowAll),
                labels: None,
            },
        )?;
        let nmos_addr: SocketAddr = ([0, 0, 0, 0], settings.nmos_port).into();
        let nmos_server = nmos_node.bind(nmos_addr).await?;
        nmos_node.restore().await;
        let nmos_task = tokio::spawn(nmos_server.run());
        nmos_node.node().start_registration();
        let retry_task = nmos::spawn_pending_retry(nmos_node.inputs().clone());

        let state = AppState::new();
        let readiness = nmos::spawn_readiness(nmos_node.clone(), state.clone());
        eprintln!(
            "arec {VERSION}: listening on {addr}, NMOS node {} on {nmos_addr}",
            nmos_node.node().node_id()
        );

        let timeout = Duration::from_secs(settings.shutdown_timeout_s);
        let (signal_tx, signal_rx) = tokio::sync::watch::channel(None::<i32>);
        tokio::spawn(async move {
            let _ = signal_tx.send(Some(wait_for_signal().await));
        });
        // The NMOS deregistration runs next to the HTTP drain, so both together stay
        // within SHUTDOWN_TIMEOUT_S.
        let nmos_shutdown = {
            let mut rx = signal_rx.clone();
            let node = nmos_node.clone();
            tokio::spawn(async move {
                let _ = rx.wait_for(|s| s.is_some()).await;
                node.shutdown(timeout).await;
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
        };
        match serve(listener, state.clone(), shutdown, timeout).await {
            Ok(Outcome::Graceful) => {}
            Ok(Outcome::TimedOut) => {
                eprintln!("arec: shutdown timeout reached, dropping connections")
            }
            Err(e) => eprintln!("arec: server error: {e}"),
        }
        let _ = tokio::time::timeout(timeout, nmos_shutdown).await;
        Ok(code)
    })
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
