//! Talking to the control server of `gluetun`, and sending the requests through its proxy.
//!
//! While the VPN is switched on the requests go to the proxy of `gluetun`, whatever state it is in:
//! with no tunnel, `gluetun` shuts its firewall and the requests fail, they never leave from the
//! real address. They go out directly again only when the user switches the VPN off.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use rand::RngExt;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::qobuz::profile::Http;
use crate::qobuz::{Client, Reach};
use crate::storage::{Access, JsonFile};

const FILE_NAME: &str = "vpn.json";

/// The port of the proxy of `gluetun`, unless it is told otherwise.
const PROXY_PORT: u16 = 8888;

/// Where the control server of `gluetun` is, when nothing says otherwise: the name that Docker
/// gives the container in the same Compose project.
pub const DEFAULT_CONTROL_URL: &str = "http://gluetun:8000";

/// What is known of the `gluetun` of this installation.
#[derive(Debug, Clone)]
pub struct GluetunConfig {
    /// The control server (`GLUETUN_URL`).
    pub control: String,
    /// The proxy requests go through (`GLUETUN_PROXY`).
    pub proxy: String,
    /// The VPN is on from the start, until the user says otherwise: the operator named the
    /// `gluetun` to use.
    pub on_by_default: bool,
}

impl GluetunConfig {
    /// Builds the configuration from what the operator set. The proxy is, unless given, on the
    /// same host as the control server.
    #[must_use]
    pub fn new(control: Option<&str>, proxy: Option<&str>) -> Self {
        let on_by_default = control.is_some();
        let control = control
            .unwrap_or(DEFAULT_CONTROL_URL)
            .trim_end_matches('/')
            .to_owned();
        let proxy = proxy.map_or_else(|| proxy_beside(&control), |proxy| proxy.trim().to_owned());
        Self {
            control,
            proxy,
            on_by_default,
        }
    }
}

fn proxy_beside(control: &str) -> String {
    Url::parse(control)
        .ok()
        .and_then(|mut url| url.set_port(Some(PROXY_PORT)).ok().map(|()| url))
        .map_or_else(
            || format!("http://gluetun:{PROXY_PORT}"),
            |url| url.as_str().trim_end_matches('/').to_owned(),
        )
}

/// How long the application waits for `gluetun`.
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// For one question to the control server.
    pub question: Duration,
    /// Between two looks at a server that is starting or stopping.
    pub poll: Duration,
    /// For `gluetun` to stop, then to be back with an address.
    pub change: Duration,
    /// The unit of the pauses between two automatic changes of server: the pause before the n-th is
    /// `5 + 3 n` units, 60 at most, and up to 5 more by chance. A second.
    pub pause_unit: Duration,
    /// How many times the server is changed by itself before giving up.
    pub max_changes: u32,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            question: Duration::from_secs(3),
            poll: Duration::from_secs(1),
            change: Duration::from_secs(90),
            pause_unit: Duration::from_secs(1),
            max_changes: 100,
        }
    }
}

/// Why the VPN is not connected while it is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Failure {
    /// `gluetun` does not answer: it is not running, or this is not its address.
    Unreachable,
    /// `gluetun` runs, but its VPN is stopped.
    Stopped,
}

/// Where the connection is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Switched off: requests go out directly.
    Off,
    /// Switched on, waiting for `gluetun`.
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

/// What Qobuz answered to a test through the VPN.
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
    /// A `gluetun` answers at the address given. The VPN cannot be used without one.
    pub available: bool,
    /// The user switched the VPN on.
    pub enabled: bool,
    pub phase: Phase,
    pub failure: Option<Failure>,
    /// The server `gluetun` is connected to, by its host name.
    pub server: Option<String>,
    /// Where the requests appear to come from. Only while the VPN is on.
    pub exit: Option<Exit>,
    pub qobuz: Option<Test>,
    pub auto: Auto,
}

/// The server changed by itself until Qobuz accepts its address.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Auto {
    /// The user wants it (it is on unless they switched it off).
    pub enabled: bool,
    /// It is looking: a change is going on or waiting.
    pub searching: bool,
    /// How many times the server has been changed in this search.
    pub attempts: u32,
    pub max: u32,
    /// It changed the server `max` times and Qobuz still refuses: it stopped.
    pub gave_up: bool,
}

/// The VPN cannot be used: no `gluetun` answers.
#[derive(Debug, thiserror::Error)]
#[error("no gluetun answers at the address given")]
pub struct Unavailable;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tunnel {
    Running,
    Stopped,
    /// Starting, stopping, or something this version does not know.
    Moving,
}

