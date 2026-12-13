//! Processing one queue item: what to download for an address, album by album and track by track.

mod album;
mod collections;
mod playlist;

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use super::artwork::Covers;
use super::item::QueueItem;
use super::log::LogEvent;
use super::progress::ProgressScope;
use super::report::{Outcome, Reporter, StepTrack};
use super::track::{Context, Environment, TrackError};
use super::transfer::Error as TransferError;
use crate::extensions::TrackSaved;
use crate::naming::{Namer, drop_plain_version, drop_plain_versions};
use crate::qobuz::{self, Album, Playlist, Subscription, Track};
use crate::settings::{ArtworkSize, Settings};

/// How many albums are remembered. The point is to catch neighbours (a playlist often draws several
/// tracks from one album), not to remember everything: a full cache is simply emptied.
const ALBUM_CACHE_MAX: usize = 50;

/// How often a wait on a limit is looked at again, whatever its length.
const GATE_RECHECK: std::time::Duration = std::time::Duration::from_secs(30);

#[derive(Debug, thiserror::Error)]
pub enum JobError {
    #[error("cancelled")]
    Cancelled,
    /// Qobuz refused the session token, or nobody is signed in any more: nothing more can be asked.
    #[error("the Qobuz session expired")]
    SessionExpired,
    #[error("{0}")]
    Api(qobuz::Error),
    #[error(transparent)]
    AppSignatureRejected(qobuz::Error),
    /// Qobuz keeps answering "too many requests": the item waits and is tried again after a pause.
    #[error("Qobuz asked to slow down")]
    RateLimited(Option<Duration>),
    /// What stands in front of Qobuz refuses the requests of this network (a VPN, a hosted server).
    /// Waiting does not change it: the queue stops until the network does.
    #[error("{0}")]
    Blocked(String),
    /// Qobuz could not be asked: the network is down, or a gateway answers in its place. Nothing
    /// about the item failed, and every item after it would meet the same wall: it waits.
    #[error("{0}")]
    Unreachable(String),
    /// An address whose identifier is not what its kind needs.
    #[error("not a valid Qobuz address")]
    InvalidAddress,
    /// A track that was asked for on its own could not be downloaded.
    #[error("{0}")]
    Track(TrackError),
    /// An item made of several albums (a discography, a label, favourites) went through all of them,
    /// and some could not be had. What could be is in place; the item is not done for all that, and
    /// saying it is would lose those albums without a word.
    #[error(
        "{0} of its albums could not be downloaded (the log names them): retry to get only those"
    )]
    Incomplete(u32),
    /// Several tracks in a row were refused and none written: the account can no longer download,
    /// and the item waits, like the queue, until someone has dealt with it.
    #[error("the Qobuz subscription seems to have ended")]
    SubscriptionLapsed,
    /// The disk is full (or over its quota, or read-only): nothing more can be written.
    #[error("the disk cannot take any more files: {0}")]
    StorageFull(String),
}

impl From<qobuz::Error> for JobError {
    fn from(error: qobuz::Error) -> Self {
        if error.is_session_gone() {
            Self::SessionExpired
        } else if error.is_rate_limited() {
            Self::RateLimited(error.retry_after())
        } else if error.is_blocked() {
            Self::Blocked(error.to_string())
        } else if error.is_unreachable() {
            Self::Unreachable(error.to_string())
        } else {
            Self::Api(error)
        }
    }
}

impl From<TrackError> for JobError {
    fn from(error: TrackError) -> Self {
        match error {
            TrackError::Cancelled => Self::Cancelled,
            TrackError::SubscriptionLapsed => Self::SubscriptionLapsed,
            TrackError::Api(api @ qobuz::Error::AppSignatureRejected) => {
                Self::AppSignatureRejected(api)
            }
            TrackError::Api(api) if api.is_session_gone() => Self::SessionExpired,
            TrackError::Api(api) if api.is_rate_limited() => Self::RateLimited(api.retry_after()),
            TrackError::Api(api) if api.is_blocked() => Self::Blocked(api.to_string()),
            TrackError::Api(api) if api.is_unreachable() => Self::Unreachable(api.to_string()),
            // The CDN asked to slow down: the queue waits as long as it said
            TrackError::Transfer(TransferError::Throttled(advised)) => Self::RateLimited(advised),
            // The CDN is failing for now: like a gateway error of the API, the item waits
            TrackError::Transfer(TransferError::Status(status)) if status.is_server_error() => {
                Self::Unreachable(format!("the file server answered {status}"))
            }
            full if full.is_storage_full() => Self::StorageFull(full.to_string()),
            other => Self::Track(other),
        }
    }
}

