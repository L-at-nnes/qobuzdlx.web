use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use super::{Event, Inner, locked};
use crate::download::item::ItemKind;
use crate::download::log::LogEvent;
use crate::download::progress::{AlbumCard, Gate, ScheduledBreak, TrackProgress};
use crate::download::report::{Outcome, Reporter, StepTrack};
use crate::download::transfer::Update;
use crate::extensions::{self, TrackSaved};
use crate::qobuz::Album;
use crate::settings::LogDetail;

/// What the job of one item says, put where the interface reads it.
pub(super) struct ItemReporter {
    pub(super) inner: Arc<Inner>,
    pub(super) item_id: String,
    /// The level of detail when the item started: the log does not change halfway through.
    pub(super) detail: LogDetail,
    /// The folders that received a file, for the extensions told when the item ends.
    pub(super) folders: Mutex<BTreeSet<PathBuf>>,
    /// The tracks left alone and failed that the statistics already know of: what an item
    /// reports is a running total.
    pub(super) counted: Mutex<(u32, usize)>,
}

/// A track that has just started: nothing received yet.
fn started(track: StepTrack) -> TrackProgress {
    TrackProgress {
        title: track.title,
        index: track.index,
        total: track.total,
        percent: 0,
        bytes_per_second: 0,
    }
}

impl ItemReporter {
    /// Gives the item the name of what it turned out to be, when it only had its address to show
    /// and is of a kind that this thing names. A name the interface gave is never replaced.
    fn name_item(
        &self,
        kinds: &[ItemKind],
        name: &str,
        detail: Option<&str>,
        thumbnail: Option<&str>,
    ) {
        let named = {
            let mut state = locked(&self.inner.state);
            let Some(item) = state.queue.get_mut(&self.item_id) else {
                return;
            };
            if !kinds.contains(&item.kind) || item.label != item.url || name.trim().is_empty() {
                return;
            }
            name.clone_into(&mut item.label);
            if item.sub_label.is_none() {
                item.sub_label = detail.map(str::to_owned);
            }
            if item.thumbnail.is_none() {
                item.thumbnail = thumbnail.map(str::to_owned);
            }
            true
        };
        if named {
            self.inner.queue_changed();
        }
    }
}

impl Reporter for ItemReporter {
    fn log(&self, event: LogEvent) {
        self.inner.log_at(event, self.detail);
    }

    fn album(&self, album: Option<&Album>) {
        {
            let mut state = locked(&self.inner.state);
            state.progress.album = album.map(AlbumCard::from);
            self.inner.progress_changed(&mut state, true);
        }
        if let Some(card) = album.map(AlbumCard::from) {
            self.name_item(
                &[ItemKind::Album],
                &card.title,
                Some(&card.artist),
                album.map(|album| album.image.thumbnail.as_str()),
            );
        }
    }

    fn named(&self, name: &str, detail: Option<&str>, thumbnail: Option<&str>) {
        self.name_item(
            &[
                ItemKind::Playlist,
                ItemKind::Artist,
                ItemKind::Label,
                ItemKind::Track,
            ],
            name,
            detail,
            thumbnail,
        );
    }

    fn step(&self, percent: u8, track: Option<StepTrack>) {
        let mut state = locked(&self.inner.state);
        state.progress.percent = percent;
        state.progress.tracks = track.map(started).into_iter().collect();
        self.inner.progress_changed(&mut state, true);
    }

    fn overall(&self, percent: u8) {
        let mut state = locked(&self.inner.state);
        state.progress.percent = percent;
        self.inner.progress_changed(&mut state, true);
    }

    fn track_started(&self, track: StepTrack) {
        let mut state = locked(&self.inner.state);
        let tracks = &mut state.progress.tracks;
        tracks.retain(|known| known.index != track.index);
        tracks.push(started(track));
        tracks.sort_by_key(|known| known.index);
        self.inner.progress_changed(&mut state, true);
    }

    fn track_ended(&self, index: usize) {
        let mut state = locked(&self.inner.state);
        state.progress.tracks.retain(|known| known.index != index);
        self.inner.progress_changed(&mut state, true);
    }

    fn transfer(&self, update: Update) {
        // One track at a time: the one in progress
        let mut state = locked(&self.inner.state);
        if let Some(track) = state.progress.tracks.first_mut() {
            track.percent = update.percent;
            track.bytes_per_second = update.bytes_per_second;
        }
        let speed = state
            .progress
            .tracks
            .iter()
            .map(|known| known.bytes_per_second)
            .sum();
        self.inner.progress_changed(&mut state, false);
        drop(state);
        self.inner.count_transfer(speed);
    }

    fn track_transfer(&self, index: usize, update: Update) {
        let mut state = locked(&self.inner.state);
        if let Some(track) = state
            .progress
            .tracks
            .iter_mut()
            .find(|known| known.index == index)
        {
            track.percent = update.percent;
            track.bytes_per_second = update.bytes_per_second;
        }
        let speed = state
            .progress
            .tracks
            .iter()
            .map(|known| known.bytes_per_second)
            .sum();
        self.inner.progress_changed(&mut state, false);
        drop(state);
        self.inner.count_transfer(speed);
    }

    fn track_saved(&self, saved: TrackSaved) {
        let bytes = std::fs::metadata(&saved.path).map_or(0, |file| file.len());
        // A playlist counts as one album, whichever albums its tracks come from
        let playlist = {
            let mut state = locked(&self.inner.state);
            state.queue.get_mut(&self.item_id).and_then(|item| {
                item.bytes = item.bytes.saturating_add(bytes);
                (item.kind == ItemKind::Playlist).then(|| format!("playlist:{}", item.id))
            })
        };
        self.inner.count_saved(
            playlist.as_deref().unwrap_or(&saved.album_id),
            bytes,
            &saved.quality,
        );
        self.folders
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(PathBuf::from(&saved.folder));
        self.inner.extensions.emit(extensions::Event::TrackSaved {
            item_id: self.item_id.clone(),
            track: saved,
        });
    }

    fn break_pending(&self) -> bool {
        locked(&self.inner.quota)
            .condition(&self.inner.settings.rate_limit())
            .is_some()
    }

    fn break_due(&self) -> Option<ScheduledBreak> {
        self.inner.break_due()
    }

    fn resting(&self, break_for: Option<ScheduledBreak>) {
        self.inner.show_break(break_for);
    }

    fn gate(&self) -> Option<Gate> {
        self.inner.gate()
    }

    fn reserve_track(&self) -> Option<Gate> {
        use crate::download::progress::WaitReason;

        let limit = self.inner.settings.rate_limit().tracks_per_hour;
        locked(&self.inner.pace)
            .reserve(tokio::time::Instant::now(), limit)
            .map(|wait| Gate {
                reason: WaitReason::HourlyLimit,
                wait,
            })
    }

    fn holding(&self, gate: Option<Gate>) {
        self.inner.show_gate(gate);
    }

    fn outcome(&self, outcome: &Outcome) {
        {
            let mut counted = self
                .counted
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let skipped = outcome.skipped.saturating_sub(counted.0);
            let failed = outcome.failures.len().saturating_sub(counted.1);
            *counted = (
                outcome.skipped.max(counted.0),
                outcome.failures.len().max(counted.1),
            );
            self.inner
                .count_unwritten(skipped, u32::try_from(failed).unwrap_or(u32::MAX));
        }
        if let Some(item) = locked(&self.inner.state).queue.get_mut(&self.item_id) {
            outcome.write_to(item);
        }
        self.inner.emit(Event::Item(self.item_id.clone()));
    }
}