#[derive(Debug, Default)]
struct Live {
    /// What the last look found; `None` when `gluetun` did not answer.
    tunnel: Option<Tunnel>,
    exit: Option<Exit>,
    server: Option<String>,
    qobuz: Option<(Verdict, Instant)>,
    /// A change of server is going on.
    changing: bool,
    /// The search for an address Qobuz accepts that is running, by its number.
    search: Option<u64>,
    attempts: u32,
    gave_up: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Saved {
    /// What the user chose; nothing until they did.
    enabled: Option<bool>,
    /// Whether the server is changed by itself until Qobuz accepts it; on until the user says not.
    auto_change: Option<bool>,
}

struct Inner {
    config: GluetunConfig,
    timing: Timing,
    file: JsonFile,
    saved: Mutex<Saved>,
    http: Http,
    client: Client,
    control: wreq::Client,
    live: Mutex<Live>,
    searches: AtomicU64,
}

impl std::fmt::Debug for Inner {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Inner").finish_non_exhaustive()
    }
}

/// The VPN of the application. Cloning is cheap: clones share the state.
#[derive(Debug, Clone)]
pub struct Vpn {
    inner: Arc<Inner>,
}

impl Vpn {
    /// # Panics
    ///
    /// Panics when the TLS backend cannot be initialised, which cannot be recovered from.
    #[must_use]
    pub fn new(client: Client, config_dir: &Path, config: GluetunConfig) -> Self {
        Self::with_timing(client, config_dir, config, Timing::default())
    }

    /// # Panics
    ///
    /// Panics when the TLS backend cannot be initialised, which cannot be recovered from.
    #[must_use]
    pub fn with_timing(
        client: Client,
        config_dir: &Path,
        config: GluetunConfig,
        timing: Timing,
    ) -> Self {
        let file = JsonFile::new(config_dir.join(FILE_NAME), Access::Normal);
        let saved = file.load().unwrap_or_default();
        // The control server is on the local network: no proxy, and no browser to imitate
        let control = wreq::Client::builder()
            .no_proxy()
            .timeout(timing.question)
            .build()
            .expect("the TLS backend failed to initialise");
        Self {
            inner: Arc::new(Inner {
                config,
                timing,
                file,
                saved: Mutex::new(saved),
                http: client.http(),
                client,
                control,
                live: Mutex::default(),
                searches: AtomicU64::new(0),
            }),
        }
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        self.inner
            .live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Whether the user switched the VPN on, or the operator did by naming a `gluetun`.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.inner
            .saved
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .enabled
            .unwrap_or(self.inner.config.on_by_default)
    }

    /// Whether the server is changed by itself until Qobuz accepts its address.
    #[must_use]
    pub fn auto_change(&self) -> bool {
        self.inner
            .saved
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .auto_change
            .unwrap_or(true)
    }

    /// Sets the route of the requests as the VPN is, on or off, as the application starts. With the
    /// VPN on, nothing goes out until `gluetun` is ready: that is what a kill switch is.
    pub fn start(&self) {
        self.apply_route();
        let vpn = self.clone();
        tokio::spawn(async move {
            vpn.refresh().await;
        });
        if self.enabled() {
            self.test_when_connected();
        }
    }

    fn apply_route(&self) {
        let proxy = self.enabled().then_some(self.inner.config.proxy.as_str());
        match Client::http_transport_via(proxy) {
            Ok(client) => self.inner.http.replace(client),
            Err(error) => tracing::error!(%error, "could not build the HTTP client of the VPN"),
        }
    }

    /// What is known now. Call [`Vpn::refresh`] first to know what `gluetun` says.
    #[must_use]
    pub fn status(&self) -> Status {
        let enabled = self.enabled();
        let live = self.live();
        let available = live.tunnel.is_some();

        let (phase, failure) = if !enabled {
            (Phase::Off, None)
        } else if live.changing {
            (Phase::Connecting, None)
        } else {
            match live.tunnel {
                None => (Phase::Failed, Some(Failure::Unreachable)),
                Some(Tunnel::Stopped) => (Phase::Failed, Some(Failure::Stopped)),
                Some(Tunnel::Running) if live.exit.is_some() => (Phase::Connected, None),
                // Starting, stopping, or running without an address yet
                Some(Tunnel::Running | Tunnel::Moving) => (Phase::Connecting, None),
            }
        };
        // With the VPN off the requests do not go through `gluetun`: what it shows is not theirs
        let shown = enabled.then_some(&*live);
        Status {
            available,
            enabled,
            phase,
            failure,
            server: shown.and_then(|live| live.server.clone()),
            exit: shown.and_then(|live| live.exit.clone()),
            qobuz: shown.and_then(|live| {
                live.qobuz.map(|(verdict, at)| Test {
                    verdict,
                    age_seconds: at.elapsed().as_secs(),
                })
            }),
            auto: Auto {
                enabled: self.auto_change(),
                searching: enabled && live.search.is_some(),
                attempts: live.attempts,
                max: self.inner.timing.max_changes,
                gave_up: live.gave_up,
            },
        }
    }

