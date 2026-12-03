use std::io::{self, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;
use wreq::StatusCode;
use wreq::header;

use crate::qobuz::profile::{self, Http, Kind};

/// How often the progress is reported while a file comes in.
const REPORT_EVERY: Duration = Duration::from_millis(250);

/// What a finished transfer received.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transfer {
    pub bytes: u64,
    pub elapsed: Duration,
}

impl Transfer {
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // A file is far below 2^52 bytes
    pub fn megabytes(self) -> f64 {
        self.bytes as f64 / 1_000_000.0
    }

    #[must_use]
    pub fn megabytes_per_second(self) -> f64 {
        self.megabytes() / self.elapsed.as_secs_f64().max(0.001)
    }
}

/// How far a transfer has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Update {
    pub percent: u8,
    /// Average since the start of the file.
    pub bytes_per_second: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("download failed: {0}")]
    Http(String),
    #[error("the server answered {0}")]
    Status(wreq::StatusCode),
    /// The CDN said "too many requests", and for how long to wait when it said so.
    #[error("the server asked to slow down")]
    Throttled(Option<Duration>),
    #[error("no data received for {} seconds", .0.as_secs())]
    Stalled(Duration),
    #[error("incomplete download: {received} of {expected} bytes")]
    Incomplete { received: u64, expected: u64 },
    #[error("could not write the file: {0}")]
    Io(#[from] io::Error),
    /// The answer to a request for the rest of the file starts elsewhere than asked.
    #[error("the server sent another part of the file than the one asked for")]
    UnexpectedRange,
    #[error("cancelled")]
    Cancelled,
}

impl From<wreq::Error> for Error {
    /// The address is removed: a signed stream link is not for the log.
    fn from(error: wreq::Error) -> Self {
        Self::Http(crate::cause::describe(&error.without_uri()))
    }
}

/// Connections in a row that bring nothing new before the transfer is given up.
const MAX_BARREN_CONNECTIONS: u32 = 3;

/// How a connection ended.
enum Ended {
    /// Everything has been received.
    Complete,
    /// The connection stopped before the end. What was received is kept; the rest can be asked for.
    Cut(Error),
}

/// The file being received, across the connections it takes.
struct Receiving {
    file: tokio::fs::File,
    received: u64,
    total: Option<u64>,
    started: Instant,
    last_report: Instant,
}

/// A speed limit shared by every transfer that goes through it, however many run at once.
///
/// Each chunk received is given a slot as long as it would take at the limit, after the slot of the
/// one before: what is received is therefore never faster than the limit on average, and a pause
/// is not made up for afterwards by a burst.
#[derive(Debug, Clone, Default)]
struct Throttle {
    /// Bytes per second, `0` for no limit. Changed while transfers run: the next chunk obeys it.
    limit: Arc<AtomicU64>,
    /// When the slot of the last chunk ends.
    busy_until: Arc<Mutex<Option<Instant>>>,
}

impl Throttle {
    fn set(&self, bytes_per_second: u64) {
        self.limit.store(bytes_per_second, Ordering::Relaxed);
    }

    /// How long to wait before reading on, after `bytes` came in.
    #[allow(clippy::cast_precision_loss)] // A chunk is far below 2^52 bytes
    fn delay(&self, bytes: u64) -> Duration {
        let limit = self.limit.load(Ordering::Relaxed);
        if limit == 0 {
            return Duration::ZERO;
        }
        let now = Instant::now();
        let mut busy_until = self
            .busy_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let start = busy_until.map_or(now, |end| end.max(now));
        let end = start + Duration::from_secs_f64(bytes as f64 / limit as f64);
        *busy_until = Some(end);
        end.saturating_duration_since(now)
    }
}

/// Downloads files from the CDN.
///
/// The CDN cuts a connection after a few seconds and a few megabytes, whatever the client: a
/// 24-bit album track takes a dozen connections. A cut is therefore not a failure. The transfer
/// goes on from where it stopped (`Range`), with the same address, and only gives up when
/// connections stop bringing anything.
#[derive(Debug, Clone)]
pub struct Fetcher {
    http: Http,
    /// How long the connection may stay silent before it is given up.
    stall_timeout: Duration,
    throttle: Throttle,
}

impl Fetcher {
    #[must_use]
    pub fn new(http: impl Into<Http>, stall_timeout: Duration) -> Self {
        Self {
            http: http.into(),
            stall_timeout,
            throttle: Throttle::default(),
        }
    }

    /// Limits what all the transfers of this fetcher (and its clones) receive together, in bytes
    /// per second. `0` removes the limit. It applies to the chunks that come in from now on.
    pub fn set_speed_limit(&self, bytes_per_second: u64) {
        self.throttle.set(bytes_per_second);
    }

