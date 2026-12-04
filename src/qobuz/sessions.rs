//! Signing in and out, and remembering the session across restarts.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tokio::sync::Mutex;

use super::vault::{Login, Vault};
use super::{Account, AppCredentials, Client, Error, Session, SessionCheck, SessionEvent};
use crate::storage::{Access, JsonFile};

const FILE_NAME: &str = "session.json";
const APP_FILE_NAME: &str = "credentials.json";
const NEGATIVE_CACHE: Duration = Duration::from_secs(3600);

#[derive(Debug)]
struct CredentialsCache {
    app: Option<AppCredentials>,
    last_failure: Option<Instant>,
}

#[derive(Debug, thiserror::Error)]
pub enum SignInError {
    /// No app id and secret that Qobuz accepts could be found, so nobody can sign in.
    #[error("could not find the identifiers the Qobuz web player uses; try again later")]
    NoCredentials,
    #[error("{0}")]
    Qobuz(#[from] Error),
}

/// What became of a saved session at start-up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Restored {
    /// There was none.
    Nothing,
    /// Qobuz accepted it: the session is open.
    Resumed,
    /// Qobuz refused it: it is forgotten, and a sign-in is needed.
    Refused,
    /// Qobuz could not be reached, however many times it was tried: the session is kept for later.
    Unreachable,
}

/// Who is signed in to Qobuz, and the session kept on disk so that a restart does not sign anyone out.
///
/// The session holds the token of the account: it is kept in a file only its owner can read. The
/// password, when the user let it be kept so that an expired session renews itself, is enciphered.
#[derive(Debug)]
pub struct Sessions {
    client: Client,
    file: JsonFile,
    vault: Vault,
    credentials_file: JsonFile,
    credentials: Mutex<CredentialsCache>,
    /// A saved session waits for Qobuz to answer about it.
    restoring: AtomicBool,
}

impl Sessions {
    #[must_use]
    pub fn new(client: Client, config_dir: &Path) -> Self {
        let credentials_file = JsonFile::new(config_dir.join(APP_FILE_NAME), Access::OwnerOnly);
        let credentials = Mutex::new(CredentialsCache {
            app: credentials_file.load(),
            last_failure: None,
        });
        let vault = Vault::new(config_dir);
        client.set_login(vault.load());
        Self {
            client,
            file: JsonFile::new(config_dir.join(FILE_NAME), Access::OwnerOnly),
            vault,
            credentials_file,
            credentials,
            restoring: AtomicBool::new(false),
        }
    }

    /// Uses these app identifiers instead of looking for them on the Qobuz web player.
    #[must_use]
    pub fn with_credentials(mut self, credentials: AppCredentials) -> Self {
        self.credentials.get_mut().app = Some(credentials);
        self
    }

    /// Keeps the saved password's key with the operator instead of beside it (`SECRET_KEY`): a
    /// copy of the configuration folder then holds nothing that opens it.
    #[must_use]
    pub fn with_secret(mut self, secret: &str) -> Self {
        self.vault = self.vault.with_secret(secret);
        self.client.set_login(self.vault.load());
        self
    }

    /// The account that is signed in.
    #[must_use]
    pub fn account(&self) -> Option<Account> {
        self.client.session().map(|session| session.account)
    }

    /// Whether a saved session is still waiting for Qobuz to say if it accepts it: nobody is signed
    /// in yet, and nobody has to sign in again if Qobuz ends up answering.
    #[must_use]
    pub fn is_restoring(&self) -> bool {
        self.restoring.load(Ordering::SeqCst) && !self.client.is_signed_in()
    }

