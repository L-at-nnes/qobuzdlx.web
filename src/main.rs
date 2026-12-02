use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use qobuzdlx::access::{AccessStore, Gate, Tokens};
use qobuzdlx::config::RuntimeConfig;
use qobuzdlx::download::{Manager, ManagerConfig, Tuning};
use qobuzdlx::extensions::{self, Extensions};
use qobuzdlx::qobuz::{Client, ClientConfig, Restored, Sessions};
use qobuzdlx::settings::SettingsStore;
use qobuzdlx::vpn::{Profiles, Vpn};
use qobuzdlx::web::{self, AppState, Shared};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// How long a connection to the CDN may stay silent before the transfer is given up.
const STALL_TIMEOUT: Duration = Duration::from_secs(60);

/// A few short retries allow for the network coming up just after the server.
const RESTORE_ATTEMPTS: u32 = 3;
const RESTORE_DELAY: Duration = Duration::from_secs(30);

fn restore_backoff(series: usize) -> Duration {
    const MINUTES: [u64; 4] = [10, 30, 120, 360];
    Duration::from_secs(MINUTES[series.min(MINUTES.len() - 1)] * 60)
}

#[tokio::main]
async fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some("--healthcheck") {
        return healthcheck();
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("qobuzdlx=info")),
        )
        .init();

    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!("{error:#}");
            ExitCode::FAILURE
        }
    }
}

/// What the container runtime runs to know whether the server is alive.
fn healthcheck() -> ExitCode {
    let bind = std::env::var("BIND").unwrap_or_else(|_| "127.0.0.1:8080".to_owned());
    match qobuzdlx::healthcheck::target(&bind) {
        Some(address) if qobuzdlx::healthcheck::is_alive(address) => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}

async fn run() -> anyhow::Result<()> {
    let config = RuntimeConfig::from_env()?;
    std::fs::create_dir_all(&config.config_dir)?;
    tracing::info!(version = VERSION, bind = %config.bind, "starting QobuzDLX");

    let http: qobuzdlx::qobuz::profile::Http = Client::http_transport()?.into();
    let client = Client::with_http(ClientConfig::default(), http.clone());
    let settings = SettingsStore::open(&config.config_dir, &config.default_downloads_dir);
    let access = AccessStore::open(&config.config_dir, config.access_password.as_deref())?;
    if !access.is_protected() {
        anyhow::ensure!(
            !config.requires_access_password(),
            "a network bind requires an interface password: set ACCESS_PASSWORD or explicitly set ALLOW_OPEN=1"
        );
        tracing::warn!(
            "no access password is set: anyone who can reach this server can use the linked \
             Qobuz account. Set one in the settings, or with ACCESS_PASSWORD"
        );
    }

    let loaded = extensions::load_dir(&config.extensions_dir);
    let extensions = Extensions::start(loaded.extensions, loaded.problems);

    let downloads = Manager::start(ManagerConfig {
        client: client.clone(),
        settings: settings.clone(),
        config_dir: config.config_dir.clone(),
        http,
        stall_timeout: STALL_TIMEOUT,
        tuning: Tuning::default(),
        extensions: extensions.clone(),
    });

    let profiles = Profiles::open(&config.config_dir);
    if let Some(path) = &config.wireguard_config {
        import_wireguard(&profiles, path);
    }
    let vpn = Vpn::new(profiles, client.clone());

    let state = AppState::new(Shared {
        version: VERSION,
        config_dir: config.config_dir.clone(),
        cookie_secure: config.cookie_secure,
        access,
        gate: Gate::default(),
        tokens: Tokens::open(&config.config_dir),
        sessions: Sessions::new(client.clone(), &config.config_dir),
        client,
        settings,
        downloads,
        extensions,
        vpn: vpn.clone(),
    });

    // With the VPN on, the session is opened once the tunnel is up: before, every request would
    // fail and the restoration would wait for its first retry
    let booting = state.clone();
    tokio::spawn(async move {
        if vpn.profiles().enabled() {
            vpn.connect().await;
        }
        restore_session(&booting);
    });

    let listener = TcpListener::bind(config.bind).await?;
    tracing::info!("listening on http://{}", listener.local_addr()?);
    axum::serve(listener, web::router(state.clone()))
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    tracing::info!("stopping");
    state.downloads.finish_shutdown().await;
    Ok(())
}

/// Reads the `WireGuard` configuration the operator mounted. The first time, it is used and the VPN
/// is switched on; later the user is in charge.
fn import_wireguard(profiles: &Profiles, path: &std::path::Path) {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "the WireGuard configuration could not be read");
            return;
        }
    };
    match profiles.import("WIREGUARD_CONFIG", &text) {
        Ok(true) => match profiles.set_enabled(true) {
            Ok(()) => tracing::info!("VPN: using the configuration of WIREGUARD_CONFIG"),
            Err(error) => tracing::warn!(%error, "the VPN could not be switched on"),
        },
        Ok(false) => {}
        Err(error) => tracing::warn!(%error, "the WireGuard configuration was not used"),
    }
}

/// Opens the saved Qobuz session again in the background, and forgets it if Qobuz refuses it later.
fn restore_session(state: &AppState) {
    let state = Arc::new(state.clone());

    let watcher = Arc::clone(&state);
    tokio::spawn(async move { watcher.sessions.forget_when_refused().await });

    tokio::spawn(async move {
        let mut series = 0_usize;
        loop {
            match state
                .sessions
                .restore(RESTORE_ATTEMPTS, RESTORE_DELAY)
                .await
            {
                Restored::Unreachable => {
                    let pause = restore_backoff(series);
                    series = series.saturating_add(1);
                    tracing::warn!(
                        "Qobuz could not be reached: the saved session is kept and tried again in {} minutes",
                        pause.as_secs() / 60
                    );
                    tokio::time::sleep(pause).await;
                }
                Restored::Nothing | Restored::Resumed | Restored::Refused => return,
            }
        }
    });
}

/// Waits for `Ctrl+C`, or for `SIGTERM` (what `docker stop` sends).
async fn shutdown_signal() {
    let interrupt = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut stream) = signal(SignalKind::terminate()) {
            stream.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = interrupt => {},
        () = terminate => {},
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_restoration_backoff_grows_to_six_hours() {
        let delays = [10, 30, 120, 360, 360];
        for (series, minutes) in delays.into_iter().enumerate() {
            assert_eq!(restore_backoff(series), Duration::from_secs(minutes * 60));
        }
    }
}
