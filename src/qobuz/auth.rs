//! Signing in.

use std::time::Duration;

use wreq::StatusCode;

use super::client::Auth;
use super::{
    Account, AppCredentials, Client, Error, LoginResponse, Result, Session, Subscription, UserInfo,
};

/// How long a saved session is given to prove it is still valid before it is assumed to be.
const VERIFY_TIMEOUT: Duration = Duration::from_secs(10);

/// The verdict on a saved session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionCheck {
    /// Qobuz accepts the token.
    Valid(Account),
    /// Qobuz refuses the token: it expired or was revoked. Only a 401 says that.
    Rejected,
    /// Qobuz refuses the network (a VPN, a server), whatever the token. The session is kept: a 403
    /// is about where the request comes from, and an expired token is a 401.
    Blocked,
    /// Qobuz could not be asked (network down, timeout, an address its edge refuses). Says nothing
    /// about the token: it should be kept rather than signing the user out at every hiccup.
    Unreachable,
}

impl Client {
    /// Signs in with an e-mail address and a password.
    ///
    /// The login is attempted once, and the answer is not retried: a failure means the credentials are
    /// wrong, and trying again would only try the same password twice. The returned session is not
    /// started; see [`Client::start_session`].
    pub async fn sign_in(
        &self,
        app: &AppCredentials,
        email: &str,
        password: &str,
    ) -> Result<Session> {
        let body = self.login_body(&app.app_id, email, password).await?;

        let login: LoginResponse = serde_json::from_str(&body)
            .map_err(|error| Error::Unexpected(format!("user/login: {error}")))?;
        let user_auth_token = login
            .user_auth_token
            .filter(|token| !token.is_empty())
            .ok_or_else(|| Error::Unexpected("the login answer holds no token".to_owned()))?;

        Ok(Session {
            app: app.clone(),
            user_auth_token,
            account: login.user.as_ref().map(Account::from).unwrap_or_default(),
        })
    }

    /// Signs in with a token taken from the web player, after checking that Qobuz accepts it.
    pub async fn sign_in_with_token(&self, app: &AppCredentials, token: &str) -> Result<Session> {
        let user = self.fetch_user(&app.app_id, token).await?;

        Ok(Session {
            app: app.clone(),
            user_auth_token: token.to_owned(),
            account: Account::from(&user),
        })
    }

    /// Signs in again with the login that was kept, for the app that issued the lost token.
    ///
    /// `None` when no login was kept. A login Qobuz refuses as wrong (the password changed) is
    /// forgotten: trying it again at each expiry would only add failed attempts to the account.
    pub(super) async fn sign_in_stored(&self, app: &AppCredentials) -> Option<Result<Session>> {
        let login = self.login()?;
        let result = self.sign_in(app, &login.email, &login.password).await;
        if let Err(error) = &result
            && matches!(
                error.status().map(|status| status.as_u16()),
                Some(400 | 401)
            )
        {
            tracing::warn!("Qobuz refused the saved password: it is forgotten");
            self.set_login(None);
        }
        Some(result)
    }

    /// Asks Qobuz whether a saved session is still valid.
    pub async fn verify_session(&self, session: &Session) -> SessionCheck {
        let check = self.fetch_user_once(&session.app.app_id, &session.user_auth_token);

        match tokio::time::timeout(VERIFY_TIMEOUT, check).await {
            Ok(Ok(user)) => SessionCheck::Valid(Account::from(&user)),
            Ok(Err(error)) if error.status() == Some(StatusCode::UNAUTHORIZED) => {
                SessionCheck::Rejected
            }
            Ok(Err(error))
                if error.is_blocked() || error.status() == Some(StatusCode::FORBIDDEN) =>
            {
                SessionCheck::Blocked
            }
            Ok(Err(_)) | Err(_) => SessionCheck::Unreachable,
        }
    }

    /// Asks Qobuz what the subscription of the signed-in account is now, with a single request.
    ///
    /// [`Subscription::Unknown`] when nobody is signed in, when Qobuz cannot be asked or does not say:
    /// a refused session is left for the next call that needs it to find out and announce.
    pub async fn subscription(&self) -> Subscription {
        let Some(session) = self.session() else {
            return Subscription::Unknown;
        };
        let check = self.fetch_user_once(&session.app.app_id, &session.user_auth_token);
        match tokio::time::timeout(VERIFY_TIMEOUT, check).await {
            Ok(Ok(user)) => user.subscription(),
            Ok(Err(_)) | Err(_) => Subscription::Unknown,
        }
    }

    async fn fetch_user_once(&self, app_id: &str, token: &str) -> Result<UserInfo> {
        let body = self
            .get_text_once("user/get", &[], Auth::User { app_id, token })
            .await?;
        serde_json::from_str(&body).map_err(|error| Error::Unexpected(format!("user/get: {error}")))
    }

    async fn fetch_user(&self, app_id: &str, token: &str) -> Result<UserInfo> {
        self.get_json("user/get", &[], Auth::User { app_id, token })
            .await
    }
}