    /// Waits for the VPN to be connected, for `limit` at most, when it is on. With it off, there is
    /// nothing to wait for.
    pub async fn wait_until_ready(&self, limit: Duration) {
        if !self.enabled() {
            return;
        }
        let deadline = Instant::now() + limit;
        while Instant::now() < deadline {
            self.refresh().await;
            if self.status().phase == Phase::Connected {
                return;
            }
            tokio::time::sleep(self.inner.timing.poll).await;
        }
    }

    /// Asks `gluetun` what it is doing and where it is.
    pub async fn refresh(&self) {
        let tunnel = self.tunnel().await;
        let exit = match tunnel {
            Some(Tunnel::Running) => self.public_ip().await,
            _ => None,
        };
        let mut live = self.live();
        live.tunnel = tunnel;
        match exit {
            Some((exit, server)) => {
                live.exit = Some(exit);
                live.server = server;
            }
            None if tunnel != Some(Tunnel::Running) => {
                live.exit = None;
                live.server = None;
            }
            // Running, and the address was not given this time: what was known stays
            None => {}
        }
    }

    async fn tunnel(&self) -> Option<Tunnel> {
        let url = format!("{}/v1/vpn/status", self.inner.config.control);
        let answer: serde_json::Value = self
            .inner
            .control
            .get(url)
            .send()
            .await
            .ok()?
            .json()
            .await
            .ok()?;
        Some(
            match answer.get("status").and_then(serde_json::Value::as_str) {
                Some("running") => Tunnel::Running,
                Some("stopped") => Tunnel::Stopped,
                _ => Tunnel::Moving,
            },
        )
    }

    async fn public_ip(&self) -> Option<(Exit, Option<String>)> {
        let url = format!("{}/v1/publicip/ip", self.inner.config.control);
        let answer: serde_json::Value = self
            .inner
            .control
            .get(url)
            .send()
            .await
            .ok()?
            .json()
            .await
            .ok()?;
        exit_of(&answer)
    }

    /// Switches the VPN on or off for the requests, and remembers the choice.
    ///
    /// # Errors
    ///
    /// [`Unavailable`] when asked to switch it on with no `gluetun` to answer: every request
    /// would fail.
    pub async fn set_enabled(&self, enabled: bool) -> Result<Status, Unavailable> {
        if enabled {
            self.refresh().await;
            if self.live().tunnel.is_none() {
                return Err(Unavailable);
            }
        }
        {
            let mut saved = self
                .inner
                .saved
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            saved.enabled = Some(enabled);
            if let Err(error) = self.inner.file.save(&*saved) {
                tracing::warn!(%error, "the choice about the VPN could not be saved");
            }
        }
        self.apply_route();
        {
            let mut live = self.live();
            live.qobuz = None;
            // A new start: the search stops, and the count begins again
            live.search = None;
            live.attempts = 0;
            live.gave_up = false;
        }
        if enabled {
            self.test_when_connected();
        }
        self.refresh().await;
        Ok(self.status())
    }

    /// Chooses whether the server is changed by itself, until Qobuz accepts its address, when it does
    /// not. Turning it on looks again at the answer of Qobuz; turning it off stops a search.
    pub fn set_auto_change(&self, on: bool) -> Status {
        {
            let mut saved = self
                .inner
                .saved
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            saved.auto_change = Some(on);
            if let Err(error) = self.inner.file.save(&*saved) {
                tracing::warn!(%error, "the choice about the VPN could not be saved");
            }
        }
        let refused = {
            let mut live = self.live();
            live.search = None;
            live.attempts = 0;
            live.gave_up = false;
            matches!(
                live.qobuz,
                Some((Verdict::Blocked | Verdict::Unreachable, _))
            )
        };
        if on && refused {
            self.start_search();
        }
        self.status()
    }