    /// Writes the content of `url` to `path`, starting from scratch. The partial file is removed
    /// when the transfer fails.
    pub async fn to_file(
        &self,
        url: &str,
        path: &Path,
        cancel: &CancellationToken,
        mut report: impl FnMut(Update) + Send,
    ) -> Result<Transfer, Error> {
        let file = tokio::fs::File::create(path).await?;
        let result = self.receive(url, file, 0, cancel, &mut report).await;
        if result.is_err() {
            let _ = tokio::fs::remove_file(path).await;
        }
        result
    }

    /// Start at the on-disk length and keep those bytes if the queue interrupts the transfer.
    pub(super) async fn resume_file(
        &self,
        url: &str,
        path: &Path,
        cancel: &CancellationToken,
        mut report: impl FnMut(Update) + Send,
    ) -> Result<Transfer, Error> {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let mut file = tokio::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .await?;
        let received = file.seek(SeekFrom::End(0)).await?;
        let result = self.receive(url, file, received, cancel, &mut report).await;
        if let Err(error) = &result {
            let preserve = matches!(error, Error::Cancelled)
                && tokio::fs::metadata(path)
                    .await
                    .is_ok_and(|file| file.len() > 0);
            if !preserve {
                let _ = tokio::fs::remove_file(path).await;
            }
        }
        result
    }

    async fn receive(
        &self,
        url: &str,
        file: tokio::fs::File,
        received: u64,
        cancel: &CancellationToken,
        report: &mut (impl FnMut(Update) + Send),
    ) -> Result<Transfer, Error> {
        let now = Instant::now();
        let mut receiving = Receiving {
            file,
            received,
            total: None,
            started: now,
            last_report: now,
        };

        let mut barren = 0;
        loop {
            let before = receiving.received;
            let ended = self.connection(url, &mut receiving, cancel, report).await;
            if matches!(ended, Err(Error::Cancelled)) {
                receiving.file.flush().await?;
            }
            match ended {
                Err(Error::Status(StatusCode::RANGE_NOT_SATISFIABLE)) if before > 0 => {
                    receiving.file.set_len(0).await?;
                    receiving.file.seek(SeekFrom::Start(0)).await?;
                    receiving.received = 0;
                    receiving.total = None;
                    barren = 0;
                }
                Err(error) => return Err(error),
                Ok(Ended::Complete) => break,
                Ok(Ended::Cut(error)) => {
                    barren = if receiving.received > before {
                        0
                    } else {
                        barren + 1
                    };
                    // Without a length there is no telling where to go on from, or whether it is over
                    if barren >= MAX_BARREN_CONNECTIONS || receiving.total.is_none() {
                        return Err(error);
                    }
                    tracing::debug!(
                        received = receiving.received,
                        total = ?receiving.total,
                        %error,
                        "connection cut, going on from where it stopped"
                    );
                }
            }
        }

        receiving.file.flush().await?;
        Ok(Transfer {
            bytes: receiving.received,
            elapsed: receiving.started.elapsed(),
        })
    }