    /// The identifiers of the web player, found once and kept.
    async fn app_credentials(&self) -> Result<AppCredentials, SignInError> {
        let mut cache = self.credentials.lock().await;
        if let Some(refused) = self.client.take_refused_app()
            && cache.app.as_ref() == Some(&refused)
        {
            cache.app = None;
            if let Err(error) = std::fs::remove_file(self.credentials_file.path())
                && error.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!(%error, "the refused app credentials could not be removed");
            }
        }
        if let Some(known) = cache.app.as_ref() {
            return Ok(known.clone());
        }
        if cache
            .last_failure
            .is_some_and(|at| at.elapsed() < NEGATIVE_CACHE)
        {
            return Err(SignInError::NoCredentials);
        }
        let Some(found) = self.client.resolve_app_credentials().await? else {
            cache.last_failure = Some(Instant::now());
            return Err(SignInError::NoCredentials);
        };
        if let Err(error) = self.credentials_file.save(&found) {
            tracing::warn!(%error, "the app credentials could not be cached");
        }
        cache.last_failure = None;
        cache.app = Some(found.clone());
        Ok(found)
    }

    /// Signs in with an e-mail address and a password.
    pub async fn sign_in(&self, email: &str, password: &str) -> Result<Account, SignInError> {
        let app = self.app_credentials().await?;
        let session = self.client.sign_in(&app, email, password).await?;
        Ok(self.open(session))
    }

    /// Signs in with a token taken from the web player. There is no password to renew it with: the
    /// one kept for an earlier sign-in belongs to someone else, perhaps.
    pub async fn sign_in_with_token(&self, token: &str) -> Result<Account, SignInError> {
        let app = self.app_credentials().await?;
        let session = self.client.sign_in_with_token(&app, token.trim()).await?;
        self.forget_login();
        Ok(self.open(session))
    }

    /// Keeps the login of the account that just signed in, so that the session renews itself when
    /// Qobuz ends it. The password is enciphered on the disk.
    pub fn remember_login(&self, email: &str, password: &str) {
        let login = Login {
            email: email.to_owned(),
            password: password.to_owned(),
        };
        if let Err(error) = self.vault.save(&login) {
            tracing::warn!(%error, "the password could not be saved: it is kept until the next start only");
        }
        self.client.set_login(Some(login));
    }

    /// Forgets the saved password: the session will not renew itself any more.
    pub fn forget_login(&self) {
        self.vault.forget();
        self.client.set_login(None);
    }

    /// Whether the session renews itself when Qobuz ends it.
    #[must_use]
    pub fn renews_itself(&self) -> bool {
        self.client.login().is_some()
    }

    /// Opens the session and keeps it.
    fn open(&self, session: Session) -> Account {
        if let Err(error) = self.file.save(&session) {
            tracing::warn!(%error, "the session could not be saved: it ends with this run");
        }
        let account = session.account.clone();
        self.client.start_session(session);
        account
    }

    /// Ends the session and forgets it.
    pub fn sign_out(&self) {
        self.forget();
        self.forget_login();
        self.client.end_session();
    }

    /// Removes the saved session.
    fn forget(&self) {
        self.restoring.store(false, Ordering::SeqCst);
        match std::fs::remove_file(self.file.path()) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => tracing::warn!(%error, "the saved session could not be removed"),
        }
    }

    /// Opens the saved session again, if Qobuz still accepts it.
    ///
    /// A refusal means the token is stale. Anything else (Qobuz unreachable, a timeout) says nothing
    /// about it, and nobody should be signed out at every network hiccup: it is tried again, `attempts`
    /// times, `delay` apart.
    pub async fn restore(&self, attempts: u32, delay: Duration) -> Restored {
        let Some(session) = self.file.load::<Session>() else {
            self.restoring.store(false, Ordering::SeqCst);
            return Restored::Nothing;
        };
        self.restoring.store(true, Ordering::SeqCst);

        for attempt in 1..=attempts {
            if self.client.is_signed_in() {
                // Someone signed in from the interface in the meantime
                self.restoring.store(false, Ordering::SeqCst);
                return Restored::Resumed;
            }
            match self.client.verify_session(&session).await {
                SessionCheck::Valid(account) => {
                    self.client.start_session(Session { account, ..session });
                    self.restoring.store(false, Ordering::SeqCst);
                    tracing::info!("the saved Qobuz session is open again");
                    return Restored::Resumed;
                }
                SessionCheck::Rejected => {
                    // The password, if kept, makes a new token: nobody has to be there for it
                    match self.client.sign_in_stored(&session.app).await {
                        Some(Ok(renewed)) => {
                            self.open(renewed);
                            self.restoring.store(false, Ordering::SeqCst);
                            tracing::info!("the saved Qobuz session had expired and was renewed");
                            return Restored::Resumed;
                        }
                        // Still kept: what failed was not the password (a network, a block)
                        Some(Err(_)) if self.renews_itself() => return Restored::Unreachable,
                        Some(Err(_)) => self.vault.forget(),
                        None => {}
                    }
                    self.forget();
                    tracing::warn!("the saved Qobuz session was refused: a sign-in is needed");
                    return Restored::Refused;
                }
                SessionCheck::Blocked => {
                    // Not the token's fault: it stays, and is tried again like in an outage
                    tracing::warn!(
                        "Qobuz refuses the requests of this network: the saved session is kept"
                    );
                    return Restored::Unreachable;
                }
                SessionCheck::Unreachable => {
                    tracing::debug!(
                        attempt,
                        attempts,
                        "Qobuz is unreachable, trying again shortly"
                    );
                    if attempt < attempts {
                        tokio::time::sleep(delay).await;
                    }
                }
            }
        }
        Restored::Unreachable
    }

    /// Keeps the saved session in step with the live one: a renewed token replaces the old one on
    /// the disk, and a refused session is forgotten. Runs until the process ends.
    pub async fn follow_session(&self) {
        let mut events = self.client.subscribe();
        loop {
            match events.recv().await {
                Ok(SessionEvent::Started) => {
                    if let Some(session) = self.client.session()
                        && let Err(error) = self.file.save(&session)
                    {
                        tracing::warn!(%error, "the session could not be saved: it ends with this run");
                    }
                }
                Ok(SessionEvent::Rejected) => {
                    self.forget();
                    // A password Qobuz refused as wrong was dropped from memory: drop it from the disk
                    if !self.renews_itself() {
                        self.vault.forget();
                    }
                }
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
            }
        }
    }
}
