use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use serde::de::DeserializeOwned;
use tokio::sync::broadcast;
use wreq::header::RETRY_AFTER;
use wreq::{Response, StatusCode};

use super::error::is_transient_status;
use super::profile::{self, Kind};
use super::vault::Login;
use super::{AppCredentials, Error, Session, SessionEvent};

/// Result of a call to Qobuz.
pub type Result<T> = std::result::Result<T, Error>;

/// Catalogue calls answer in well under a second and the largest transfer is a few megabytes of
/// JavaScript: a longer wait only means Qobuz stopped answering.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// The JavaScript bundle of the web player is about 9 MB, and through a VPN it comes at a few
/// hundred kilobytes a second.
const WEB_TIMEOUT: Duration = Duration::from_secs(120);

/// How transient failures (429 and 5xx from the edge) are retried.
#[derive(Debug, Clone, Copy)]
pub struct RetryPolicy {
    /// Attempts in total, the first one included.
    pub max_attempts: u32,
    /// Wait before the second attempt when Qobuz gives no `Retry-After`; it doubles after that.
    pub base_delay: Duration,
    /// Longest wait honoured, whatever `Retry-After` says.
    pub max_delay: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_attempts: 3,
            base_delay: Duration::from_secs(1),
            max_delay: Duration::from_secs(30),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ClientConfig {
    /// Base of the JSON API, with a trailing slash.
    pub api_base: String,
    /// Base of the web player, where the app credentials are found.
    pub web_base: String,
    pub retry: RetryPolicy,
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            api_base: "https://www.qobuz.com/api.json/0.2/".to_owned(),
            web_base: "https://play.qobuz.com".to_owned(),
            retry: RetryPolicy::default(),
        }
    }
}

/// How a request identifies itself.
#[derive(Debug, Clone, Copy)]
pub(super) enum Auth<'a> {
    /// The app only, as before signing in.
    App { app_id: &'a str },
    /// The app and the signed-in user.
    User { app_id: &'a str, token: &'a str },
}

/// A client of the Qobuz API. Cloning is cheap: clones share the connection pool and the session.
#[derive(Debug, Clone)]
pub struct Client {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    http: profile::Http,
    config: ClientConfig,
    session: RwLock<Option<Session>>,
    refused_app: Mutex<Option<AppCredentials>>,
    /// What signs in again when Qobuz ends the session, if the user allowed it to be kept.
    login: Mutex<Option<Login>>,
    /// One renewal at a time: the calls that meet the same refusal wait for the first one's answer.
    renewal: tokio::sync::Mutex<()>,
    events: broadcast::Sender<SessionEvent>,
}

/// Room for a response head, since the default of 100 headers / ~400 KiB makes the CDN's reply to
/// some track files fail with "message head is too large".
const MAX_RESPONSE_HEADERS: usize = 1024;
const MAX_RESPONSE_HEAD_BYTES: usize = 4 * 1024 * 1024;

impl Client {
    /// Builds a client for the given endpoints.
    ///
    /// # Panics
    ///
    /// Panics when the TLS backend cannot be initialised, which cannot be recovered from.
    #[must_use]
    pub fn new(config: ClientConfig) -> Self {
        let http = Self::http_transport().expect("the TLS backend failed to initialise");
        Self::with_http(config, http)
    }

    /// A shared HTTP connection pool for API calls and file transfers. Each consumer controls
    /// its own request or transfer timeout.
    pub fn http_transport() -> wreq::Result<wreq::Client> {
        Self::http_transport_via(None)
    }

    /// Like [`Client::http_transport`], through a SOCKS5 proxy when one is given: the local end of
    /// the VPN. With a proxy there is no other way out, so a proxy that is down fails the request
    /// instead of sending it from the real address.
    pub fn http_transport_via(proxy: Option<&str>) -> wreq::Result<wreq::Client> {
        let mut builder = wreq::Client::builder()
            .emulation(profile::emulation())
            .http1_options(
                wreq::http1::Http1Options::builder()
                    .max_headers(MAX_RESPONSE_HEADERS)
                    .max_buf_size(MAX_RESPONSE_HEAD_BYTES)
                    .build(),
            )
            .connect_timeout(Duration::from_secs(15));
        if let Some(proxy) = proxy {
            builder = builder.no_proxy().proxy(wreq::Proxy::all(proxy)?);
        }
        builder.build()
    }

