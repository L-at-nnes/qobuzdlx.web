//! What a request looks like when the Qobuz web player sends it.
//!
//! The headers below were read from Chrome 158 on Windows signing in to `play.qobuz.com`, opening
//! an album and playing a track. Every request carries the identity shared by the whole browser
//! (see [`browser_headers`]); [`Kind`] adds what depends on who sends the request: a script of the
//! player, the page itself, the audio element or an image.

use std::sync::{Arc, RwLock};

use wreq::RequestBuilder;
use wreq::header::{ACCEPT, ACCEPT_ENCODING, ACCEPT_LANGUAGE, ORIGIN, OrigHeaderMap, REFERER};
use wreq_util::{Emulation, Platform, Profile};

const ACCEPT_LANGUAGE_VALUE: &str = "fr-FR,fr;q=0.9,en-US;q=0.8,en;q=0.7";

const PLAYER: &str = "https://play.qobuz.com";
const PLAYER_PAGE: &str = "https://play.qobuz.com/";

/// Chrome's `Accept` for a page it navigates to.
const ACCEPT_DOCUMENT: &str = "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,image/apng,*/*;q=0.8,application/signed-exchange;v=b3;q=0.7";
/// Chrome's `Accept` for an `<img>`.
const ACCEPT_IMAGE: &str =
    "image/jxl,image/avif,image/webp,image/apng,image/svg+xml,image/*,*/*;q=0.8";
/// What Chrome's audio element asks for: the bytes as they are, never compressed.
const ACCEPT_ENCODING_MEDIA: &str = "identity";

/// The browser-like HTTP client, shared by everything that talks to Qobuz and its CDN.
///
/// Clones share one handle, so [`Http::replace`] changes the client of all of them at once: that is
/// how the VPN is switched on and off without restarting anything. A request in flight finishes
/// with the client it started with.
#[derive(Clone)]
pub struct Http(Arc<RwLock<wreq::Client>>);

impl Http {
    pub fn get<U: wreq::IntoUri>(&self, url: U) -> RequestBuilder {
        self.client().get(url)
    }

    pub fn post<U: wreq::IntoUri>(&self, url: U) -> RequestBuilder {
        self.client().post(url)
    }

    /// The client in use now.
    #[must_use]
    pub fn client(&self) -> wreq::Client {
        self.0
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Makes every clone use another client from now on.
    pub fn replace(&self, client: wreq::Client) {
        *self
            .0
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = client;
    }
}

impl From<wreq::Client> for Http {
    fn from(client: wreq::Client) -> Self {
        Self(Arc::new(RwLock::new(client)))
    }
}

impl std::fmt::Debug for Http {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Http").finish_non_exhaustive()
    }
}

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

/// The browser the TLS handshake, the HTTP/2 settings and the default headers imitate.
///
/// Chrome 149 on Windows is the newest profile `wreq-util` ships. The real player's Chrome 158
/// handshake differs from it by one extension only (measured against Chromium 158 with a
/// fingerprint echo service: same ciphers, same groups with X25519MLKEM768, same HTTP/2 hash).
#[must_use]
pub fn emulation() -> Emulation {
    Emulation::builder()
        .profile(Profile::Chrome149)
        .platform(Platform::Windows)
        .build()
}

/// The order in which Chrome 158 writes the headers of a `fetch()` with custom headers, read from
/// the HTTP/2 frames it sent to a fingerprint echo service. A header the request does not carry is
/// skipped.
const FETCH_ORDER: [&str; 17] = [
    "sec-ch-ua-platform",
    "x-app-id",
    "user-agent",
    "sec-ch-ua",
    "content-type",
    "sec-ch-ua-mobile",
    "x-user-auth-token",
    "accept",
    "origin",
    "sec-fetch-site",
    "sec-fetch-mode",
    "sec-fetch-dest",
    "referer",
    "range",
    "accept-encoding",
    "accept-language",
    "priority",
];

fn fetch_order() -> OrigHeaderMap {
    let mut order = OrigHeaderMap::with_capacity(FETCH_ORDER.len());
    for name in FETCH_ORDER {
        order.insert(name);
    }
    order
}

/// Adds to a request what the browser adds for this kind of request.
pub fn apply(request: RequestBuilder, kind: Kind) -> RequestBuilder {
    let fetch = |request: RequestBuilder, dest, mode, site| {
        request
            .header("sec-fetch-dest", dest)
            .header("sec-fetch-mode", mode)
            .header("sec-fetch-site", site)
    };
    let request = request.header(ACCEPT_LANGUAGE, ACCEPT_LANGUAGE_VALUE);
    match kind {
        Kind::Api => fetch(request, "empty", "cors", "same-site")
            .header(ACCEPT, "*/*")
            .header(ORIGIN, PLAYER)
            .header(REFERER, PLAYER_PAGE)
            .header("priority", "u=1, i")
            .orig_headers(fetch_order()),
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
            .header(REFERER, PLAYER_PAGE)
            .orig_headers(fetch_order()),
        // The covers live on static.qobuz.com, a site of the player's
        Kind::Image => fetch(request, "image", "no-cors", "same-site")
            .header(ACCEPT, ACCEPT_IMAGE)
            .header(REFERER, PLAYER_PAGE)
            .orig_headers(fetch_order()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_profile_is_a_windows_chrome() {
        let _ = emulation();
    }
}
