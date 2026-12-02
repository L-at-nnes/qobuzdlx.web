//! What a request looks like when the Qobuz web player sends it.
//!
//! The headers below were read from Chrome 158 on Windows signing in to `play.qobuz.com`, opening
//! an album and playing a track. Every request carries the identity shared by the whole browser
//! (see [`browser_headers`]); [`Kind`] adds what depends on who sends the request: a script of the
//! player, the page itself, the audio element or an image.

use reqwest::RequestBuilder;
use reqwest::header::{
    ACCEPT, ACCEPT_ENCODING, ACCEPT_LANGUAGE, HeaderMap, HeaderName, HeaderValue, ORIGIN, REFERER,
    USER_AGENT,
};

const CHROME_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/158.0.0.0 Safari/537.36";
const SEC_CH_UA: &str =
    "\"Chromium\";v=\"158\", \"Not.A/Brand\";v=\"24\", \"Google Chrome\";v=\"158\"";
const ACCEPT_LANGUAGE_VALUE: &str = "fr-FR,fr;q=0.9,en-US;q=0.8,en;q=0.7";

const PLAYER: &str = "https://play.qobuz.com";
const PLAYER_PAGE: &str = "https://play.qobuz.com/";

/// Chrome's `Accept` for a page it navigates to.
const ACCEPT_DOCUMENT: &str = "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,image/apng,*/*;q=0.8,application/signed-exchange;v=b3;q=0.7";
/// Chrome's `Accept` for an `<img>`.
const ACCEPT_IMAGE: &str = "image/avif,image/webp,image/apng,image/svg+xml,image/*,*/*;q=0.8";
/// What Chrome's audio element asks for: the bytes as they are, never compressed.
const ACCEPT_ENCODING_MEDIA: &str = "identity;q=1, *;q=0";

/// Who sends the request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A `fetch()` of the player to `www.qobuz.com/api.json`.
    Api,
    /// The player's own page, as a navigation.
    Document,
    /// The audio file, as the player's audio element fetches it from the CDN.
    Media,
    /// A cover, as an `<img>` of the player loads it.
    Image,
}

/// What every request of the browser carries: who it is and what language it reads.
///
/// # Panics
///
/// Never in practice: the values are constants made of visible ASCII.
#[must_use]
pub fn browser_headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(USER_AGENT, HeaderValue::from_static(CHROME_USER_AGENT));
    headers.insert(
        HeaderName::from_static("sec-ch-ua"),
        HeaderValue::from_static(SEC_CH_UA),
    );
    headers.insert(
        HeaderName::from_static("sec-ch-ua-mobile"),
        HeaderValue::from_static("?0"),
    );
    headers.insert(
        HeaderName::from_static("sec-ch-ua-platform"),
        HeaderValue::from_static("\"Windows\""),
    );
    headers.insert(
        ACCEPT_LANGUAGE,
        HeaderValue::from_static(ACCEPT_LANGUAGE_VALUE),
    );
    headers
}

/// Adds to a request what the browser adds for this kind of request.
pub fn apply(request: RequestBuilder, kind: Kind) -> RequestBuilder {
    let fetch = |request: RequestBuilder, dest, mode, site| {
        request
            .header("sec-fetch-dest", dest)
            .header("sec-fetch-mode", mode)
            .header("sec-fetch-site", site)
    };
    match kind {
        Kind::Api => fetch(request, "empty", "cors", "same-site")
            .header(ACCEPT, "*/*")
            .header(ORIGIN, PLAYER)
            .header(REFERER, PLAYER_PAGE)
            .header("priority", "u=1, i"),
        Kind::Document => request
            .header("upgrade-insecure-requests", "1")
            .header(ACCEPT, ACCEPT_DOCUMENT)
            .header("sec-fetch-dest", "document")
            .header("sec-fetch-mode", "navigate")
            .header("sec-fetch-site", "none")
            .header("sec-fetch-user", "?1"),
        Kind::Media => fetch(request, "audio", "no-cors", "cross-site")
            .header(ACCEPT, "*/*")
            .header(ACCEPT_ENCODING, ACCEPT_ENCODING_MEDIA)
            .header(REFERER, PLAYER_PAGE),
        Kind::Image => fetch(request, "image", "no-cors", "cross-site")
            .header(ACCEPT, ACCEPT_IMAGE)
            .header(REFERER, PLAYER_PAGE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `CHROME_USER_AGENT` and `SEC_CH_UA` must name the same version.
    const CHROME_MAJOR: &str = "158";

    #[test]
    fn the_user_agent_and_the_client_hints_name_the_same_chrome() {
        assert!(CHROME_USER_AGENT.contains(&format!("Chrome/{CHROME_MAJOR}.")));
        assert_eq!(
            SEC_CH_UA.matches(&format!("v=\"{CHROME_MAJOR}\"")).count(),
            2
        );
    }

    #[test]
    fn every_request_carries_the_identity_of_the_browser() {
        let headers = browser_headers();
        for name in [
            "user-agent",
            "sec-ch-ua",
            "sec-ch-ua-mobile",
            "sec-ch-ua-platform",
            "accept-language",
        ] {
            assert!(headers.contains_key(name), "{name} is missing");
        }
    }
}
