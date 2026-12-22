//! Finding out whether a newer version of the application has been released.
//!
//! The application never updates itself: it only asks GitHub for the latest release now and then,
//! and the interface says so when it is newer than the one running. The question goes out through the
//! same client as everything else, so the VPN carries it when it is on.

use std::time::{Duration, Instant};

use tokio::sync::Mutex;

use crate::qobuz::profile::Http;

/// How long an answer is kept before GitHub is asked again.
const KEPT: Duration = Duration::from_secs(12 * 60 * 60);
/// How long to wait before asking again after GitHub did not answer.
const RETRY_AFTER_FAILURE: Duration = Duration::from_secs(30 * 60);
const TIMEOUT: Duration = Duration::from_secs(8);

/// Where the project lives, from the manifest.
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

/// A release newer than the running version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// The version without its `v`: `1.4.5`.
    pub version: String,
    /// The page of the release.
    pub url: String,
}

#[derive(Debug)]
struct Answer {
    at: Instant,
    /// `None` when GitHub did not answer or said something unreadable.
    latest: Option<Release>,
}

/// The latest release, asked for on demand and kept for a while.
#[derive(Debug)]
pub struct Updates {
    http: Http,
    api_url: String,
    repository: String,
    answer: Mutex<Option<Answer>>,
}

impl Updates {
    #[must_use]
    pub fn new(http: Http) -> Self {
        Self::for_repository(http, REPOSITORY, "https://api.github.com/repos")
    }

    /// Asks `api_base` (GitHub's, or a test's) about `repository`, the address of the project.
    #[must_use]
    pub fn for_repository(http: Http, repository: &str, api_base: &str) -> Self {
        let name = repository
            .trim_end_matches('/')
            .rsplit('/')
            .take(2)
            .collect::<Vec<_>>();
        let (project, owner) = match name.as_slice() {
            [project, owner] => (*project, *owner),
            _ => ("", ""),
        };
        Self {
            http,
            api_url: format!(
                "{}/{owner}/{project}/releases/latest",
                api_base.trim_end_matches('/')
            ),
            repository: repository.trim_end_matches('/').to_owned(),
            answer: Mutex::new(None),
        }
    }

    /// The latest release, if it is newer than `running`. `None` when it is not, or when GitHub could
    /// not be asked: an update check that fails says nothing, it is not an error to show.
    pub async fn newer_than(&self, running: &str) -> Option<Release> {
        // Held while asking, so that several pages opening at once make one request
        let mut answer = self.answer.lock().await;
        let stale = answer.as_ref().is_none_or(|answer| {
            let kept = if answer.latest.is_some() {
                KEPT
            } else {
                RETRY_AFTER_FAILURE
            };
            answer.at.elapsed() >= kept
        });
        if stale {
            *answer = Some(Answer {
                at: Instant::now(),
                latest: self.fetch().await,
            });
        }
        answer
            .as_ref()
            .and_then(|answer| answer.latest.clone())
            .filter(|release| is_newer(&release.version, running))
    }

    async fn fetch(&self) -> Option<Release> {
        let response = self
            .http
            .get(&self.api_url)
            .header("accept", "application/vnd.github+json")
            .timeout(TIMEOUT)
            .send()
            .await
            .inspect_err(
                |error| tracing::debug!(%error, "the latest release could not be asked for"),
            )
            .ok()?;
        if !response.status().is_success() {
            tracing::debug!(
                status = response.status().as_u16(),
                "no latest release answered"
            );
            return None;
        }
        let body: serde_json::Value = response.json().await.ok()?;
        let tag = body.get("tag_name")?.as_str()?;
        let version = tag.trim().trim_start_matches(['v', 'V']);
        // Only what can be compared is believed: the version ends up in an address
        parse(version)?;
        Some(Release {
            url: format!("{}/releases/tag/{}", self.repository, tag.trim()),
            version: version.to_owned(),
        })
    }
}

/// `1.4.5` as numbers. Anything with a suffix (`1.5.0-rc1`) is not a release to offer.
fn parse(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.split('.');
    let mut number = || parts.next()?.parse().ok();
    let found = [number()?, number()?, number()?];
    parts.next().is_none().then_some(found)
}

/// Whether `candidate` comes after `running`. A version that cannot be read is never newer.
#[must_use]
pub fn is_newer(candidate: &str, running: &str) -> bool {
    match (parse(candidate), parse(running)) {
        (Some(candidate), Some(running)) => candidate > running,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_later_version_is_newer() {
        assert!(is_newer("1.4.5", "1.4.4"));
        assert!(is_newer("1.5.0", "1.4.9"));
        assert!(is_newer("2.0.0", "1.99.99"));
    }

    #[test]
    fn the_same_or_an_earlier_version_is_not() {
        assert!(!is_newer("1.4.4", "1.4.4"));
        assert!(!is_newer("1.4.3", "1.4.4"));
        // Numbers, not text: 1.10.0 comes after 1.9.0
        assert!(is_newer("1.10.0", "1.9.0"));
        assert!(!is_newer("1.9.0", "1.10.0"));
    }

    #[test]
    fn a_version_that_cannot_be_read_is_never_newer() {
        assert!(!is_newer("1.5.0-rc1", "1.4.4"));
        assert!(!is_newer("latest", "1.4.4"));
        assert!(!is_newer("1.5", "1.4.4"));
        assert!(!is_newer("1.5.0.1", "1.4.4"));
        assert!(!is_newer("1.5.0", "test"));
    }

    #[test]
    fn the_address_asked_comes_from_the_repository() {
        let updates = Updates::for_repository(
            wreq::Client::new().into(),
            "https://github.com/L-at-nnes/qobuzdlx.web/",
            "https://api.github.com/repos/",
        );

        assert_eq!(
            updates.api_url,
            "https://api.github.com/repos/L-at-nnes/qobuzdlx.web/releases/latest"
        );
        assert_eq!(
            updates.repository,
            "https://github.com/L-at-nnes/qobuzdlx.web"
        );
    }
}
