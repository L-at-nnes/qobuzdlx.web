use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use tokio_util::sync::CancellationToken;

use super::{Job, JobError, TrackReporter};
use crate::download::goody::goody_file_name;
use crate::download::log::LogEvent;
use crate::download::report::StepTrack;
use crate::download::track::{Context, TrackRequest};
use crate::naming::{DownloadKind, track_title};
use crate::qobuz::{Album, Goody, Page, Track};
use crate::settings::DuplicateMode;

/// What a track downloading beside others knows of the album's run.
struct TrackSlot<'a> {
    /// Position among the tracks of the album, from 0, and how many there are.
    index: usize,
    total: usize,
    /// Set by "skip": the tracks that have not started are dropped.
    skipped: &'a AtomicBool,
    /// Stops the tracks of the album: the item ended, or was cancelled.
    stop: &'a CancellationToken,
}

/// How a track of an album ended, when it did not fail.
enum TrackEnd {
    Written,
    /// The file was in place already.
    AlreadyThere,
    /// Qobuz does not offer it: counted as left alone.
    LeftAlone,
}

/// How far an album has got, in percent, when `finished` of its `total` tracks are in place.
fn share(finished: usize, total: usize) -> u8 {
    let percent = (finished * 100).checked_div(total).unwrap_or(0);
    u8::try_from(percent.min(100)).unwrap_or(100)
}

/// Whether Qobuz announced tracks for an album and listed none of them.
fn lacks_its_tracks(album: &Album) -> bool {
    album.tracks_count > 0
        && album
            .tracks
            .as_ref()
            .is_none_or(|page| page.items.is_empty())
}

