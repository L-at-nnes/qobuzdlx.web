//! Running the tunnel: connecting, disconnecting, changing server, and what is known about it.
//!
//! While the VPN is on, every request goes to a SOCKS5 proxy that listens on this machine only and
//! answers nothing unless the tunnel has shaken hands. A tunnel that is down therefore fails the
//! requests: they never leave from the real address.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::task::JoinHandle;
use wgproxyrs::config::resolve_mtu;
use wgproxyrs::proxy::{ProxyCtx, run_socks5_listener};
use wgproxyrs::stack::{EngineConfig, EngineHandle, PeerTunnel, spawn_engine};
use wgproxyrs::tunnel::{Transport, UdpTransport, WgTunnel};

use super::profiles::{ProfileError, Profiles, Selected};
use crate::qobuz::profile::Http;
use crate::qobuz::{Client, Reach};

/// How long the server is given to answer the first handshake.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(10);
/// Where the address of the exit is read, through the tunnel. It sees the address of the VPN
/// server, and nothing else of this machine.
const EXIT_LOOKUP: &str = "https://ipinfo.io/json";

/// Why the VPN is not connected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Failure {
    /// The VPN is on but no server was given.
    NoServer,
    /// The address of the server could not be found.
    Resolve,
    /// The tunnel could not be started on this machine.
    Start,
    /// The server did not answer: it is down, the keys are wrong, or UDP is filtered.
    Handshake,
}

/// Where the connection is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Switched off: requests go out directly.
    Off,
    /// Switched on, waiting for the server.
    Connecting,
    Connected,
    /// Switched on and not connected. Requests fail until it is.
    Failed,
}

/// Where this machine appears to be on the Internet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Exit {
    pub ip: String,
    pub country: Option<String>,
    pub region: Option<String>,
    pub city: Option<String>,
    /// The network that owns the address.
    pub network: Option<String>,
}

/// What Qobuz answered to a test through the tunnel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// Qobuz answers.
    Reachable,
    /// Qobuz turned the request away because of the address.
    Blocked,
    /// Nothing came back.
    Unreachable,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Test {
    pub verdict: Verdict,
    /// Seconds since the test.
    pub age_seconds: u64,
}

/// Everything the interface shows.
#[derive(Debug, Clone, Serialize)]
pub struct Status {
    /// The user switched the VPN on.
    pub enabled: bool,
    pub phase: Phase,
    pub failure: Option<Failure>,
    pub server: Option<ServerInfo>,
    /// Where requests appear to come from. Kept after a disconnection: it is the last known one.
    pub exit: Option<Exit>,
    pub handshake_age_seconds: Option<u64>,
    pub connected_seconds: Option<u64>,
    pub qobuz: Option<Test>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ServerInfo {
    pub id: String,
    pub name: String,
    pub endpoint: String,
}

struct Running {
    engine: EngineHandle,
    listener: JoinHandle<()>,
    server: ServerInfo,
    started: Instant,
    /// When the first handshake worked.
    connected: Option<Instant>,
}

impl Running {
    fn stop(self) {
        self.listener.abort();
        self.engine.stop();
    }
}

#[derive(Default)]
struct Live {
    /// A connection is being made: the answer to a click comes before it is done.
    connecting: bool,
    running: Option<Running>,
    failure: Option<Failure>,
    exit: Option<Exit>,
    qobuz: Option<(Verdict, Instant)>,
}

struct Inner {
    profiles: Profiles,
    http: Http,
    client: Client,
    live: Mutex<Live>,
    /// One connection change at a time.
    changing: tokio::sync::Mutex<()>,
    /// Counts the connections asked for, so that one that is no longer wanted gives up.
    generation: AtomicU64,
    handshake_timeout: Duration,
    lookup_timeout: Duration,
}

/// The VPN of the application. Cloning is cheap: clones share the tunnel.
#[derive(Clone)]
pub struct Vpn {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for Vpn {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Vpn").finish_non_exhaustive()
    }
}

impl Vpn {
    /// `http` is the client everything shares: it is replaced when the VPN goes on or off.
    #[must_use]
    pub fn new(profiles: Profiles, client: Client) -> Self {
        Self::with_timeouts(profiles, client, HANDSHAKE_TIMEOUT, LOOKUP_TIMEOUT)
    }