/// The reporter of one track among several downloading at the same time: what it says about its
/// file is told as the file of that position.
struct TrackReporter<'a> {
    base: &'a dyn Reporter,
    index: usize,
}

impl Reporter for TrackReporter<'_> {
    fn log(&self, event: LogEvent) {
        self.base.log(event);
    }

    fn album(&self, album: Option<&Album>) {
        self.base.album(album);
    }

    fn step(&self, percent: u8, track: Option<StepTrack>) {
        self.base.step(percent, track);
    }

    fn transfer(&self, update: super::transfer::Update) {
        self.base.track_transfer(self.index, update);
    }

    fn reserve_track(&self) -> Option<super::progress::Gate> {
        self.base.reserve_track()
    }

    fn holding(&self, gate: Option<super::progress::Gate>) {
        self.base.holding(gate);
    }

    fn track_saved(&self, saved: TrackSaved) {
        self.base.track_saved(saved);
    }

    fn outcome(&self, outcome: &Outcome) {
        self.base.outcome(outcome);
    }
}

/// What a job is given to work with.
pub struct JobSetup {
    pub env: Environment,
    /// The settings as they were when the item started: changing them mid-way would give a folder
    /// two naming schemes.
    pub settings: Settings,
    pub reporter: Arc<dyn Reporter>,
    pub cancel: CancellationToken,
    /// Set by "skip": the album in progress is dropped and the item goes on.
    pub skip: Arc<AtomicBool>,
    pub covers: Covers,
    /// The Qobuz id of the account, for favourites.
    pub user_id: u64,
}

impl std::fmt::Debug for JobSetup {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("JobSetup").finish_non_exhaustive()
    }
}

/// The processing of one queue item.
pub struct Job {
    env: Environment,
    settings: Settings,
    reporter: Arc<dyn Reporter>,
    cancel: CancellationToken,
    skip: Arc<AtomicBool>,
    covers: Covers,
    user_id: u64,
    /// Set by "retry the failures": only these tracks are processed.
    only: Option<BTreeSet<u64>>,
    outcome: Outcome,
    /// Set by "retry the failures" of an item made of several parts: only these are processed.
    only_parts: Option<BTreeSet<String>>,
    scope: ProgressScope,
    albums: HashMap<String, Arc<Album>>,
    pictures: HashMap<String, Option<Arc<Vec<u8>>>>,
    /// What extensions are to be told of the tracks written to the incomplete folder, once their
    /// album is moved to its place.
    held: Mutex<Vec<TrackSaved>>,
}

impl std::fmt::Debug for Job {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Job").finish_non_exhaustive()
    }
}

impl Job {
    #[must_use]
    pub fn new(setup: JobSetup, item: &QueueItem) -> Self {
        Self {
            env: setup.env,
            settings: setup.settings,
            reporter: setup.reporter,
            cancel: setup.cancel,
            skip: setup.skip,
            covers: setup.covers,
            user_id: setup.user_id,
            only: item.only_track_ids.clone(),
            outcome: Outcome::of(item),
            only_parts: item.only_parts.clone(),
            scope: ProgressScope::FULL,
            albums: HashMap::new(),
            pictures: HashMap::new(),
            held: Mutex::new(Vec::new()),
        }
    }

    /// What has been achieved, whether the job ended well or not.
    #[must_use]
    pub fn into_outcome(self) -> Outcome {
        self.outcome
    }

    fn log(&self, event: LogEvent) {
        self.reporter.log(event);
    }