    /// The HTTP client handle this client uses, shared with what downloads files.
    #[must_use]
    pub fn http(&self) -> profile::Http {
        self.inner.http.clone()
    }

    #[must_use]
    pub fn with_http(config: ClientConfig, http: impl Into<profile::Http>) -> Self {
        let http = http.into();
        let (events, _) = broadcast::channel(16);

        Self {
            inner: Arc::new(Inner {
                http,
                config,
                session: RwLock::new(None),
                refused_app: Mutex::default(),
                login: Mutex::default(),
                renewal: tokio::sync::Mutex::new(()),
                events,
            }),
        }
    }

    /// A client of the real Qobuz.
    #[must_use]
    pub fn production() -> Self {
        Self::new(ClientConfig::default())
    }

    // ─── Session ───

    /// The current session, if someone is signed in.
    #[must_use]
    pub fn session(&self) -> Option<Session> {
        self.inner
            .session
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    #[must_use]
    pub fn is_signed_in(&self) -> bool {
        self.inner
            .session
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some()
    }

    pub(super) fn remember_refused_app(&self, app: AppCredentials) {
        *self
            .inner
            .refused_app
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(app);
    }

    pub(super) fn take_refused_app(&self) -> Option<AppCredentials> {
        self.inner
            .refused_app
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }

    /// The login kept to renew the session, if there is one.
    pub(super) fn login(&self) -> Option<Login> {
        self.inner
            .login
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub(super) fn set_login(&self, login: Option<Login>) {
        *self
            .inner
            .login
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = login;
    }

    /// Starts a session. Whoever listens is told, so that what waited for one can resume.
    pub fn start_session(&self, session: Session) {
        *self
            .inner
            .session
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(session);
        self.notify(SessionEvent::Started);
    }

    /// Ends the session, on the user's request or because Qobuz refused it.
    pub fn end_session(&self) {
        let had_session = self
            .inner
            .session
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
            .is_some();
        if had_session {
            self.notify(SessionEvent::Ended);
        }
    }

    /// Listens to what happens to the session.
    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<SessionEvent> {
        self.inner.events.subscribe()
    }

    fn notify(&self, event: SessionEvent) {
        // Nobody listening is not a problem
        let _ = self.inner.events.send(event);
    }

    // ─── Requests ───

    /// Calls an endpoint as the signed-in user and reads the JSON answer.
    ///
    /// A 401 means the token is no longer valid: it is announced to the listeners of the session
    /// (see [`Client::subscribe`]) before the error is returned.
    pub(super) async fn signed_in_get<T: DeserializeOwned>(
        &self,
        endpoint: &str,
        params: &[(&str, String)],
    ) -> Result<T> {
        let result = self
            .with_renewal(|session| async move {
                let auth = Auth::User {
                    app_id: &session.app.app_id,
                    token: &session.user_auth_token,
                };
                self.get_json(endpoint, params, auth).await
            })
            .await;
        self.announce_rejection(result)
    }

    /// Runs a call as the signed-in user. When Qobuz answers 401 and a login was kept, the session
    /// is renewed and the call made once more: the caller never learns the token had expired.
    pub(super) async fn with_renewal<T, F, Fut>(&self, call: F) -> Result<T>
    where
        F: Fn(Session) -> Fut,
        Fut: std::future::Future<Output = Result<T>>,
    {
        let session = self.session().ok_or(Error::NotSignedIn)?;
        let rejected = session.user_auth_token.clone();
        match call(session).await {
            Err(error) if error.is_unauthorized() && self.renew_session(&rejected).await => {
                let renewed = self.session().ok_or(Error::NotSignedIn)?;
                call(renewed).await
            }
            other => other,
        }
    }

    /// Replaces the session whose token `rejected` Qobuz refused, with the login kept for that.
    /// Whether the session is good again.
    pub(super) async fn renew_session(&self, rejected: &str) -> bool {
        let _alone = self.inner.renewal.lock().await;
        // A call that met the same refusal may have renewed it while this one waited
        let Some(current) = self.session() else {
            return false;
        };
        if current.user_auth_token != rejected {
            return true;
        }
        match self.sign_in_stored(&current.app).await {
            Some(Ok(session)) => {
                tracing::info!("the Qobuz session expired and was renewed");
                self.start_session(session);
                true
            }
            Some(Err(error)) => {
                tracing::warn!(%error, "the Qobuz session could not be renewed");
                false
            }
            None => false,
        }
    }

    /// A 401 means the token is no longer valid: it is announced before the error goes on.
    pub(super) fn announce_rejection<T>(&self, result: Result<T>) -> Result<T> {
        if let Err(error) = &result
            && error.is_unauthorized()
        {
            self.notify(SessionEvent::Rejected);
        }
        result
    }

    pub(super) async fn get_json<T: DeserializeOwned>(
        &self,
        endpoint: &str,
        params: &[(&str, String)],
        auth: Auth<'_>,
    ) -> Result<T> {
        let body = self.get_text(endpoint, params, auth).await?;
        serde_json::from_str(&body)
            .map_err(|error| Error::Unexpected(format!("{endpoint}: {error}")))
    }

    /// Calls an endpoint and returns the body of a successful answer.
    pub(super) async fn get_text(
        &self,
        endpoint: &str,
        params: &[(&str, String)],
        auth: Auth<'_>,
    ) -> Result<String> {
        self.get_text_with(endpoint, params, auth, self.inner.config.retry)
            .await
    }

    /// Like [`Client::get_text`] but never replays the request: for logins, where a second attempt
    /// would be a second try of the same password.
    pub(super) async fn get_text_once(
        &self,
        endpoint: &str,
        params: &[(&str, String)],
        auth: Auth<'_>,
    ) -> Result<String> {
        let once = RetryPolicy {
            max_attempts: 1,
            ..self.inner.config.retry
        };
        self.get_text_with(endpoint, params, auth, once).await
    }

    async fn get_text_with(
        &self,
        endpoint: &str,
        params: &[(&str, String)],
        auth: Auth<'_>,
        policy: RetryPolicy,
    ) -> Result<String> {
        let url = format!("{}{endpoint}", self.inner.config.api_base);
        let response = self.send_with_retry(&url, params, auth, policy).await?;
        Self::successful_body(endpoint, response).await
    }

    /// Prefer a form body so passwords stay out of URLs. Older endpoints may only accept GET.
    pub(super) async fn login_body(
        &self,
        app_id: &str,
        email: &str,
        password: &str,
    ) -> Result<String> {
        const ENDPOINT: &str = "user/login";
        let url = format!("{}{ENDPOINT}", self.inner.config.api_base);
        let response = profile::apply(self.inner.http.post(url), Kind::Api)
            .timeout(REQUEST_TIMEOUT)
            .header("X-App-Id", app_id)
            .form(&[("app_id", app_id), ("email", email), ("password", password)])
            .send()
            .await?;
        if matches!(
            response.status(),
            StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED
        ) {
            let params = [
                ("app_id", app_id.to_owned()),
                ("email", email.to_owned()),
                ("password", password.to_owned()),
            ];
            return self
                .get_text_once(ENDPOINT, &params, Auth::App { app_id })
                .await;
        }
        Self::successful_body(ENDPOINT, response).await
    }

    pub(super) async fn successful_body(what: &str, response: Response) -> Result<String> {
        let status = response.status();
        let advised = retry_after(&response);
        let body = response.text().await?;

        if status.is_success() {
            return Ok(body);
        }

        // Login errors can echo credentials. Keep the response shape for identifying edge
        // refusals, but never use an upstream login message in a log or in an API response.
        let login = what == "user/login";
        let safe_body = if login
            && serde_json::from_str::<serde_json::Value>(&body).is_ok_and(|json| json.is_object())
        {
            "{}"
        } else if login {
            ""
        } else {
            &body
        };
        let mut error = Error::from_response(status, safe_body);
        error.set_retry_after(advised);
        tracing::warn!(call = what, status = status.as_u16(), %error, "Qobuz answered with an error");
        if !login {
            tracing::debug!(call = what, body = %excerpt(&body), "what Qobuz answered");
        }
        Err(error)
    }

    async fn send_with_retry(
        &self,
        url: &str,
        params: &[(&str, String)],
        auth: Auth<'_>,
        policy: RetryPolicy,
    ) -> Result<Response> {
        let mut attempt = 0;
        loop {
            attempt += 1;
            let response = match self.request(url, params, auth).send().await {
                Ok(response) => response,
                // A connection that broke (a tunnel renewing its keys, a network that blinked) says
                // nothing about the request, which only asked
                Err(error) if attempt < policy.max_attempts => {
                    tracing::warn!(%error, attempt, max = policy.max_attempts, "the connection broke, retrying");
                    tokio::time::sleep(policy.base_delay).await;
                    continue;
                }
                Err(error) => return Err(error.into()),
            };
            if attempt >= policy.max_attempts || !is_transient_status(response.status()) {
                return Ok(response);
            }

            let Some(delay) = retry_delay(&response, attempt, policy) else {
                return Ok(response);
            };
            tracing::warn!(
                status = response.status().as_u16(),
                delay_ms = u64::try_from(delay.as_millis()).unwrap_or(u64::MAX),
                attempt,
                max = policy.max_attempts,
                "Qobuz asked to wait, retrying"
            );
            tokio::time::sleep(delay).await;
        }
    }

    fn request(
        &self,
        url: &str,
        params: &[(&str, String)],
        auth: Auth<'_>,
    ) -> wreq::RequestBuilder {
        let (app_id, token) = match auth {
            Auth::App { app_id } => (app_id, None),
            Auth::User { app_id, token } => (app_id, Some(token)),
        };
        // One `query` call only: a second one replaces the first. The parameters go in alphabetical
        // order, so that the same request is always the same address
        let mut query: Vec<(&str, &str)> = params
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        query.sort_by_key(|(name, _)| *name);

        // Identification goes in the headers only, as the web player sends it: a token in an
        // address ends up in the logs of everything on the way
        let request = profile::apply(self.inner.http.get(url), Kind::Api)
            .timeout(REQUEST_TIMEOUT)
            .query(&query)
            .header("X-App-Id", app_id);
        match token {
            Some(token) => request.header("X-User-Auth-Token", token),
            None => request,
        }
    }

    /// Fetches a page of the web player: a plain GET with no identification.
    pub(super) async fn get_web_text(&self, path: &str) -> Result<String> {
        let url = format!("{}{path}", self.inner.config.web_base);
        let policy = self.inner.config.retry;
        let mut attempt = 0;
        let response = loop {
            attempt += 1;
            match profile::apply(self.inner.http.get(&url), Kind::Document)
                .timeout(WEB_TIMEOUT)
                .send()
                .await
            {
                Ok(response) => break response,
                Err(error) if attempt < policy.max_attempts => {
                    tracing::warn!(%error, attempt, max = policy.max_attempts, "the connection broke, retrying");
                    tokio::time::sleep(policy.base_delay).await;
                }
                Err(error) => return Err(error.into()),
            }
        };
        Self::successful_body(path, response).await
    }
}

/// The start of a body, on one line, for the log.
fn excerpt(body: &str) -> String {
    const KEPT: usize = 300;
    let mut text: String = body
        .chars()
        .take(KEPT)
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect();
    if body.chars().nth(KEPT).is_some() {
        text.push('\u{2026}');
    }
    text
}

/// `Retry-After` in seconds when Qobuz gives one, otherwise 1 s, 2 s, 4 s... Never more than the
/// policy's maximum.
fn retry_after(response: &Response) -> Option<Duration> {
    retry_after_of(response.headers())
}

/// What a `Retry-After` header asks for, in seconds or as a date. Qobuz and its CDN both use it.
#[must_use]
pub fn retry_after_of(headers: &wreq::header::HeaderMap) -> Option<Duration> {
    let value = headers.get(RETRY_AFTER)?.to_str().ok()?.trim();
    if let Ok(seconds) = value.parse::<u32>() {
        return Some(Duration::from_secs(u64::from(seconds)));
    }
    let date = httpdate::parse_http_date(value).ok()?;
    Some(
        date.duration_since(std::time::SystemTime::now())
            .unwrap_or_default(),
    )
}

fn retry_delay(response: &Response, attempt: u32, policy: RetryPolicy) -> Option<Duration> {
    if let Some(advised) = retry_after(response) {
        return (advised <= policy.max_delay).then_some(advised);
    }

    let exponent = attempt.saturating_sub(1).min(16);
    Some(
        policy
            .base_delay
            .saturating_mul(1 << exponent)
            .min(policy.max_delay),
    )
}

#[cfg(test)]
mod tests {
    use super::excerpt;

    #[test]
    fn a_short_body_is_kept_whole_on_one_line() {
        assert_eq!(excerpt("{\"message\":\n\"no\"}"), "{\"message\": \"no\"}");
    }

    #[test]
    fn a_long_body_is_cut_on_a_character_boundary() {
        let cut = excerpt(&"é".repeat(1000));

        assert_eq!(cut.chars().count(), 301);
        assert!(cut.ends_with('…'));
    }
}