    /// Asks `gluetun` for another server: it stops its VPN and starts it again, and picks the server
    /// again. The answer comes at once, saying it is connecting.
    ///
    /// # Errors
    ///
    /// [`Unavailable`] when no `gluetun` answers.
    pub async fn change(&self) -> Result<Status, Unavailable> {
        self.refresh().await;
        {
            let mut live = self.live();
            if live.tunnel.is_none() {
                return Err(Unavailable);
            }
            if live.changing {
                drop(live);
                return Ok(self.status());
            }
            live.changing = true;
            live.qobuz = None;
            // The user takes over: the search stops, and the count begins again
            live.search = None;
            live.attempts = 0;
            live.gave_up = false;
        }
        let vpn = self.clone();
        tokio::spawn(async move {
            vpn.restart().await;
            vpn.live().changing = false;
            vpn.refresh().await;
            vpn.test_when_connected();
        });
        Ok(self.status())
    }

    async fn restart(&self) {
        let deadline = Instant::now() + self.inner.timing.change;
        self.put_status("stopped").await;
        while Instant::now() < deadline && self.tunnel().await != Some(Tunnel::Stopped) {
            tokio::time::sleep(self.inner.timing.poll).await;
        }
        self.put_status("running").await;
        while Instant::now() < deadline {
            if self.tunnel().await == Some(Tunnel::Running) && self.public_ip().await.is_some() {
                return;
            }
            tokio::time::sleep(self.inner.timing.poll).await;
        }
        tracing::warn!("gluetun did not come back with an address in time");
    }

