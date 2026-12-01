use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use rand::RngExt;
use serde::{Deserialize, Serialize};

/// What a queue item downloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    Album,
    Track,
    Playlist,
    /// The whole discography of an artist.
    Artist,
    /// The whole catalogue of a label.
    Label,
    FavoriteAlbums,
    FavoriteTracks,
    FavoriteArtists,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemStatus {
    Pending,
    Running,
    Completed,
    Failed,
    Cancelled,
}

impl ItemStatus {
    #[must_use]
    pub const fn is_finished(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

/// A track that could not be downloaded, with Qobuz's reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailedTrack {
    pub track_id: u64,
    pub title: String,
    pub error: String,
}

/// A file written for a playlist: where it is, how long it plays and what players show for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaylistEntry {
    /// Position in the playlist, from 0.
    pub index: usize,
    pub file: PathBuf,
    pub duration_seconds: u32,
    pub title: String,
}

/// What the interface knows about an item before it is queued.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Display {
    pub label: Option<String>,
    pub sub_label: Option<String>,
    pub thumbnail: Option<String>,
}

/// One entry of the download queue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueItem {
    /// Stable identity, used by the interface to point at an item. Uniqueness is decided by `url`.
    pub id: String,
    /// The canonical `play.qobuz.com` address: it decides what counts as the same item.
    pub url: String,
    pub kind: ItemKind,
    /// The identifier Qobuz knows the thing by (an album id is text, the others are numbers).
    pub ref_id: String,
    pub label: String,
    pub sub_label: Option<String>,
    pub thumbnail: Option<String>,
    pub status: ItemStatus,
    pub error: Option<String>,
    /// Unix timestamps, in seconds.
    pub enqueued_at: u64,
    pub started_at: Option<u64>,
    pub finished_at: Option<u64>,
    /// Files written, files skipped (already there, unavailable) and tracks that failed.
    pub downloaded: u32,
    pub skipped: u32,
    #[serde(default)]
    pub already_there: u32,
    #[serde(default)]
    pub unavailable: u32,
    pub failures: Vec<FailedTrack>,
    /// What the files written weigh, in bytes: it tells how heavy an item of this kind usually is.
    #[serde(default)]
    pub bytes: u64,
    /// The files of a playlist already in place, kept from one "retry the failures" to the next so
    /// that the final `.m3u8` lists them all.
    pub playlist_entries: Vec<PlaylistEntry>,
    /// Set by "retry the failures": only these tracks are processed.
    pub only_track_ids: Option<BTreeSet<u64>>,
    /// The parts of an item made of several (a discography, a label, favourites) that could not be
    /// had and may be later: an album by its id, an artist among favourites as `artist:<id>`.
    #[serde(default)]
    pub left_out: Vec<String>,
    /// Set by "retry the failures" for such an item: only these parts are processed again.
    #[serde(default)]
    pub only_parts: Option<BTreeSet<String>>,
}

pub(super) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

impl QueueItem {
    #[must_use]
    pub fn new(url: String, kind: ItemKind, ref_id: String, display: Display) -> Self {
        let label = display.label.filter(|label| !label.trim().is_empty());
        Self {
            // 64 bits: with 32, a queue of a hundred thousand items held a few pairs of items with
            // the same id, and what was meant for one (ending, removing) reached the other
            id: format!("{:016x}", rand::rng().random::<u64>()),
            label: label.unwrap_or_else(|| url.clone()),
            url,
            kind,
            ref_id,
            sub_label: display.sub_label,
            thumbnail: display.thumbnail,
            status: ItemStatus::Pending,
            error: None,
            enqueued_at: now(),
            started_at: None,
            finished_at: None,
            downloaded: 0,
            skipped: 0,
            already_there: 0,
            unavailable: 0,
            failures: Vec::new(),
            bytes: 0,
            playlist_entries: Vec::new(),
            only_track_ids: None,
            left_out: Vec::new(),
            only_parts: None,
        }
    }

    #[must_use]
    pub const fn is_finished(&self) -> bool {
        self.status.is_finished()
    }

    /// Whether the queue may drop the item once it holds enough finished ones: it ended, and nothing
    /// about it is left to retry. An item that failed, or that left tracks behind, is kept.
    #[must_use]
    pub fn can_be_forgotten(&self) -> bool {
        self.is_finished() && self.status != ItemStatus::Failed && self.failures.is_empty()
    }

    /// Whether something of the item is left to try again: it failed, or it ended with tracks that
    /// did. An item the user cancelled is left alone.
    #[must_use]
    pub fn is_to_retry(&self) -> bool {
        self.status == ItemStatus::Failed
            || (self.status == ItemStatus::Completed && !self.failures.is_empty())
    }

    /// Forgets what was counted, before the whole item is processed again.
    pub fn reset_outcome(&mut self) {
        self.downloaded = 0;
        self.skipped = 0;
        self.already_there = 0;
        self.unavailable = 0;
        self.bytes = 0;
        self.failures.clear();
        self.playlist_entries.clear();
        self.only_track_ids = None;
        self.left_out.clear();
        self.only_parts = None;
    }

    /// Makes a running item wait again, to be processed from the start.
    pub(super) fn put_back(&mut self) {
        self.status = ItemStatus::Pending;
        self.started_at = None;
        // A whole item restarts from scratch: what it had counted would be counted twice. A
        // "retry the failures" pass keeps its earlier outcome, which its own counters build on.
        if self.only_track_ids.is_none() && self.only_parts.is_none() {
            self.reset_outcome();
        }
    }

    /// Makes a finished item wait again for what failed in it only: the tracks that failed, or the
    /// albums that were left out. It keeps what it had already achieved, which its counters and
    /// playlist files build on.
    ///
    /// Two things cannot be told apart from what is kept, and are processed from the start instead
    /// (what is already on the disk costs one request per album): an item that failed whole, which
    /// stopped before it had gone through everything, and one that has both failed tracks and
    /// albums left out, which no single filter can describe.
    pub(super) fn requeue_failures(&mut self) {
        let whole = self.status == ItemStatus::Failed && self.left_out.is_empty();
        let both = !self.failures.is_empty() && !self.left_out.is_empty();
        if whole || both {
            self.reset_outcome();
        } else if self.left_out.is_empty() {
            self.only_track_ids = Some(
                self.failures
                    .iter()
                    .map(|failure| failure.track_id)
                    .collect(),
            );
            self.failures.clear();
        } else {
            self.only_parts = Some(self.left_out.drain(..).collect());
        }
        self.requeue();
    }

    /// Processes a finished item again from scratch because its address was asked for again, with
    /// what the interface now knows of it.
    pub(super) fn queue_again(&mut self, display: Display) {
        self.reset_outcome();
        self.requeue();
        if let Some(label) = display.label.filter(|label| !label.trim().is_empty()) {
            self.label = label;
        }
        if display.sub_label.is_some() {
            self.sub_label = display.sub_label;
        }
        if display.thumbnail.is_some() {
            self.thumbnail = display.thumbnail;
        }
    }

    /// Puts the item back at the start of its life, as if it had just been queued.
    pub(super) fn requeue(&mut self) {
        self.status = ItemStatus::Pending;
        self.error = None;
        self.started_at = None;
        self.finished_at = None;
        self.enqueued_at = now();
    }
}
