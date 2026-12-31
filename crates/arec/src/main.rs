use std::path::PathBuf;
use std::time::Duration;

use arec_core::config::Settings;
use arec_core::http::{serve, AppState, Outcome};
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
        let state = AppState::new();
        state.set_ready(true);
        eprintln!("arec {VERSION}: listening on {addr}");

        let (signal_tx, signal_rx) = tokio::sync::oneshot::channel::<i32>();
        tokio::spawn(async move {
            let _ = signal_tx.send(wait_for_signal().await);
        });
        let mut code = exit::SIGTERM;
        let shutdown = async {
            code = signal_rx.await.unwrap_or(exit::SIGTERM);
            state_not_ready(&state);
        };
        let timeout = Duration::from_secs(settings.shutdown_timeout_s);
        match serve(listener, state.clone(), shutdown, timeout).await {
            Ok(Outcome::Graceful) => {}
            Ok(Outcome::TimedOut) => {
                eprintln!("arec: shutdown timeout reached, dropping connections")
            }
            Err(e) => eprintln!("arec: server error: {e}"),
        }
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