    fn namer(&self) -> Namer<'_> {
        Namer::new(&self.settings)
    }

    fn context(&self) -> Context<'_> {
        self.context_for(self.reporter.as_ref(), &self.cancel)
    }

    /// The same, reporting to `reporter` and stopped by `cancel`: what a track that downloads beside
    /// others needs.
    fn context_for<'a>(
        &'a self,
        reporter: &'a dyn Reporter,
        cancel: &'a CancellationToken,
    ) -> Context<'a> {
        Context {
            env: &self.env,
            settings: &self.settings,
            reporter,
            cancel,
        }
    }

    /// Waits, unless the item is cancelled first.
    async fn wait(&self, duration: std::time::Duration) -> Result<(), JobError> {
        if duration.is_zero() {
            return Ok(());
        }
        tokio::select! {
            () = self.cancel.cancelled() => Err(JobError::Cancelled),
            () = tokio::time::sleep(duration) => Ok(()),
        }
    }

    /// Waits for as long as a limit holds the downloads back (the daily limit), unless the item is
    /// cancelled first. The limit is looked at again from time to time: it may be changed meanwhile.
    async fn pass_gate(&self) -> Result<(), JobError> {
        let mut held = false;
        while let Some(gate) = self.reporter.gate() {
            held = true;
            self.reporter.holding(Some(gate));
            if let Err(cancelled) = self.wait(gate.wait.min(GATE_RECHECK)).await {
                self.reporter.holding(None);
                return Err(cancelled);
            }
        }
        if held {
            self.reporter.holding(None);
        }
        Ok(())
    }

    async fn wait_before_track(&self) -> Result<(), JobError> {
        self.take_break().await?;
        self.pass_gate().await
    }

    /// Rests, if the long break is due, unless the item is cancelled first.
    async fn take_break(&self) -> Result<(), JobError> {
        let Some(pause) = self.reporter.break_due() else {
            return Ok(());
        };
        // A break is the moment to ask whether the account still can download: one request that
        // saves the next few albums from being asked for in vain
        if self.env.client.subscription().await == Subscription::Lapsed {
            self.log(LogEvent::SubscriptionLapsed);
            return Err(JobError::SubscriptionLapsed);
        }
        self.reporter.resting(Some(pause));
        let result = self.wait(pause.duration).await;
        self.reporter.resting(None);
        result
    }

    fn check_cancelled(&self) -> Result<(), JobError> {
        if self.cancel.is_cancelled() {
            Err(JobError::Cancelled)
        } else {
            Ok(())
        }
    }

    /// Whether "skip" was asked for since the last time, which asks again.
    fn take_skip(&self) -> bool {
        self.skip.swap(false, Ordering::SeqCst)
    }

    /// A "retry the failures" pass leaves every track but the failed ones alone.
    fn excluded(&self, track_id: u64) -> bool {
        self.only
            .as_ref()
            .is_some_and(|only| !only.contains(&track_id))
    }

    /// Moves the progress to the `index`-th of `total` things, and names the track in progress.
    fn step(&self, index: usize, total: usize, track: Option<StepTrack>) {
        let percent = (index * 100).checked_div(total).unwrap_or(0);
        let percent = u8::try_from(percent.min(100)).unwrap_or(100);
        self.reporter.step(self.scope.map(percent), track);
    }

    fn outcome_changed(&self) {
        self.reporter.outcome(&self.outcome);
    }

    /// Keeps what extensions are to be told of a track that is not in its place yet.
    fn hold(&self, saved: Option<TrackSaved>) {
        if let Some(saved) = saved {
            self.held
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(saved);
        }
    }

    /// Moves what was written for `folder` to it, when albums are staged, and tells extensions of
    /// the tracks that are now in place. An item that stops before this leaves its tracks in the
    /// incomplete folder, where a second try finds them.
    async fn settle(&self, folder: &Path) -> Result<(), JobError> {
        if !self.settings.download.is_staging() {
            return Ok(());
        }
        super::staging::settle(&self.settings.download, folder)
            .await
            .map_err(|error| JobError::from(TrackError::Io(error)))?;
        let (placed, waiting): (Vec<_>, Vec<_>) = std::mem::take(
            &mut *self
                .held
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
        .into_iter()
        .partition(|saved| Path::new(&saved.folder).starts_with(folder));
        self.held
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extend(waiting);
        for saved in placed {
            self.reporter.track_saved(saved);
        }
        Ok(())
    }

    /// The folder of an album, a track or a playlist, created.
    async fn folder(
        &self,
        album: Option<&Album>,
        track: Option<&Track>,
        playlist: Option<&Playlist>,
    ) -> Result<PathBuf, JobError> {
        let folder = self
            .namer()
            .folder(&self.settings.download.directory, album, track, playlist);
        tokio::fs::create_dir_all(self.settings.download.staged(&folder))
            .await
            .map_err(|error| JobError::from(TrackError::Io(error)))?;
        Ok(folder)
    }

    /// The album with all its tracks, from the cache when it was fetched earlier in this item.
    async fn cached_album(&mut self, album_id: &str) -> Result<Arc<Album>, JobError> {
        if let Some(album) = self.albums.get(album_id) {
            return Ok(Arc::clone(album));
        }

        let mut album = self.env.client.album(album_id).await?;
        if self.settings.tags.hide_original_mix {
            drop_plain_versions(&mut album);
        }
        let album = Arc::new(album);
        if self.albums.len() >= ALBUM_CACHE_MAX {
            self.albums.clear();
            self.pictures.clear();
        }
        self.albums.insert(album_id.to_owned(), Arc::clone(&album));
        Ok(album)
    }

    async fn wait_for_track(&self) -> Result<(), JobError> {
        self.wait(self.settings.rate_limit.between_tracks.pick())
            .await
    }

    /// A track by its id, `None` when Qobuz does not know it.
    async fn track_info(&self, track_id: u64) -> Result<Option<Track>, JobError> {
        self.wait_for_track().await?;
        match self.env.client.track(track_id).await {
            Ok(mut track) => {
                if self.settings.tags.hide_original_mix {
                    drop_plain_version(&mut track);
                    if let Some(album) = track.album.as_mut() {
                        drop_plain_versions(album);
                    }
                }
                Ok(Some(track))
            }
            Err(error) if error.status().is_some_and(|status| status.as_u16() == 404) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// Saves `Cover.jpg` in the folder and returns the picture to embed in the tracks, when
    /// `to_embed` says that there will be tracks to embed it in.
    ///
    /// A cover that cannot be had is not a reason to refuse the music: it is reported in the log of
    /// the server and the tracks go without.
    async fn cover(
        &mut self,
        folder: &Path,
        album: &Album,
        to_embed: bool,
    ) -> Option<Arc<Vec<u8>>> {
        let artwork = &self.settings.artwork;

        let mut saved = None;
        let on_disk = folder.join("Cover.jpg");
        if artwork.save_to_disk
            && !self.settings.download.holds(&on_disk)
            && let Some(picture) = self.picture(album, artwork.saved_size).await
        {
            if let Err(error) =
                tokio::fs::write(self.settings.download.staged(&on_disk), &picture).await
            {
                tracing::warn!(%error, "cover could not be saved");
            }
            saved = Some(picture);
        }

        if !to_embed || !self.settings.tags.cover {
            return None;
        }
        if let Some(cached) = self.pictures.get(&album.id) {
            return cached.clone();
        }
        let embedded = if artwork.embedded_size == artwork.saved_size && saved.is_some() {
            saved
        } else {
            self.picture(album, artwork.embedded_size).await
        };
        let embedded = embedded.map(Arc::new);
        self.pictures.insert(album.id.clone(), embedded.clone());
        embedded
    }

    /// A cover at the given size, or nothing when it cannot be had, or when the item is stopped
    /// first: a picture is not worth making a cancel or a pause wait.
    async fn picture(&self, album: &Album, size: ArtworkSize) -> Option<Vec<u8>> {
        let fetched = tokio::select! {
            () = self.cancel.cancelled() => return None,
            fetched = self.covers.fetch(album, size) => fetched,
        };
        match fetched {
            Ok(picture) => Some(picture),
            Err(error) => {
                tracing::warn!(%error, "cover could not be downloaded");
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Error, ErrorKind};

    use super::*;
    use crate::download::transfer::Error as TransferError;

    #[test]
    fn a_full_disk_stops_the_job_whichever_way_it_was_met() {
        for kind in [
            ErrorKind::StorageFull,
            ErrorKind::QuotaExceeded,
            ErrorKind::ReadOnlyFilesystem,
        ] {
            let writing = TrackError::Io(Error::from(kind));
            let receiving = TrackError::Transfer(TransferError::Io(Error::from(kind)));

            assert!(writing.is_storage_full(), "{kind:?}");
            assert!(receiving.is_storage_full(), "{kind:?}");
            assert!(matches!(JobError::from(writing), JobError::StorageFull(_)));
            assert!(matches!(
                JobError::from(receiving),
                JobError::StorageFull(_)
            ));
        }
    }

    #[test]
    fn other_write_errors_only_cost_their_track() {
        let error = TrackError::Io(Error::from(ErrorKind::PermissionDenied));

        assert!(!error.is_storage_full());
        assert!(matches!(JobError::from(error), JobError::Track(_)));
    }

    #[test]
    fn a_dropped_connection_is_not_a_full_disk() {
        let error = TrackError::Transfer(TransferError::Stalled(std::time::Duration::from_secs(1)));

        assert!(!error.is_storage_full());
    }
}