    async fn put_status(&self, status: &str) {
        let url = format!("{}/v1/vpn/status", self.inner.config.control);
        let result = self
            .inner
            .control
            .put(url)
            .json(&serde_json::json!({ "status": status }))
            .send()
            .await;
        if let Err(error) = result {
            tracing::warn!(%error, status, "gluetun did not take the order");
        }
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

    /// Asks Qobuz, and again if nothing comes back: a tunnel that has just come up may not carry
    /// traffic for a moment.
    async fn test_with_retries(&self) -> Verdict {
        let mut verdict = self.test_qobuz().await;
        for _ in 1..3 {
            if verdict != Verdict::Unreachable {
                break;
            }
            tokio::time::sleep(self.inner.timing.poll * 3).await;
            verdict = self.test_qobuz().await;
        }
        verdict
    }

    /// The first answer of Qobuz is worth having without anyone asking, once the VPN is up. When
    /// Qobuz does not accept the address, another is looked for, unless the user asked not to.
    fn test_when_connected(&self) {
        let vpn = self.clone();
        tokio::spawn(async move {
            let deadline = Instant::now() + vpn.inner.timing.change;
            while Instant::now() < deadline {
                vpn.refresh().await;
                if vpn.status().phase == Phase::Connected {
                    let verdict = vpn.test_with_retries().await;
                    vpn.after_test(verdict);
                    return;
                }
                if !vpn.enabled() {
                    return;
                }
                tokio::time::sleep(vpn.inner.timing.poll).await;
            }
        });
    }

    fn after_test(&self, verdict: Verdict) {
        if verdict == Verdict::Reachable {
            let mut live = self.live();
            live.attempts = 0;
            live.gave_up = false;
        } else {
            self.start_search();
        }
    }

    /// Starts looking for an address Qobuz accepts, if it is wanted and not already going on.
    fn start_search(&self) {
        if !self.enabled() || !self.auto_change() {
            return;
        }
        let id = self.inner.searches.fetch_add(1, Ordering::SeqCst) + 1;
        {
            let mut live = self.live();
            if live.search.is_some() || live.gave_up {
                return;
            }
            live.search = Some(id);
        }
        let vpn = self.clone();
        tokio::spawn(async move {
            vpn.search(id).await;
            let mut live = vpn.live();
            if live.search == Some(id) {
                live.search = None;
            }
        });
    }

    /// Whether the search `id` is still wanted: nothing took over, and the VPN and the search are on.
    fn wanted(&self, id: u64) -> bool {
        self.live().search == Some(id) && self.enabled() && self.auto_change()
    }

    /// The pause before the `attempt`-th change: longer each time, with some chance in it, so that
    /// a hundred changes are neither a burst nor a rhythm.
    fn pause_before(&self, attempt: u32) -> Duration {
        let units = pause_units(attempt) + u64::from(rand::rng().random::<u8>() % 6);
        self.inner.timing.pause_unit * u32::try_from(units).unwrap_or(65)
    }

    /// Sleeps `total`, by short steps, as long as the search `id` is wanted.
    async fn rest(&self, id: u64, total: Duration) -> bool {
        let step = Duration::from_millis(200).min(total.max(Duration::from_millis(1)));
        let deadline = Instant::now() + total;
        while Instant::now() < deadline {
            if !self.wanted(id) {
                return false;
            }
            tokio::time::sleep(step.min(deadline - Instant::now())).await;
        }
        self.wanted(id)
    }

    /// Changes the server again and again, with pauses, until Qobuz accepts the address, up to
    /// `max_changes` times.
    async fn search(&self, id: u64) {
        while self.wanted(id) {
            let attempt = {
                let mut live = self.live();
                if live.attempts >= self.inner.timing.max_changes {
                    live.gave_up = true;
                    tracing::warn!(
                        max = self.inner.timing.max_changes,
                        "no address Qobuz accepts was found: the search stops"
                    );
                    return;
                }
                live.attempts += 1;
                live.attempts
            };
            if !self.rest(id, self.pause_before(attempt)).await {
                return;
            }
            {
                let mut live = self.live();
                live.changing = true;
                live.qobuz = None;
            }
            self.restart().await;
            self.live().changing = false;
            self.refresh().await;
            if !self.wanted(id) {
                return;
            }
            let verdict = self.test_with_retries().await;
            tracing::info!(attempt, ?verdict, "tried another server");
            if verdict == Verdict::Reachable {
                let mut live = self.live();
                live.attempts = 0;
                live.gave_up = false;
                return;
            }
        }
    }
}

/// The pause before the `attempt`-th change, in units, before the part left to chance: 8, then 3
/// more each time, 60 at most.
fn pause_units(attempt: u32) -> u64 {
    u64::from((5 + 3 * attempt).min(60))
}

/// Reads the answer of the control server about the public address.
fn exit_of(answer: &serde_json::Value) -> Option<(Exit, Option<String>)> {
    let text = |name: &str| {
        answer
            .get(name)
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    let exit = Exit {
        ip: text("public_ip")?,
        country: text("country"),
        region: text("region"),
        city: text("city"),
        network: text("organization"),
    };
    Some((exit, text("hostname")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pauses_grow_then_stop_growing() {
        assert_eq!(pause_units(1), 8);
        assert_eq!(pause_units(2), 11);
        assert_eq!(pause_units(18), 59);
        assert_eq!(pause_units(19), 60);
        assert_eq!(pause_units(100), 60);
    }

    #[test]
    fn the_exit_is_read_from_the_control_server() {
        let (exit, server) = exit_of(&serde_json::json!({
            "public_ip": "203.0.113.9",
            "region": "Provence",
            "country": "France",
            "city": "Marseille",
            "hostname": "node-1.example.net",
            "organization": "AS64500 Example",
            "timezone": "Europe/Paris"
        }))
        .unwrap();

        assert_eq!(exit.ip, "203.0.113.9");
        assert_eq!(exit.country.as_deref(), Some("France"));
        assert_eq!(exit.city.as_deref(), Some("Marseille"));
        assert_eq!(exit.network.as_deref(), Some("AS64500 Example"));
        assert_eq!(server.as_deref(), Some("node-1.example.net"));
    }

    #[test]
    fn an_answer_without_an_address_is_no_exit() {
        assert!(exit_of(&serde_json::json!({ "city": "Marseille" })).is_none());
        assert!(exit_of(&serde_json::json!({ "public_ip": "" })).is_none());
    }

    #[test]
    fn the_proxy_is_beside_the_control_server_unless_given() {
        let beside = GluetunConfig::new(Some("http://vpn.lan:8000/"), None);
        assert_eq!(beside.control, "http://vpn.lan:8000");
        assert_eq!(beside.proxy, "http://vpn.lan:8888");
        assert!(beside.on_by_default);

        let given = GluetunConfig::new(Some("http://vpn.lan:8000"), Some("http://proxy.lan:3128"));
        assert_eq!(given.proxy, "http://proxy.lan:3128");
    }

    #[test]
    fn without_a_gluetun_named_the_vpn_is_off_by_default() {
        let config = GluetunConfig::new(None, None);

        assert_eq!(config.control, DEFAULT_CONTROL_URL);
        assert_eq!(config.proxy, "http://gluetun:8888");
        assert!(!config.on_by_default);
    }
}
