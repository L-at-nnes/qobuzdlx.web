//! The `WireGuard` configurations the user gave, kept in `vpn.json`.
//!
//! A configuration holds a private key. It is read from the file by the tunnel and nowhere else:
//! what goes to the interface is a [`Summary`], which has no key, and `Debug` never prints one.

use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use rand::RngExt;
use serde::{Deserialize, Serialize};
use wgproxyrs::config::{Config, ConfigError};

use crate::storage::{Access, JsonFile};

const FILE_NAME: &str = "vpn.json";

/// More than a handful of servers is a list nobody scrolls, and bounds what a request can store.
pub const MAX_PROFILES: usize = 20;
/// A real configuration is under a kilobyte; this is room for comments.
const MAX_CONFIG_LEN: usize = 16 * 1024;
const MAX_NAME_LEN: usize = 60;

#[derive(Debug, thiserror::Error)]
pub enum ProfileError {
    #[error("the configuration is empty")]
    Empty,
    #[error("the configuration is longer than {MAX_CONFIG_LEN} characters")]
    TooLong,
    #[error("this is not a usable WireGuard configuration: {0}")]
    Invalid(String),
    #[error("the configuration has no [Peer] with an Endpoint")]
    NoEndpoint,
    #[error("no more than {MAX_PROFILES} servers")]
    TooMany,
    #[error("no such server")]
    Unknown,
    #[error("the server could not be saved: {0}")]
    Storage(#[from] io::Error),
}

/// One stored configuration.
#[derive(Clone, Serialize, Deserialize)]
struct Stored {
    id: String,
    name: String,
    /// The configuration as the user gave it, `wg-quick` format.
    config: String,
}

impl std::fmt::Debug for Stored {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Stored")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("config", &"<hidden>")
            .finish()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct State {
    enabled: bool,
    active: Option<String>,
    profiles: Vec<Stored>,
}

/// What the interface may know about a configuration: nothing that opens the tunnel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Summary {
    pub id: String,
    pub name: String,
    /// The server, as written in the configuration (`host:port`).
    pub endpoint: String,
    /// The address this machine takes inside the tunnel.
    pub address: String,
}

/// The configurations, whether the VPN is switched on, and which one it uses.
#[derive(Debug, Clone)]
pub struct Profiles {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    file: JsonFile,
    state: Mutex<State>,
}

/// The parsed configuration and the server it was stored under.
#[derive(Debug, Clone)]
pub struct Selected {
    pub id: String,
    pub name: String,
    pub config: ParsedConfig,
}

/// A configuration that parsed; wraps the library's type to keep it out of this crate's API.
#[derive(Debug, Clone)]
pub struct ParsedConfig(pub Config);

impl Profiles {
    /// Opens the store. A missing or unreadable file means no server and a VPN switched off.
    #[must_use]
    pub fn open(config_dir: &Path) -> Self {
        let file = JsonFile::new(config_dir.join(FILE_NAME), Access::OwnerOnly);
        let state = file.load().unwrap_or_default();
        Self {
            inner: Arc::new(Inner {
                file,
                state: Mutex::new(state),
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.inner
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Changes the state and saves it; the state only changes when the save worked.
    fn update<R>(
        &self,
        change: impl FnOnce(&mut State) -> Result<R, ProfileError>,
    ) -> Result<R, ProfileError> {
        let mut guard = self.lock();
        let mut updated = guard.clone();
        let result = change(&mut updated)?;
        self.inner.file.save(&updated)?;
        *guard = updated;
        Ok(result)
    }

    #[must_use]
    pub fn enabled(&self) -> bool {
        self.lock().enabled
    }

    /// The servers, without their keys.
    #[must_use]
    pub fn list(&self) -> Vec<Summary> {
        self.lock().profiles.iter().filter_map(summary).collect()
    }

    /// The id of the server in use, when there is one.
    #[must_use]
    pub fn active_id(&self) -> Option<String> {
        let state = self.lock();
        active(&state).map(|stored| stored.id.clone())
    }

    /// The server in use, parsed, ready for the tunnel.
    #[must_use]
    pub fn selected(&self) -> Option<Selected> {
        let state = self.lock();
        let stored = active(&state)?;
        let config = Config::parse(&stored.config).ok()?;
        Some(Selected {
            id: stored.id.clone(),
            name: stored.name.clone(),
            config: ParsedConfig(config),
        })
    }

    /// Adds a configuration. The first one becomes the one in use.
    pub fn add(&self, name: Option<&str>, text: &str) -> Result<Summary, ProfileError> {
        let text = text.trim();
        let parsed = check(text)?;
        let endpoint = parsed.peers[0].endpoint.clone();
        let name = name
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map_or_else(
                || host_of(&endpoint),
                |name| name.chars().take(MAX_NAME_LEN).collect(),
            );
        let id = format!("{:012x}", rand::rng().random::<u64>() & 0xffff_ffff_ffff);

        self.update(|state| {
            if state.profiles.len() >= MAX_PROFILES {
                return Err(ProfileError::TooMany);
            }
            let stored = Stored {
                id,
                name,
                config: text.to_owned(),
            };
            let summary = summary(&stored).ok_or(ProfileError::NoEndpoint)?;
            if state.active.is_none() {
                state.active = Some(stored.id.clone());
            }
            state.profiles.push(stored);
            Ok(summary)
        })
    }

    /// Adds a configuration that comes from outside (a file the operator mounted) unless it is
    /// already there, and says whether it was new.
    pub fn import(&self, name: &str, text: &str) -> Result<bool, ProfileError> {
        let text = text.trim();
        if self
            .lock()
            .profiles
            .iter()
            .any(|stored| stored.config == text)
        {
            return Ok(false);
        }
        self.add(Some(name), text)?;
        Ok(true)
    }

    pub fn remove(&self, id: &str) -> Result<(), ProfileError> {
        self.update(|state| {
            let before = state.profiles.len();
            state.profiles.retain(|stored| stored.id != id);
            if state.profiles.len() == before {
                return Err(ProfileError::Unknown);
            }
            if state.active.as_deref() == Some(id) {
                state.active = state.profiles.first().map(|stored| stored.id.clone());
            }
            if state.profiles.is_empty() {
                state.enabled = false;
            }
            Ok(())
        })
    }

    pub fn set_enabled(&self, enabled: bool) -> Result<(), ProfileError> {
        self.update(|state| {
            if enabled && state.profiles.is_empty() {
                return Err(ProfileError::Unknown);
            }
            state.enabled = enabled;
            Ok(())
        })
    }

    pub fn select(&self, id: &str) -> Result<(), ProfileError> {
        self.update(|state| {
            if !state.profiles.iter().any(|stored| stored.id == id) {
                return Err(ProfileError::Unknown);
            }
            state.active = Some(id.to_owned());
            Ok(())
        })
    }

    /// Moves on to the next server of the list, and says which. With a single server, it is the
    /// same one: reconnecting is all that can be done.
    pub fn advance(&self) -> Result<Option<String>, ProfileError> {
        self.update(|state| {
            let Some(current) = active(state) else {
                return Ok(None);
            };
            let position = state
                .profiles
                .iter()
                .position(|stored| stored.id == current.id)
                .unwrap_or(0);
            let next = state.profiles[(position + 1) % state.profiles.len()]
                .id
                .clone();
            state.active = Some(next.clone());
            Ok(Some(next))
        })
    }
}

fn active(state: &State) -> Option<&Stored> {
    state
        .active
        .as_deref()
        .and_then(|id| state.profiles.iter().find(|stored| stored.id == id))
        .or_else(|| state.profiles.first())
}

fn check(text: &str) -> Result<Config, ProfileError> {
    if text.is_empty() {
        return Err(ProfileError::Empty);
    }
    if text.len() > MAX_CONFIG_LEN {
        return Err(ProfileError::TooLong);
    }
    let config = Config::parse(text).map_err(|error| ProfileError::Invalid(explain(&error)))?;
    match config.peers.first() {
        Some(peer) if !peer.endpoint.is_empty() => Ok(config),
        _ => Err(ProfileError::NoEndpoint),
    }
}

/// What is wrong, without ever quoting the text: it holds a key.
fn explain(error: &ConfigError) -> String {
    match error {
        ConfigError::MissingInterface => "no [Interface] section".to_owned(),
        ConfigError::MissingPeer => "no [Peer] section".to_owned(),
        ConfigError::MissingField { section, key } => format!("{key} is missing from [{section}]"),
        ConfigError::InvalidKey { key, .. } => format!("{key} is not a WireGuard key"),
        ConfigError::InvalidCidr(_) => "an address is not valid".to_owned(),
        ConfigError::InvalidIp { key, .. } => format!("{key} is not an IP address"),
        ConfigError::InvalidEndpoint(_) => "the Endpoint is not host:port".to_owned(),
        ConfigError::InvalidNumber { key, .. } => format!("{key} is not a number"),
        ConfigError::InvalidMtu { .. } => "MTU is not between 576 and 9000".to_owned(),
        ConfigError::UnknownSection(_) => "an unknown section".to_owned(),
        ConfigError::MalformedLine(_) => "a line is not key = value".to_owned(),
        ConfigError::Io(_) => "the configuration could not be read".to_owned(),
    }
}

fn summary(stored: &Stored) -> Option<Summary> {
    let config = Config::parse(&stored.config).ok()?;
    let peer = config.peers.first()?;
    Some(Summary {
        id: stored.id.clone(),
        name: stored.name.clone(),
        endpoint: peer.endpoint.clone(),
        address: config
            .interface
            .addresses
            .first()
            .map(ToString::to_string)
            .unwrap_or_default(),
    })
}

fn host_of(endpoint: &str) -> String {
    endpoint
        .rsplit_once(':')
        .map_or(endpoint, |(host, _)| host)
        .trim_matches(['[', ']'])
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";

    fn config(endpoint: &str) -> String {
        format!(
            "[Interface]\nPrivateKey = {KEY}\nAddress = 10.2.0.2/32\nDNS = 10.2.0.1\n\n[Peer]\nPublicKey = {KEY}\nAllowedIPs = 0.0.0.0/0\nEndpoint = {endpoint}\nPersistentKeepalive = 25\n"
        )
    }

    fn store() -> (Profiles, tempfile::TempDir) {
        let directory = tempfile::tempdir().unwrap();
        (Profiles::open(directory.path()), directory)
    }

    #[test]
    fn a_configuration_is_listed_without_its_key() {
        let (profiles, _directory) = store();

        let added = profiles.add(None, &config("203.0.113.7:51820")).unwrap();

        assert_eq!(added.endpoint, "203.0.113.7:51820");
        assert_eq!(added.name, "203.0.113.7");
        assert_eq!(added.address, "10.2.0.2/32");
        assert!(!format!("{:?}", profiles.list()).contains(KEY));
    }

    #[test]
    fn debug_never_prints_the_key() {
        let (profiles, _directory) = store();
        profiles.add(None, &config("203.0.113.7:51820")).unwrap();

        assert!(!format!("{profiles:?}").contains(KEY));
    }

    #[test]
    fn the_first_server_is_the_one_in_use() {
        let (profiles, _directory) = store();
        let first = profiles
            .add(Some("one"), &config("203.0.113.7:51820"))
            .unwrap();
        profiles
            .add(Some("two"), &config("203.0.113.8:51820"))
            .unwrap();

        assert_eq!(profiles.active_id().as_deref(), Some(first.id.as_str()));
        assert_eq!(profiles.selected().unwrap().name, "one");
    }

    #[test]
    fn advancing_goes_round_the_list() {
        let (profiles, _directory) = store();
        let one = profiles
            .add(Some("one"), &config("203.0.113.7:51820"))
            .unwrap();
        let two = profiles
            .add(Some("two"), &config("203.0.113.8:51820"))
            .unwrap();

        assert_eq!(profiles.advance().unwrap(), Some(two.id));
        assert_eq!(profiles.advance().unwrap(), Some(one.id));
    }

    #[test]
    fn with_one_server_advancing_stays_on_it() {
        let (profiles, _directory) = store();
        let one = profiles.add(None, &config("203.0.113.7:51820")).unwrap();

        assert_eq!(profiles.advance().unwrap(), Some(one.id));
    }

    #[test]
    fn removing_the_server_in_use_picks_another_and_the_last_one_switches_the_vpn_off() {
        let (profiles, _directory) = store();
        let one = profiles
            .add(Some("one"), &config("203.0.113.7:51820"))
            .unwrap();
        let two = profiles
            .add(Some("two"), &config("203.0.113.8:51820"))
            .unwrap();
        profiles.set_enabled(true).unwrap();

        profiles.remove(&one.id).unwrap();
        assert_eq!(profiles.active_id().as_deref(), Some(two.id.as_str()));
        assert!(profiles.enabled());

        profiles.remove(&two.id).unwrap();
        assert!(!profiles.enabled());
        assert!(profiles.selected().is_none());
    }

    #[test]
    fn the_vpn_cannot_be_switched_on_without_a_server() {
        let (profiles, _directory) = store();

        assert!(matches!(
            profiles.set_enabled(true),
            Err(ProfileError::Unknown)
        ));
    }

    #[test]
    fn what_is_wrong_is_said_without_quoting_the_text() {
        let (profiles, _directory) = store();
        let broken = format!("[Interface]\nPrivateKey = {KEY}\nAddress = nonsense\n");

        let error = profiles.add(None, &broken).unwrap_err().to_string();

        assert!(
            error.contains("not a usable WireGuard configuration"),
            "{error}"
        );
        assert!(!error.contains(KEY));
    }

    #[test]
    fn a_lone_key_is_not_a_configuration() {
        let (profiles, _directory) = store();

        assert!(matches!(
            profiles.add(None, &format!("KEY={KEY}")),
            Err(ProfileError::Invalid(_))
        ));
        assert!(matches!(profiles.add(None, "  "), Err(ProfileError::Empty)));
    }

    #[test]
    fn servers_survive_a_restart() {
        let directory = tempfile::tempdir().unwrap();
        let profiles = Profiles::open(directory.path());
        profiles
            .add(Some("home"), &config("203.0.113.7:51820"))
            .unwrap();
        profiles.set_enabled(true).unwrap();

        let reopened = Profiles::open(directory.path());

        assert!(reopened.enabled());
        assert_eq!(reopened.list()[0].name, "home");
        assert!(reopened.selected().is_some());
    }

    #[test]
    fn a_configuration_from_a_file_is_imported_once() {
        let (profiles, _directory) = store();
        let text = config("203.0.113.7:51820");

        assert!(profiles.import("file", &text).unwrap());
        assert!(!profiles.import("file", &text).unwrap());
        assert!(
            !profiles
                .import(
                    "file",
                    &format!(
                        "{text}
"
                    )
                )
                .unwrap()
        );
        assert_eq!(profiles.list().len(), 1);
    }

    #[test]
    fn the_number_of_servers_is_bounded() {
        let (profiles, _directory) = store();
        for number in 0..MAX_PROFILES {
            profiles
                .add(None, &config(&format!("203.0.113.{number}:51820")))
                .unwrap();
        }

        assert!(matches!(
            profiles.add(None, &config("203.0.114.1:51820")),
            Err(ProfileError::TooMany)
        ));
    }
}