    #[must_use]
    pub fn with_timeouts(
        profiles: Profiles,
        client: Client,
        handshake_timeout: Duration,
        lookup_timeout: Duration,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                profiles,
                http: client.http(),
                client,
                live: Mutex::default(),
                changing: tokio::sync::Mutex::new(()),
                generation: AtomicU64::new(0),
                handshake_timeout,
                lookup_timeout,
            }),
        }
    }

    #[must_use]
    pub fn profiles(&self) -> &Profiles {
        &self.inner.profiles
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        self.inner
            .live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Connects when the user left the VPN on, as the application starts. It does not wait: the
    /// requests fail until the tunnel is up, which is what a VPN is for.
    pub fn start(&self) {
        if self.inner.profiles.enabled() {
            let vpn = self.clone();
            tokio::spawn(async move {
                vpn.connect().await;
            });
        }
    }

    /// What is known now.
    #[must_use]
    pub fn status(&self) -> Status {
        let enabled = self.inner.profiles.enabled();
        let live = self.live();
        let (mut phase, server, handshake_age, connected) = match &live.running {
            None if enabled && self.inner.changing.try_lock().is_err() => {
                (Phase::Connecting, None, None, None)
            }
            None if enabled => (Phase::Failed, None, None, None),
            None => (Phase::Off, None, None, None),
            Some(running) => {
                let tunnel = running.engine.status();
                let phase = if tunnel.up {
                    Phase::Connected
                } else if running.connected.is_none() && live.failure.is_none() {
                    Phase::Connecting
                } else {
                    Phase::Failed
                };
                (
                    phase,
                    Some(running.server.clone()),
                    tunnel.handshake_age.map(|age| age.as_secs()),
                    running.connected.map(|at| at.elapsed().as_secs()),
                )
            }
        };
        if enabled && live.connecting {
            phase = Phase::Connecting;
        }
        Status {
            enabled,
            phase,
            failure: live.failure,
            server,
            exit: live.exit.clone(),
            handshake_age_seconds: handshake_age,
            connected_seconds: connected,
            qobuz: live.qobuz.map(|(verdict, at)| Test {
                verdict,
                age_seconds: at.elapsed().as_secs(),
            }),
        }
    }

    /// Switches the VPN on and starts connecting to the server in use. The answer comes at once,
    /// saying it is connecting; [`Vpn::settled`] waits for the outcome.
    pub fn enable(&self) -> Result<Status, ProfileError> {
        self.inner.profiles.set_enabled(true)?;
        self.reconnect();
        Ok(self.status())
    }

    /// Starts connecting in the background, to the server in use.
    pub fn reconnect(&self) {
        self.live().connecting = true;
        let vpn = self.clone();
        tokio::spawn(async move {
            vpn.connect().await;
        });
    }

    /// Waits until no connection is being made, and says where things stand.
    pub async fn settled(&self) -> Status {
        loop {
            let busy = self.live().connecting || self.inner.changing.try_lock().is_err();
            if !busy {
                return self.status();
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Switches the VPN off: requests go out directly again.
    pub async fn disable(&self) -> Result<Status, ProfileError> {
        // A connection that is being made gives up, and does not hold the lock for long
        self.inner.generation.fetch_add(1, Ordering::SeqCst);
        let _changing = self.inner.changing.lock().await;
        self.live().connecting = false;
        self.inner.profiles.set_enabled(false)?;
        if let Some(running) = self.live().running.take() {
            running.stop();
        }
        self.go_direct();
        {
            let mut live = self.live();
            live.failure = None;
            live.qobuz = None;
        }
        Ok(self.status())
    }

    /// Disconnects and connects again, to the next server of the list when there is one. The last
    /// exit stays shown until the new one is known.
    pub fn change(&self) -> Result<Status, ProfileError> {
        self.inner.profiles.advance()?;
        self.inner.profiles.set_enabled(true)?;
        self.reconnect();
        Ok(self.status())
    }

    /// Uses another server of the list, connecting to it when the VPN is on.
    pub fn choose(&self, id: &str) -> Result<Status, ProfileError> {
        self.inner.profiles.select(id)?;
        if self.inner.profiles.enabled() {
            self.reconnect();
        }
        Ok(self.status())
    }

    /// Asks Qobuz through the current route, and keeps the answer.
    pub async fn test_qobuz(&self) -> Verdict {
        let verdict = match self.inner.client.reach().await {
            Reach::Answered => Verdict::Reachable,
            Reach::Blocked => Verdict::Blocked,
            Reach::Unreachable => Verdict::Unreachable,
        };
        self.live().qobuz = Some((verdict, Instant::now()));
        verdict
    }

    fn go_direct(&self) {
        match Client::http_transport() {
            Ok(client) => self.inner.http.replace(client),
            Err(error) => tracing::error!(%error, "could not build the direct HTTP client"),
        }
    }

    /// Starts the tunnel and waits for the handshake. Never returns an error: the outcome is in
    /// [`Vpn::status`].
    pub async fn connect(&self) {
        let generation = self.inner.generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.live().connecting = true;
        let _changing = self.inner.changing.lock().await;
        if self.superseded(generation) {
            return;
        }
        self.connect_to_selected(generation).await;
        if !self.superseded(generation) {
            self.live().connecting = false;
        }
    }

    fn superseded(&self, generation: u64) -> bool {
        self.inner.generation.load(Ordering::SeqCst) != generation
    }

    async fn connect_to_selected(&self, generation: u64) {
        if let Some(running) = self.live().running.take() {
            running.stop();
        }
        {
            let mut live = self.live();
            live.failure = None;
            live.qobuz = None;
        }

        let Some(selected) = self.inner.profiles.selected() else {
            self.fail(Failure::NoServer);
            return;
        };
        match self.start_tunnel(&selected).await {
            Ok(running) => {
                let engine = running.engine.clone();
                self.live().running = Some(running);
                self.await_handshake(&engine, generation).await;
            }
            Err(failure) => self.fail(failure),
        }
    }

    fn fail(&self, failure: Failure) {
        tracing::warn!(?failure, "the VPN is not connected");
        // Nothing may go out directly while the VPN is on, whatever happened
        if self.live().running.is_none() {
            self.shut_the_door();
        }
        self.live().failure = Some(failure);
    }

    /// Sends the requests to a proxy that does not exist: they fail, which is what is wanted when
    /// the VPN is on and there is no tunnel.
    fn shut_the_door(&self) {
        if let Ok(client) = Client::http_transport_via(Some("socks5h://127.0.0.1:1")) {
            self.inner.http.replace(client);
        }
    }

    async fn start_tunnel(&self, selected: &Selected) -> Result<Running, Failure> {
        let config = &selected.config.0;
        let peer = config.peers.first().ok_or(Failure::NoServer)?;

        let endpoint = tokio::net::lookup_host(peer.endpoint.as_str())
            .await
            .ok()
            .and_then(|mut found| found.next())
            .ok_or(Failure::Resolve)?;
        let bind = SocketAddr::new(
            match endpoint {
                SocketAddr::V4(_) => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
                SocketAddr::V6(_) => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
            },
            config.interface.listen_port.unwrap_or(0),
        );
        let transport = UdpTransport::new(bind, endpoint).map_err(|error| {
            tracing::warn!(%error, "could not open the UDP socket of the tunnel");
            Failure::Start
        })?;

        let tunnel = WgTunnel::new(
            config.interface.private_key,
            peer.public_key,
            peer.preshared_key,
            peer.persistent_keepalive,
            Box::new(transport) as Box<dyn Transport>,
        );
        let (engine, _thread) = spawn_engine(
            vec![PeerTunnel {
                tunnel,
                allowed_ips: peer.allowed_ips.clone(),
                endpoint: peer.endpoint.clone(),
            }],
            EngineConfig {
                addresses: config.interface.addresses.clone(),
                dns_servers: config.interface.dns.clone(),
                mtu: usize::from(resolve_mtu(None, config.interface.mtu)),
            },
        );

        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|error| {
                tracing::warn!(%error, "could not open the local proxy of the tunnel");
                engine.stop();
                Failure::Start
            })?;
        let port = listener.local_addr().map_err(|_| Failure::Start)?.port();
        let context = ProxyCtx::new(engine.clone());
        let task = tokio::spawn(async move {
            let _ = run_socks5_listener(listener, context).await;
        });

        let client = Client::http_transport_via(Some(&format!("socks5h://127.0.0.1:{port}")))
            .map_err(|error| {
                tracing::warn!(%error, "could not build the HTTP client of the tunnel");
                task.abort();
                engine.stop();
                Failure::Start
            })?;
        // From here on, nothing goes out but through the tunnel
        self.inner.http.replace(client);

        Ok(Running {
            engine,
            listener: task,
            server: ServerInfo {
                id: selected.id.clone(),
                name: selected.name.clone(),
                endpoint: peer.endpoint.clone(),
            },
            started: Instant::now(),
            connected: None,
        })
    }

    async fn await_handshake(&self, engine: &EngineHandle, generation: u64) {
        let deadline = Instant::now() + self.inner.handshake_timeout;
        while !engine.is_up() {
            if self.superseded(generation) {
                return;
            }
            if Instant::now() >= deadline {
                self.live().failure = Some(Failure::Handshake);
                tracing::warn!("the VPN server did not answer");
                return;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        if let Some(running) = self.live().running.as_mut() {
            running.connected = Some(Instant::now());
        }
        tracing::info!("the VPN is connected");

        let exit = self.look_up_exit().await;
        if self.superseded(generation) {
            return;
        }
        if let Some(exit) = exit {
            self.live().exit = Some(exit);
        }
        // The first answer of Qobuz is worth having without anyone asking
        let vpn = self.clone();
        tokio::spawn(async move {
            vpn.test_qobuz().await;
        });
    }

    async fn look_up_exit(&self) -> Option<Exit> {
        let limit = self.inner.lookup_timeout;
        let response = tokio::time::timeout(limit, self.inner.http.get(EXIT_LOOKUP).send())
            .await
            .ok()?
            .ok()?;
        let body = tokio::time::timeout(limit, response.text())
            .await
            .ok()?
            .ok()?;
        exit_of(&body)
    }

    /// How long the tunnel has been started, for the log of the interface.
    #[must_use]
    pub fn uptime(&self) -> Option<Duration> {
        self.live()
            .running
            .as_ref()
            .map(|running| running.started.elapsed())
    }
}

/// Reads the answer of the lookup. Only the fields that tell where the address is.
fn exit_of(body: &str) -> Option<Exit> {
    let json: serde_json::Value = serde_json::from_str(body).ok()?;
    let text = |name: &str| {
        json.get(name)
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    Some(Exit {
        ip: text("ip")?,
        country: text("country"),
        region: text("region"),
        city: text("city"),
        network: text("org"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_exit_is_read_from_the_lookup() {
        let exit = exit_of(
            r#"{"ip":"203.0.113.9","city":"Zurich","region":"Zurich","country":"CH","org":"AS1 Example","readme":"x"}"#,
        )
        .unwrap();

        assert_eq!(exit.ip, "203.0.113.9");
        assert_eq!(exit.country.as_deref(), Some("CH"));
        assert_eq!(exit.city.as_deref(), Some("Zurich"));
        assert_eq!(exit.network.as_deref(), Some("AS1 Example"));
    }

    #[test]
    fn an_answer_without_an_address_is_no_exit() {
        assert_eq!(exit_of(r#"{"city":"Zurich"}"#), None);
        assert_eq!(exit_of("<html>"), None);
        assert_eq!(exit_of(r#"{"ip":""}"#), None);
    }
}