impl Job {
    /// The album with its tracks. Qobuz sometimes announces tracks and lists none for an album that
    /// plays in its own web player. The listing is asked for again, and when it is still empty the
    /// tracks are asked for one by one, from the ids Qobuz gives apart from the listing.
    async fn album_with_tracks(&mut self, album_id: &str) -> Result<Arc<Album>, JobError> {
        let album = self.cached_album(album_id).await?;
        if !lacks_its_tracks(&album) {
            return Ok(album);
        }

        tracing::warn!(
            album_id,
            announced = album.tracks_count,
            "Qobuz listed no track: asking again"
        );
        self.albums.remove(album_id);
        self.wait(self.env.tuning.backoff * 3).await?;
        let again = self.cached_album(album_id).await?;
        if !lacks_its_tracks(&again) {
            return Ok(again);
        }

        let ids = match self.env.client.album_track_ids(album_id).await {
            Ok(ids) => ids,
            Err(error) => {
                tracing::warn!(album_id, %error, "the ids of the tracks could not be had either");
                return Ok(again);
            }
        };
        let mut items = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(track) = self.track_info(id).await? {
                items.push(track);
            }
        }
        if items.is_empty() {
            return Ok(again);
        }
        items.sort_by_key(|track| (track.media_number, track.track_number));
        let total = u32::try_from(items.len()).unwrap_or(u32::MAX);
        let mut whole = (*again).clone();
        whole.tracks = Some(Page {
            offset: 0,
            limit: total,
            total,
            items,
        });
        let whole = Arc::new(whole);
        self.albums.insert(album_id.to_owned(), Arc::clone(&whole));
        Ok(whole)
    }

    /// Downloads an album: its cover, its tracks, and its bonus files.
    pub(super) async fn album(&mut self, album_id: &str) -> Result<(), JobError> {
        let album = self.album_with_tracks(album_id).await?;
        self.reporter.album(Some(&album));

        if !album.streamable && self.settings.advanced.streamable_check {
            self.log(LogEvent::AlbumNotStreamable);
            return Ok(());
        }

        let tracks = album
            .tracks
            .as_ref()
            .map_or(&[][..], |page| page.items.as_slice());
        if tracks.is_empty() && album.tracks_count > 0 {
            return Err(JobError::Api(crate::qobuz::Error::Unexpected(format!(
                "album {album_id}: Qobuz announced {} tracks but returned none, even when asked again and track by track: the album may not be available to this account",
                album.tracks_count
            ))));
        }
        let folder = self.folder(Some(&album), None, None).await?;
        // An album found whole on the disk has nothing to embed a picture in: going through a list
        // again costs the listing of each album, and nothing else
        let to_embed = self.has_a_track_to_fetch(&album, tracks, &folder);
        let cover = self.cover(&folder, &album, to_embed).await;

        let skipped = self
            .download_tracks(&album, tracks, &folder, cover.as_deref())
            .await?;

        // An album the user chose to skip is skipped entirely, and a retry of failed tracks has no
        // business with the booklets
        if !skipped && self.only.is_none() && self.settings.advanced.download_goodies {
            for goody in album.goodies.iter().flatten() {
                self.check_cancelled()?;
                self.goody(&folder, &album, goody).await;
            }
        }
        self.settle(&folder).await
    }

    /// The tracks of an album, several at a time as the settings say. Returns whether the album was
    /// skipped on request.
    ///
    /// A track that fails costs only itself. Anything that ends the item (a cancel, a refused
    /// session, a full disk) stops the tracks still downloading, which are then waited for so that
    /// none leaves a partial file behind.
    async fn download_tracks(
        &mut self,
        album: &Album,
        tracks: &[Track],
        folder: &Path,
        cover: Option<&Vec<u8>>,
    ) -> Result<bool, JobError> {
        let total = tracks.len();
        let suffixes = self.same_name_suffixes(album, tracks, folder);
        let skipped = AtomicBool::new(false);
        let stop = self.cancel.child_token();
        // The counts are held apart from the job while the tracks run: they only read the job
        let mut outcome = std::mem::take(&mut self.outcome);
        let mut ended = None;
        let mut finished = 0;

        {
            let job = &*self;
            let parallel = if job.settings.rate_limit.ultra_patient {
                1
            } else {
                job.settings.advanced.parallel()
            };
            let mut waiting = tracks.iter().enumerate().peekable();
            let mut running = FuturesUnordered::new();

            loop {
                while let Some((_, track)) = waiting.peek() {
                    if !job.excluded(track.id) {
                        break;
                    }
                    waiting.next();
                }
                // Once a limit is reached, let active tracks finish before starting the wait.
                if running.is_empty()
                    && waiting.peek().is_some()
                    && !stop.is_cancelled()
                    && !skipped.load(Ordering::SeqCst)
                    && let Err(error) = job.wait_before_track().await
                {
                    ended = Some(error);
                    break;
                }
                let may_start = running.is_empty()
                    || (!job.reporter.break_pending() && job.reporter.gate().is_none());
                while may_start
                    && running.len() < parallel
                    && !stop.is_cancelled()
                    && !skipped.load(Ordering::SeqCst)
                {
                    let Some((index, listed)) = waiting.next() else {
                        break;
                    };
                    if job.excluded(listed.id) {
                        continue;
                    }
                    running.push(job.one_track(
                        TrackSlot {
                            index,
                            total,
                            skipped: &skipped,
                            stop: &stop,
                        },
                        album,
                        listed,
                        folder,
                        &suffixes[index],
                        cover,
                    ));
                }
                let Some(done) = running.next().await else {
                    break;
                };
                let Some((track_id, title, result)) = done else {
                    continue;
                };
                match result {
                    Ok(TrackEnd::Written) => outcome.written(),
                    Ok(TrackEnd::AlreadyThere) => outcome.already_there(),
                    Ok(TrackEnd::LeftAlone) => outcome.unavailable(),
                    Err(JobError::Track(error)) => {
                        let error = error.to_string();
                        job.log(LogEvent::TrackFailed {
                            track_id,
                            error: error.clone(),
                        });
                        outcome.failed(track_id, title, error);
                    }
                    Err(other) => {
                        // What follows is the others stopping, not another cause
                        ended.get_or_insert(other);
                        stop.cancel();
                        continue;
                    }
                }
                finished += 1;
                job.reporter.overall(job.scope.map(share(finished, total)));
                job.reporter.outcome(&outcome);
            }
        }

        self.outcome = outcome;
        if let Some(error) = ended {
            return Err(error);
        }
        self.check_cancelled()?;
        Ok(skipped.load(Ordering::SeqCst))
    }

    /// Whether at least one track of the album will be downloaded: one that is wanted and whose file
    /// is not in place, or any wanted one when files in place are not left alone.
    fn has_a_track_to_fetch(&self, album: &Album, tracks: &[Track], folder: &Path) -> bool {
        let mut wanted = tracks.iter().filter(|track| !self.excluded(track.id));
        if self.settings.advanced.duplicates != DuplicateMode::Skip {
            return wanted.next().is_some();
        }
        let namer = self.namer();
        let suffixes = self.same_name_suffixes(album, tracks, folder);
        tracks
            .iter()
            .zip(&suffixes)
            .filter(|(track, _)| !self.excluded(track.id))
            .any(|(track, suffix)| {
                !self.settings.download.holds(&namer.track_path(
                    folder,
                    DownloadKind::Album,
                    album,
                    track,
                    None,
                    suffix,
                ))
            })
    }

    /// What each track of the album adds to the name of its file so that no two tracks share one:
    /// nothing, or its id for a track whose name is already taken by an earlier one.
    ///
    /// Two tracks get the same name when the templates do not tell them apart: no disc folder on a
    /// release of several discs, a file name without the track number. The second would otherwise
    /// find "its" file in place and be skipped, without a word, for ever.
    fn same_name_suffixes(&self, album: &Album, tracks: &[Track], folder: &Path) -> Vec<String> {
        let namer = self.namer();
        let mut taken = HashSet::new();
        tracks
            .iter()
            .map(|track| {
                let plain = namer.track_path(folder, DownloadKind::Album, album, track, None, "");
                // Compared the way the least strict filesystem would: without regard to case
                if taken.insert(plain.to_string_lossy().to_lowercase()) {
                    String::new()
                } else {
                    format!(" ({})", track.id)
                }
            })
            .collect()
    }

    /// A track of an album that downloads beside others: `None` when it was left alone (skipped,
    /// not wanted, or the item has stopped), else its id, its title and how it went.
    async fn one_track(
        &self,
        slot: TrackSlot<'_>,
        album: &Album,
        listed: &Track,
        folder: &Path,
        suffix: &str,
        cover: Option<&Vec<u8>>,
    ) -> Option<(u64, String, Result<TrackEnd, JobError>)> {
        if slot.stop.is_cancelled() || slot.skipped.load(Ordering::SeqCst) {
            return None;
        }
        if self.take_skip() {
            slot.skipped.store(true, Ordering::SeqCst);
            self.log(LogEvent::AlbumSkipped);
            return None;
        }
        let title = track_title(listed);
        let position = slot.index + 1;
        self.reporter.track_started(StepTrack {
            title: title.clone(),
            index: position,
            total: slot.total,
        });
        let reporter = TrackReporter {
            base: self.reporter.as_ref(),
            index: position,
        };
        let context = self.context_for(&reporter, slot.stop);
        let result = self
            .album_track(&context, album, listed, folder, suffix, cover)
            .await;
        self.reporter.track_ended(position);
        Some((listed.id, title, result))
    }

    /// One track of an album, from the page of the album.
    async fn album_track(
        &self,
        context: &Context<'_>,
        album: &Album,
        listed: &Track,
        folder: &Path,
        suffix: &str,
        cover: Option<&Vec<u8>>,
    ) -> Result<TrackEnd, JobError> {
        // A track already in place is found from the listing of the album, without asking Qobuz for
        // the track itself: going through an album again costs one request, not one per track
        if self.settings.advanced.duplicates == DuplicateMode::Skip {
            let wanted =
                self.namer()
                    .track_path(folder, DownloadKind::Album, album, listed, None, suffix);
            if self.settings.download.holds(&wanted) {
                self.log(LogEvent::FileExists {
                    number: listed.track_number,
                });
                return Ok(TrackEnd::AlreadyThere);
            }
        }

        let fetched;
        let track = if listed.has_full_details() {
            self.wait_for_track().await?;
            listed
        } else {
            let Some(track) = self.track_info(listed.id).await? else {
                self.log(LogEvent::TrackUnavailable {
                    number: listed.track_number,
                });
                return Ok(TrackEnd::LeftAlone);
            };
            fetched = track;
            &fetched
        };
        if !track.is_streamable() && self.settings.advanced.streamable_check {
            self.log(LogEvent::TrackNotStreamable {
                number: track.track_number,
            });
            return Ok(TrackEnd::LeftAlone);
        }

        let result = context
            .download_track(&TrackRequest {
                kind: DownloadKind::Album,
                album,
                track,
                folder,
                playlist: None,
                suffix,
                cover: cover.map(Vec::as_slice),
            })
            .await?;
        self.hold(result.saved);
        Ok(if result.already_existed {
            TrackEnd::AlreadyThere
        } else {
            TrackEnd::Written
        })
    }

    /// Downloads one track on its own, into the folder of its album.
    pub(super) async fn single_track(&mut self, track_id: u64) -> Result<(), JobError> {
        self.wait_before_track().await?;
        let Some(track) = self.track_info(track_id).await? else {
            self.log(LogEvent::TrackNotFound);
            self.outcome
                .failed(track_id, track_id.to_string(), "Track not found");
            self.outcome_changed();
            return Ok(());
        };
        let title = track_title(&track);
        self.step(
            0,
            1,
            Some(StepTrack {
                title: title.clone(),
                index: 1,
                total: 1,
            }),
        );

        let Some(listed) = track.album.as_ref() else {
            self.album_unavailable(&track, &title);
            return Ok(());
        };
        let album = self.cached_album(&listed.id).await?;
        self.reporter.album(Some(&album));
        self.reporter.named(
            &title,
            track
                .performer
                .as_ref()
                .and_then(|performer| performer.name.as_deref()),
            Some(album.image.thumbnail.as_str()),
        );

        let folder = self.folder(Some(&album), Some(&track), None).await?;
        let cover = self.cover(&folder, &album, true).await;
        let result = self
            .context()
            .download_track(&TrackRequest {
                kind: DownloadKind::Track,
                album: &album,
                track: &track,
                folder: &folder,
                playlist: None,
                suffix: "",
                cover: cover.as_deref().map(Vec::as_slice),
            })
            .await?;
        self.hold(result.saved);
        self.record(result.already_existed);
        self.settle(&folder).await
    }

    fn album_unavailable(&mut self, track: &Track, title: &str) {
        self.log(LogEvent::AlbumInfoUnavailable);
        self.outcome.failed(
            track.id,
            title,
            "The album of this track could not be found",
        );
        self.outcome_changed();
    }

    /// Counts a track that is in place: written now, or already there.
    pub(super) fn record(&mut self, already_existed: bool) {
        if already_existed {
            self.outcome.already_there();
        } else {
            self.outcome.written();
        }
        self.outcome_changed();
    }

    /// Notes a track that could not be downloaded, and goes on with the next one.
    pub(super) fn track_failed(&mut self, track_id: u64, title: &str, error: &str) {
        self.log(LogEvent::TrackFailed {
            track_id,
            error: error.to_owned(),
        });
        self.outcome.failed(track_id, title, error);
        self.outcome_changed();
    }

    /// Downloads a booklet or other bonus file next to the tracks. Never fails the album.
    async fn goody(&self, folder: &Path, album: &Album, goody: &Goody) {
        let Some(name) = goody_file_name(album, goody) else {
            return;
        };
        let target = folder.join(name);
        if self.settings.download.holds(&target) {
            self.log(LogEvent::GoodyExists);
            return;
        }
        let Some(url) = goody.url.as_deref() else {
            return;
        };

        self.log(LogEvent::GoodyFound);
        // A partial file never takes the name of the real one: it would be skipped next time
        let target = self.settings.download.staged(&target);
        let partial = target.with_extension("part");
        let result = self
            .env
            .fetcher
            .to_file(url, &partial, &self.cancel, |_| {})
            .await;
        let result = match result {
            Ok(_) => tokio::fs::rename(&partial, &target)
                .await
                .map_err(|error| error.to_string()),
            Err(error) => Err(error.to_string()),
        };
        match result {
            Ok(()) => self.log(LogEvent::Done),
            Err(error) => {
                let _ = tokio::fs::remove_file(&partial).await;
                self.log(LogEvent::GoodyFailed { error });
            }
        }
    }
}
