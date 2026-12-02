//! Asking Qobuz nothing in particular, to learn whether it answers this network.

use wreq::StatusCode;

use super::client::Auth;
use super::credentials::probe_app_id;
use super::{Client, Error};

/// What Qobuz answered to a call that needs no account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// Qobuz answered, with data or with an error of its own: the network is served.
    Answered,
    /// Qobuz turned the request away because of the address it comes from.
    Blocked,
    /// No answer: the network is down, or only a gateway error came back.
    Unreachable,
}

impl Client {
    /// Makes one call that needs no account and says what became of it. Meant for a person asking
    /// "does Qobuz take this connection?", for instance behind a VPN.
    pub async fn reach(&self) -> Reach {
        let result = self
            .get_text_once(
                "genre/list",
                &[],
                Auth::App {
                    app_id: &probe_app_id(),
                },
            )
            .await;
        match result {
            Ok(_) => Reach::Answered,
            Err(error) => classify(&error),
        }
    }
}

fn classify(error: &Error) -> Reach {
    // A 403 of the API itself, for a call that asks for nothing private, is about the address
    if error.is_blocked()
        || matches!(error, Error::Api { status, .. } if *status == StatusCode::FORBIDDEN)
    {
        Reach::Blocked
    } else if error.is_unreachable() {
        Reach::Unreachable
    } else {
        Reach::Answered
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_of_the_edge_or_of_the_api_is_a_block() {
        let edge = Error::from_response(StatusCode::FORBIDDEN, "<html>Access Denied</html>");
        let api = Error::from_response(StatusCode::FORBIDDEN, r#"{"message":"no"}"#);

        assert_eq!(classify(&edge), Reach::Blocked);
        assert_eq!(classify(&api), Reach::Blocked);
    }

    #[test]
    fn a_gateway_error_is_no_answer_and_an_error_of_qobuz_is_an_answer() {
        let gateway = Error::from_response(StatusCode::BAD_GATEWAY, "");
        let rejected = Error::from_response(StatusCode::BAD_REQUEST, r#"{"message":"bad"}"#);

        assert_eq!(classify(&gateway), Reach::Unreachable);
        assert_eq!(classify(&rejected), Reach::Answered);
    }
}