    /// One connection: asks for the file from the first byte missing, and keeps what comes.
    async fn connection(
        &self,
        url: &str,
        receiving: &mut Receiving,
        cancel: &CancellationToken,
        report: &mut (impl FnMut(Update) + Send),
    ) -> Result<Ended, Error> {
        let resuming = receiving.received > 0;
        // The first request asks for `bytes=0-` as the audio element of a browser does
        let request = profile::apply(self.http.get(url), Kind::Media)
            .header(header::RANGE, format!("bytes={}-", receiving.received));
        let sent = tokio::select! {
            () = cancel.cancelled() => return Err(Error::Cancelled),
            sent = request.send() => sent,
        };
        let response = match sent {
            Ok(response) => response,
            Err(error) if resuming => return Ok(Ended::Cut(error.into())),
            Err(error) => return Err(error.into()),
        };

        let status = response.status();
        if status == StatusCode::TOO_MANY_REQUESTS {
            // Not a connection lost: more requests would be what the CDN refuses
            return Err(Error::Throttled(crate::qobuz::retry_after_of(
                response.headers(),
            )));
        }
        if !status.is_success() {
            // A first request refused is the end of it; a later one is one more connection lost
            return if resuming
                && !matches!(
                    status,
                    StatusCode::UNAUTHORIZED
                        | StatusCode::FORBIDDEN
                        | StatusCode::NOT_FOUND
                        | StatusCode::GONE
                        | StatusCode::RANGE_NOT_SATISFIABLE
                ) {
                Ok(Ended::Cut(Error::Status(status)))
            } else {
                Err(Error::Status(status))
            };
        }
        if status == StatusCode::PARTIAL_CONTENT {
            let range = content_range(&response);
            if range.map(|range| range.start) != Some(receiving.received) {
                return Err(Error::UnexpectedRange);
            }
            receiving.total = range.and_then(|range| range.total);
        } else {
            // The whole file, from the start: either the first request, or a server that does not
            // do ranges and starts over
            if resuming {
                receiving.file.set_len(0).await?;
                receiving.file.seek(SeekFrom::Start(0)).await?;
                receiving.received = 0;
            }
            receiving.total = response.content_length().filter(|length| *length > 0);
        }
        tracing::debug!(
            status = status.as_u16(),
            from = receiving.received,
            total = ?receiving.total,
            "receiving a file"
        );

        let mut stream = response.bytes_stream();
        loop {
            let chunk = tokio::select! {
                () = cancel.cancelled() => return Err(Error::Cancelled),
                chunk = tokio::time::timeout(self.stall_timeout, stream.next()) => chunk,
            };
            match chunk {
                Err(_) => return Ok(Ended::Cut(Error::Stalled(self.stall_timeout))),
                Ok(Some(Err(error))) => return Ok(Ended::Cut(error.into())),
                Ok(Some(Ok(bytes))) => {
                    receiving.file.write_all(&bytes).await?;
                    receiving.received += bytes.len() as u64;
                    receiving.report(report);
                    let delay = self.throttle.delay(bytes.len() as u64);
                    if !delay.is_zero() {
                        tokio::select! {
                            () = cancel.cancelled() => return Err(Error::Cancelled),
                            () = tokio::time::sleep(delay) => {}
                        }
                    }
                }
                Ok(None) => break,
            }
        }

        match receiving.total {
            Some(total) if receiving.received < total => Ok(Ended::Cut(Error::Incomplete {
                received: receiving.received,
                expected: total,
            })),
            _ => Ok(Ended::Complete),
        }
    }
}

impl Receiving {
    /// Tells how far it has got, a few times a second.
    fn report(&mut self, report: &mut impl FnMut(Update)) {
        if let Some(total) = self.total
            && self.last_report.elapsed() >= REPORT_EVERY
        {
            self.last_report = Instant::now();
            report(update(self.received, total, self.started.elapsed()));
        }
    }
}

/// What a `Content-Range: bytes 100-199/1000` header says.
#[derive(Debug, Clone, Copy)]
struct ContentRange {
    start: u64,
    total: Option<u64>,
}

fn content_range(response: &wreq::Response) -> Option<ContentRange> {
    let value = response
        .headers()
        .get(header::CONTENT_RANGE)?
        .to_str()
        .ok()?
        .strip_prefix("bytes ")?;
    let (span, total) = value.split_once('/')?;
    let (start, _end) = span.split_once('-')?;
    Some(ContentRange {
        start: start.trim().parse().ok()?,
        total: total.trim().parse().ok(),
    })
}

#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
#[allow(clippy::cast_sign_loss)] // Sizes and durations are positive and far below 2^52
fn update(received: u64, expected: u64, elapsed: Duration) -> Update {
    let percent = (received.saturating_mul(100) / expected).min(100) as u8;
    let bytes_per_second = (received as f64 / elapsed.as_secs_f64().max(0.001)) as u64;
    Update {
        percent,
        bytes_per_second,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_percentage_follows_what_is_received() {
        assert_eq!(update(0, 200, Duration::from_secs(1)).percent, 0);
        assert_eq!(update(50, 200, Duration::from_secs(1)).percent, 25);
        assert_eq!(update(200, 200, Duration::from_secs(1)).percent, 100);
    }

    #[test]
    fn more_than_announced_does_not_exceed_a_hundred() {
        assert_eq!(update(300, 200, Duration::from_secs(1)).percent, 100);
    }

    #[test]
    fn the_speed_is_the_average_since_the_start() {
        assert_eq!(
            update(4_000_000, 8_000_000, Duration::from_secs(2)).bytes_per_second,
            2_000_000
        );
    }

    #[test]
    fn a_transfer_reports_its_size_and_speed_in_megabytes() {
        let transfer = Transfer {
            bytes: 10 * 1_000_000,
            elapsed: Duration::from_secs(4),
        };

        assert!((transfer.megabytes() - 10.0).abs() < 1e-9);
        assert!((transfer.megabytes_per_second() - 2.5).abs() < 1e-9);
    }

    #[test]
    fn an_instant_transfer_does_not_divide_by_zero() {
        let transfer = Transfer {
            bytes: 1_000_000,
            elapsed: Duration::ZERO,
        };

        assert!(transfer.megabytes_per_second().is_finite());
    }
}
