use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::item::{Display, ItemKind, ItemStatus, QueueItem, now};
use super::url::QobuzUrl;

/// What queuing an address did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Enqueued {
    /// A new item.
    Added,
    /// The address had been processed already: the item went back to the end of the queue.
    Requeued,
    /// The address is waiting or running: nothing was done.
    AlreadyQueued,
}

/// How many items that ended well are kept. The oldest go first; waiting and running items never do,
/// and neither does an item that failed or left tracks behind: it stays until it is retried and
/// succeeds, or is removed by hand. Without a bound, a queue that processes thousands of albums
/// would hold, show and save all of them.
pub const MAX_FINISHED: usize = 500;

/// What queuing several addresses at once did, counted by outcome.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EnqueuedCounts {
    pub added: u32,
    pub requeued: u32,
    pub already_queued: u32,
}

/// How much of the queue a listener asks to be given: the queue can hold many thousands of waiting
/// items, and a page shows a hundred of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    /// How many waiting items, from the first one.
    pub pending: usize,
    /// How many finished items, the latest ones.
    pub finished: usize,
}

impl Window {
    /// Everything.
    pub const ALL: Self = Self {
        pending: usize::MAX,
        finished: usize::MAX,
    };
}

impl Default for Window {
    fn default() -> Self {
        Self {
            pending: 100,
            finished: 20,
        }
    }
}

/// How many items the queue holds, by what they are doing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub pending: usize,
    pub running: usize,
    pub finished: usize,
    /// Among the finished ones, those with something left to try again: they failed, or ended with
    /// tracks that did.
    pub failed: usize,
}

/// What a finished album cost, for guessing what the next ones will.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sample {
    pub downloaded: u32,
    pub skipped: u32,
    /// From its start to its end, when both are known.
    pub seconds: Option<u64>,
    pub bytes: u64,
}

/// What is waiting, as far as its size can be guessed: an album is an album, a discography is not.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Work {
    pub albums: usize,
    pub tracks: usize,
    /// Items that give no idea of their size (artists, labels, playlists, favourites).
    pub uncounted: usize,
}

/// The finished albums looked at to guess the cost of the next ones.
const HISTORY: usize = 200;

/// What a finished album cost, under the id of its item: when the item is done again, the new figures
/// replace the old ones instead of being counted next to them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recorded {
    id: String,
    #[serde(flatten)]
    sample: Sample,
}

/// A part of the queue, with what the rest of it comes to.
#[derive(Debug, Clone, Default)]
pub struct View {
    /// The waiting items asked for, the one running, and the finished items asked for, in the order
    /// of the queue.
    pub items: Vec<QueueItem>,
    pub hidden_pending: usize,
    pub hidden_finished: usize,
    pub counts: Counts,
    pub history: Vec<Sample>,
    pub work: Work,
}

/// What an address stands for in the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UrlState {
    Queued,
    Done,
}

/// The download queue and the rules that govern it. Pure data: the worker and the locking live in
/// the manager.
#[derive(Debug, Clone, Default)]
pub struct Queue {
    items: Vec<QueueItem>,
    /// What the latest finished albums cost, oldest first. Kept apart from the items: clearing the
    /// finished ones, or the bound on them, must not make the estimate forget what it learned.
    history: Vec<Recorded>,
}

impl Queue {
    #[must_use]
    pub fn new(items: Vec<QueueItem>) -> Self {
        let mut queue = Self {
            items,
            history: Vec::new(),
        };
        for index in 0..queue.items.len() {
            queue.record(index);
        }
        queue.forget_old_finished();
        queue
    }

    /// The cost of the latest finished albums, as it is saved.
    #[must_use]
    pub fn history(&self) -> &[Recorded] {
        &self.history
    }

    /// Takes back a saved history: it holds what the items that were cleared since had cost, and the
    /// ones the queue still holds are the newer.
    pub fn restore_history(&mut self, saved: Vec<Recorded>) {
        let current = std::mem::replace(&mut self.history, saved);
        for recorded in current {
            self.remember(recorded);
        }
    }

    fn remember(&mut self, recorded: Recorded) {
        self.history.retain(|known| known.id != recorded.id);
        self.history.push(recorded);
        let excess = self.history.len().saturating_sub(HISTORY);
        self.history.drain(..excess);
    }

    /// Notes what the item at `index` cost, if it is an album that ended well and did something.
    fn record(&mut self, index: usize) {
        let item = &self.items[index];
        if item.kind != ItemKind::Album
            || item.status != ItemStatus::Completed
            || item.downloaded + item.skipped == 0
        {
            return;
        }
        let sample = Sample {
            downloaded: item.downloaded,
            skipped: item.skipped,
            seconds: item
                .started_at
                .zip(item.finished_at)
                .map(|(start, end)| end.saturating_sub(start)),
            bytes: item.bytes,
        };
        let id = item.id.clone();
        self.remember(Recorded { id, sample });
    }

    /// Drops the oldest items that ended well beyond `MAX_FINISHED`.
    fn forget_old_finished(&mut self) {
        let mut excess = self
            .items
            .iter()
            .filter(|item| item.can_be_forgotten())
            .count()
            .saturating_sub(MAX_FINISHED);
        if excess == 0 {
            return;
        }
        self.items.retain(|item| {
            if excess > 0 && item.can_be_forgotten() {
                excess -= 1;
                return false;
            }
            true
        });
    }

    #[must_use]
    pub fn items(&self) -> &[QueueItem] {
        &self.items
    }

    #[must_use]
    pub fn get(&self, id: &str) -> Option<&QueueItem> {
        self.items.iter().find(|item| item.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut QueueItem> {
        self.items.iter_mut().find(|item| item.id == id)
    }

    fn position_of_url(&self, url: &str) -> Option<usize> {
        self.items
            .iter()
            .position(|item| item.url.eq_ignore_ascii_case(url))
    }

    /// Adds an address to the queue. An address that is already waiting or running is not added
    /// twice; one that was processed is put back at the end rather than duplicated, so that an
    /// address is never in the queue more than once.
    pub fn enqueue(
        &mut self,
        url: &str,
        kind: ItemKind,
        ref_id: &str,
        display: Display,
    ) -> Enqueued {
        let Some(position) = self.position_of_url(url) else {
            self.items.push(QueueItem::new(
                url.to_owned(),
                kind,
                ref_id.to_owned(),
                display,
            ));
            return Enqueued::Added;
        };

        if !self.items[position].is_finished() {
            return Enqueued::AlreadyQueued;
        }

        let mut item = self.items.remove(position);
        item.queue_again(display);
        self.items.push(item);
        Enqueued::Requeued
    }

    /// Adds several addresses, in order. The same as calling `enqueue` for each, without looking
    /// through the whole queue for each: a list of thousands of addresses is added at once, and a
    /// list that is already in the queue (the same file imported again) is recognised as fast.
    pub fn enqueue_many(
        &mut self,
        wanted: impl IntoIterator<Item = (QobuzUrl, Display)>,
    ) -> EnqueuedCounts {
        /// What an address of the batch puts at the end of the queue.
        // Each is made and taken once: boxing the item would cost an allocation per address
        #[allow(clippy::large_enum_variant)]
        enum Entry {
            New(QueueItem),
            /// A finished item, by its address in lower case, to process again.
            Again(String, Display),
        }

        // Each address of the queue, and whether its item is finished: looked up, not looked for
        let mut known: HashMap<String, bool> = self
            .items
            .iter()
            .map(|item| (item.url.to_ascii_lowercase(), item.is_finished()))
            .collect();
        let mut counts = EnqueuedCounts::default();
        let mut entries = Vec::new();
        for (address, display) in wanted {
            let key = address.canonical.to_ascii_lowercase();
            match known.get(&key).copied() {
                None => {
                    known.insert(key, false);
                    entries.push(Entry::New(QueueItem::new(
                        address.canonical,
                        address.kind,
                        address.ref_id,
                        display,
                    )));
                    counts.added += 1;
                }
                // Waiting or running, or already asked for earlier in this batch
                Some(false) => counts.already_queued += 1,
                Some(true) => {
                    known.insert(key.clone(), false);
                    entries.push(Entry::Again(key, display));
                    counts.requeued += 1;
                }
            }
        }

        // The finished items asked for again leave their place in one pass over the queue
        let mut again: HashMap<String, QueueItem> = HashMap::new();
        if counts.requeued > 0 {
            let asked: HashSet<&str> = entries
                .iter()
                .filter_map(|entry| match entry {
                    Entry::Again(key, _) => Some(key.as_str()),
                    Entry::New(_) => None,
                })
                .collect();
            let (taken, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.items)
                .into_iter()
                .partition(|item| {
                    item.is_finished() && asked.contains(item.url.to_ascii_lowercase().as_str())
                });
            self.items = kept;
            again = taken
                .into_iter()
                .map(|item| (item.url.to_ascii_lowercase(), item))
                .collect();
        }

        for entry in entries {
            match entry {
                Entry::New(item) => self.items.push(item),
                Entry::Again(key, display) => {
                    if let Some(mut item) = again.remove(&key) {
                        item.queue_again(display);
                        self.items.push(item);
                    }
                }
            }
        }
        counts
    }

    /// Takes the first waiting item and marks it as running.
    pub fn start_next(&mut self) -> Option<QueueItem> {
        let item = self
            .items
            .iter_mut()
            .find(|item| item.status == ItemStatus::Pending)?;
        item.status = ItemStatus::Running;
        item.started_at = Some(now());
        Some(item.clone())
    }

    /// Whether something is waiting to be processed.
    #[must_use]
    pub fn has_pending(&self) -> bool {
        self.items
            .iter()
            .any(|item| item.status == ItemStatus::Pending)
    }

    /// Ends an item with the given status.
    pub fn finish(&mut self, id: &str, status: ItemStatus, error: Option<String>) {
        if let Some(item) = self.get_mut(id) {
            item.status = status;
            item.error = error;
            if status.is_finished() {
                item.finished_at = Some(now());
            }
        }
        if let Some(index) = self.items.iter().position(|item| item.id == id) {
            self.record(index);
        }
        self.forget_old_finished();
    }

    /// Puts back to waiting an item that was running when the process stopped.
    pub fn interrupt_running(&mut self) {
        for item in self
            .items
            .iter_mut()
            .filter(|item| item.status == ItemStatus::Running)
        {
            item.put_back();
        }
    }

    /// Puts back to waiting the running item `id`, which keeps its place: it is the next to start.
    /// For an item that could not go on through no fault of its own (signed out, paused).
    pub fn suspend(&mut self, id: &str) {
        if let Some(item) = self
            .items
            .iter_mut()
            .find(|item| item.id == id && item.status == ItemStatus::Running)
        {
            item.put_back();
        }
    }

    /// Removes an item that is not running: that one has to be cancelled first.
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.items.len();
        self.items
            .retain(|item| !(item.id == id && item.status != ItemStatus::Running));
        self.items.len() != before
    }

    /// Removes what is waiting. The item that runs goes to the end, unlike with a cancel.
    pub fn clear_pending(&mut self) -> bool {
        let before = self.items.len();
        self.items.retain(|item| item.status != ItemStatus::Pending);
        self.items.len() != before
    }

    pub fn clear_finished(&mut self) -> bool {
        let before = self.items.len();
        self.items.retain(|item| !item.is_finished());
        self.items.len() != before
    }

    /// Moves a waiting item up (`-1`) or down (`+1`), past other waiting items only: finished items
    /// and the one that runs keep their place, otherwise the order shown would jump for no visible
    /// reason.
    pub fn move_item(&mut self, id: &str, direction: isize) -> bool {
        let Some(from) = self.items.iter().position(|item| item.id == id) else {
            return false;
        };
        if self.items[from].status != ItemStatus::Pending {
            return false;
        }

        let mut target = from.checked_add_signed(direction);
        while let Some(index) = target {
            match self.items.get(index) {
                Some(item) if item.status == ItemStatus::Pending => {
                    self.items.swap(from, index);
                    return true;
                }
                Some(_) => target = index.checked_add_signed(direction),
                None => return false,
            }
        }
        false
    }

    /// Processes a finished item again, from scratch.
    pub fn retry(&mut self, id: &str) -> bool {
        let Some(position) = self
            .items
            .iter()
            .position(|item| item.id == id && item.is_finished())
        else {
            return false;
        };
        let mut item = self.items.remove(position);
        item.reset_outcome();
        item.requeue();
        self.items.push(item);
        true
    }

    /// Processes again only the tracks of a finished item that failed. The item keeps what it had
    /// already achieved: its counters and playlist files build on it.
    pub fn retry_failures(&mut self, id: &str) -> bool {
        let Some(position) = self.items.iter().position(|item| {
            item.id == id
                && item.is_finished()
                && (!item.failures.is_empty() || !item.left_out.is_empty())
        }) else {
            return false;
        };

        let mut item = self.items.remove(position);
        item.requeue_failures();
        self.items.push(item);
        true
    }

    /// Tries again everything that has something left to try, each item for what failed in it only
    /// where that can be told (see `QueueItem::requeue_failures`). They go to the end of the queue in
    /// the order they had. Returns how many there were.
    pub fn retry_all_failed(&mut self) -> usize {
        let (mut again, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.items)
            .into_iter()
            .partition(QueueItem::is_to_retry);
        self.items = kept;
        for item in &mut again {
            item.requeue_failures();
        }
        let count = again.len();
        self.items.extend(again);
        count
    }

    /// A part of the queue and what the whole of it comes to, in one go through it.
    #[must_use]
    pub fn view(&self, window: Window) -> View {
        let mut counts = Counts::default();
        let mut work = Work::default();
        for item in &self.items {
            match item.status {
                ItemStatus::Pending => {
                    counts.pending += 1;
                    match item.kind {
                        ItemKind::Album => work.albums += 1,
                        ItemKind::Track => work.tracks += 1,
                        _ => work.uncounted += 1,
                    }
                }
                ItemStatus::Running => counts.running += 1,
                _ => {
                    counts.finished += 1;
                    if item.is_to_retry() {
                        counts.failed += 1;
                    }
                }
            }
        }

        let skipped_finished = counts.finished.saturating_sub(window.finished);
        let (mut pending_seen, mut finished_seen) = (0, 0);
        let items = self
            .items
            .iter()
            .filter(|item| match item.status {
                ItemStatus::Running => true,
                ItemStatus::Pending => {
                    pending_seen += 1;
                    pending_seen <= window.pending
                }
                _ => {
                    finished_seen += 1;
                    finished_seen > skipped_finished
                }
            })
            .cloned()
            .collect();

        let history = self
            .history
            .iter()
            .map(|recorded| recorded.sample)
            .collect();

        View {
            items,
            hidden_pending: counts.pending.saturating_sub(window.pending),
            hidden_finished: skipped_finished,
            counts,
            history,
            work,
        }
    }

    /// What each of these addresses stands for: waiting or running, or downloaded. The others are
    /// not in the answer.
    #[must_use]
    pub fn states(&self, urls: &[String]) -> HashMap<String, UrlState> {
        let wanted: HashSet<String> = urls.iter().map(|url| url.to_ascii_lowercase()).collect();
        let mut states: HashMap<String, UrlState> = HashMap::new();
        for item in &self.items {
            let url = item.url.to_ascii_lowercase();
            if !wanted.contains(&url) {
                continue;
            }
            if !item.is_finished() {
                states.insert(url, UrlState::Queued);
            } else if item.status == ItemStatus::Completed {
                states.entry(url).or_insert(UrlState::Done);
            }
        }
        states
    }

    /// Items that are waiting or running: what the badge of the menu counts.
    #[must_use]
    pub fn remaining(&self) -> usize {
        self.items.iter().filter(|item| !item.is_finished()).count()
    }

    /// Whether the address is waiting or running.
    #[must_use]
    pub fn is_active(&self, url: &str) -> bool {
        self.items
            .iter()
            .any(|item| item.url.eq_ignore_ascii_case(url) && !item.is_finished())
    }

    /// Whether the address was downloaded successfully.
    #[must_use]
    pub fn is_done(&self, url: &str) -> bool {
        self.items
            .iter()
            .any(|item| item.url.eq_ignore_ascii_case(url) && item.status == ItemStatus::Completed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::download::item::FailedTrack;

    fn queue_with(urls: &[&str]) -> Queue {
        let mut queue = Queue::default();
        for url in urls {
            queue.enqueue(url, ItemKind::Album, "x", Display::default());
        }
        queue
    }

    fn id_of(queue: &Queue, url: &str) -> String {
        queue
            .items()
            .iter()
            .find(|item| item.url == url)
            .unwrap()
            .id
            .clone()
    }

    fn order(queue: &Queue) -> Vec<&str> {
        queue.items().iter().map(|item| item.url.as_str()).collect()
    }

    fn finished(queue: &mut Queue, url: &str, status: ItemStatus) -> String {
        let id = id_of(queue, url);
        queue.finish(&id, status, None);
        id
    }

    fn address(url: &str, kind: ItemKind, id: &str) -> QobuzUrl {
        QobuzUrl {
            canonical: url.to_owned(),
            kind,
            ref_id: id.to_owned(),
        }
    }

    #[test]
    fn a_suspended_item_waits_again_in_its_place_with_nothing_counted() {
        let mut queue = queue_with(&[
            "https://play.qobuz.com/album/a",
            "https://play.qobuz.com/album/b",
        ]);
        let running = queue.start_next().unwrap();
        queue.get_mut(&running.id).unwrap().downloaded = 3;

        queue.suspend(&running.id);

        assert_eq!(queue.items()[0].status, ItemStatus::Pending);
        assert_eq!(queue.items()[0].downloaded, 0);
        assert_eq!(queue.start_next().unwrap().id, running.id);
    }

    #[test]
    fn only_a_running_item_can_be_suspended() {
        let mut queue = queue_with(&["https://play.qobuz.com/album/a"]);
        let id = finished(
            &mut queue,
            "https://play.qobuz.com/album/a",
            ItemStatus::Completed,
        );

        queue.suspend(&id);

        assert_eq!(queue.get(&id).unwrap().status, ItemStatus::Completed);
    }

    #[test]
    fn only_the_most_recent_finished_items_stay_in_the_queue() {
        let mut queue = Queue::default();
        for number in 0..MAX_FINISHED + 3 {
            let url = format!("https://play.qobuz.com/album/a{number}");
            queue.enqueue(&url, ItemKind::Album, "x", Display::default());
            let id = id_of(&queue, &url);
            queue.finish(&id, ItemStatus::Completed, None);
        }
        queue.enqueue(
            "https://play.qobuz.com/album/waiting",
            ItemKind::Album,
            "w",
            Display::default(),
        );

        assert_eq!(queue.items().len(), MAX_FINISHED + 1);
        assert_eq!(queue.items()[0].url, "https://play.qobuz.com/album/a3");
        assert!(queue.has_pending());
    }

    #[test]
    fn an_item_that_failed_is_never_forgotten_until_it_succeeds() {
        let mut queue = Queue::default();
        let failed = "https://play.qobuz.com/album/failed";
        let incomplete = "https://play.qobuz.com/album/incomplete";
        queue.enqueue(failed, ItemKind::Album, "f", Display::default());
        queue.enqueue(incomplete, ItemKind::Album, "i", Display::default());
        let failed_id = finished(&mut queue, failed, ItemStatus::Failed);
        let incomplete_id = id_of(&queue, incomplete);
        queue
            .get_mut(&incomplete_id)
            .unwrap()
            .failures
            .push(FailedTrack {
                track_id: 7,
                title: "Track".into(),
                error: "restricted".into(),
            });
        queue.finish(&incomplete_id, ItemStatus::Completed, None);

        for number in 0..MAX_FINISHED + 10 {
            let url = format!("https://play.qobuz.com/album/a{number}");
            queue.enqueue(&url, ItemKind::Album, "x", Display::default());
            finished(&mut queue, &url, ItemStatus::Completed);
        }

        assert!(queue.get(&failed_id).is_some(), "a failure is kept");
        assert!(
            queue.get(&incomplete_id).is_some(),
            "so is an item that left tracks behind"
        );
        assert_eq!(queue.items().len(), MAX_FINISHED + 2);

        // Retried, and well this time: it is an item like the others again
        assert!(queue.retry(&failed_id));
        queue.finish(&failed_id, ItemStatus::Completed, None);
        for number in 0..MAX_FINISHED {
            let url = format!("https://play.qobuz.com/album/b{number}");
            queue.enqueue(&url, ItemKind::Album, "x", Display::default());
            finished(&mut queue, &url, ItemStatus::Completed);
        }
        assert!(queue.get(&failed_id).is_none(), "forgotten once it is done");
        assert!(queue.get(&incomplete_id).is_some());
    }

    /// A finished item with what it kept of how it went.
    fn ended(
        queue: &mut Queue,
        url: &str,
        status: ItemStatus,
        left_out: &[&str],
        failed_tracks: &[u64],
    ) -> String {
        let id = id_of(queue, url);
        let item = queue.get_mut(&id).unwrap();
        item.downloaded = 5;
        item.left_out = left_out.iter().map(|part| (*part).to_owned()).collect();
        item.failures = failed_tracks
            .iter()
            .map(|track_id| FailedTrack {
                track_id: *track_id,
                title: "Track".into(),
                error: "restricted".into(),
            })
            .collect();
        queue.finish(&id, status, None);
        id
    }

    #[test]
    fn an_item_with_albums_left_out_is_tried_again_for_those_albums_only() {
        let mut queue = queue_with(&["a"]);
        let id = ended(&mut queue, "a", ItemStatus::Failed, &["x", "artist:7"], &[]);

        assert!(queue.retry_failures(&id));

        let item = queue.get(&id).unwrap();
        assert_eq!(item.status, ItemStatus::Pending);
        assert_eq!(
            item.only_parts,
            Some(std::collections::BTreeSet::from([
                "x".to_owned(),
                "artist:7".to_owned()
            ]))
        );
        assert_eq!(item.only_track_ids, None);
        assert!(
            item.left_out.is_empty(),
            "what is asked again is not left out"
        );
        assert_eq!(item.downloaded, 5, "what it achieved is kept");
    }

    #[test]
    fn an_item_that_failed_whole_or_in_two_ways_is_processed_from_the_start() {
        let mut queue = queue_with(&["whole", "both"]);
        // Stopped on an error before it had gone through everything
        let whole = ended(&mut queue, "whole", ItemStatus::Failed, &[], &[3]);
        // Albums left out, and tracks failed in the others: no single filter says both
        let both = ended(&mut queue, "both", ItemStatus::Failed, &["x"], &[3]);

        assert_eq!(queue.retry_all_failed(), 2);

        for id in [whole, both] {
            let item = queue.get(&id).unwrap();
            assert_eq!(item.status, ItemStatus::Pending);
            assert_eq!(
                (&item.only_parts, &item.only_track_ids, item.downloaded),
                (&None, &None, 0),
                "{id}"
            );
            assert!(item.failures.is_empty() && item.left_out.is_empty());
        }
    }

    #[test]
    fn an_item_that_left_albums_out_is_kept_and_counted_as_to_retry() {
        let mut queue = queue_with(&["a"]);
        let id = ended(&mut queue, "a", ItemStatus::Failed, &["x"], &[]);
        for number in 0..MAX_FINISHED + 5 {
            let url = format!("https://play.qobuz.com/album/n{number}");
            queue.enqueue(&url, ItemKind::Album, "x", Display::default());
            finished(&mut queue, &url, ItemStatus::Completed);
        }

        assert!(queue.get(&id).is_some());
        assert_eq!(queue.view(Window::ALL).counts.failed, 1);
    }

    #[test]
    fn a_queue_saved_before_albums_were_remembered_still_loads() {
        let item = QueueItem::new(
            "https://play.qobuz.com/album/a".into(),
            ItemKind::Album,
            "a".into(),
            Display::default(),
        );
        let mut saved = serde_json::to_value(&item).unwrap();
        let fields = saved.as_object_mut().unwrap();
        fields.remove("left_out");
        fields.remove("only_parts");

        let loaded: QueueItem = serde_json::from_value(saved).unwrap();

        assert!(loaded.left_out.is_empty());
        assert_eq!(loaded.only_parts, None);
    }

    #[test]
    fn everything_that_failed_is_tried_again_at_once_each_in_its_own_way() {
        let mut queue = queue_with(&["failed", "incomplete", "done", "cancelled", "waiting"]);
        let failed = finished(&mut queue, "failed", ItemStatus::Failed);
        let incomplete = id_of(&queue, "incomplete");
        {
            let item = queue.get_mut(&incomplete).unwrap();
            item.downloaded = 9;
            item.failures.push(FailedTrack {
                track_id: 7,
                title: "Track".into(),
                error: "restricted".into(),
            });
        }
        queue.finish(&incomplete, ItemStatus::Completed, None);
        finished(&mut queue, "done", ItemStatus::Completed);
        finished(&mut queue, "cancelled", ItemStatus::Cancelled);
        assert_eq!(queue.view(Window::ALL).counts.failed, 2);

        assert_eq!(queue.retry_all_failed(), 2);

        assert_eq!(
            order(&queue),
            ["done", "cancelled", "waiting", "failed", "incomplete"]
        );
        let whole = queue.get(&failed).unwrap();
        assert_eq!(
            (whole.status, whole.error.as_deref(), &whole.only_track_ids),
            (ItemStatus::Pending, None, &None)
        );
        let partial = queue.get(&incomplete).unwrap();
        assert_eq!(partial.status, ItemStatus::Pending);
        assert_eq!(partial.downloaded, 9, "what it achieved is kept");
        assert_eq!(
            partial.only_track_ids,
            Some(std::collections::BTreeSet::from([7]))
        );
        assert_eq!(queue.view(Window::ALL).counts.failed, 0);
        assert_eq!(queue.retry_all_failed(), 0, "nothing left to try again");
    }

    #[test]
    fn no_two_items_of_a_very_long_queue_share_an_id() {
        let mut ids = HashSet::new();
        for number in 0..200_000 {
            let item = QueueItem::new(
                format!("https://play.qobuz.com/album/{number}"),
                ItemKind::Album,
                number.to_string(),
                Display::default(),
            );
            assert!(ids.insert(item.id), "an id came twice");
        }
    }

    #[test]
    fn many_addresses_are_added_in_order_and_counted() {
        let mut queue = queue_with(&["https://play.qobuz.com/album/old"]);
        let counts = queue.enqueue_many([
            (
                address("https://play.qobuz.com/album/a", ItemKind::Album, "a"),
                Display::default(),
            ),
            (
                address("https://play.qobuz.com/album/OLD", ItemKind::Album, "old"),
                Display::default(),
            ),
            (
                address("https://play.qobuz.com/album/b", ItemKind::Album, "b"),
                Display::default(),
            ),
            (
                address("https://play.qobuz.com/album/a", ItemKind::Album, "a"),
                Display::default(),
            ),
        ]);

        assert_eq!(
            counts,
            EnqueuedCounts {
                added: 2,
                requeued: 0,
                already_queued: 2
            }
        );
        let urls: Vec<_> = queue.items().iter().map(|item| item.url.as_str()).collect();
        assert_eq!(
            urls,
            [
                "https://play.qobuz.com/album/old",
                "https://play.qobuz.com/album/a",
                "https://play.qobuz.com/album/b"
            ]
        );
    }

    #[test]
    fn a_finished_address_in_a_batch_goes_back_to_the_end() {
        let mut queue = queue_with(&[
            "https://play.qobuz.com/album/done",
            "https://play.qobuz.com/album/other",
        ]);
        let id = id_of(&queue, "https://play.qobuz.com/album/done");
        queue.finish(&id, ItemStatus::Completed, None);

        let counts = queue.enqueue_many([(
            address("https://play.qobuz.com/album/done", ItemKind::Album, "done"),
            Display::default(),
        )]);

        assert_eq!(counts.requeued, 1);
        assert_eq!(
            queue.items().last().unwrap().url,
            "https://play.qobuz.com/album/done"
        );
        assert_eq!(queue.items().last().unwrap().status, ItemStatus::Pending);
    }

    #[test]
    fn a_batch_keeps_its_order_whether_an_address_is_new_or_asked_for_again() {
        let mut queue = queue_with(&[
            "https://play.qobuz.com/album/done1",
            "https://play.qobuz.com/album/waiting",
            "https://play.qobuz.com/album/done2",
        ]);
        for url in [
            "https://play.qobuz.com/album/done1",
            "https://play.qobuz.com/album/done2",
        ] {
            finished(&mut queue, url, ItemStatus::Completed);
        }
        let batch = |ids: &[&str]| -> Vec<(QobuzUrl, Display)> {
            ids.iter()
                .map(|id| {
                    (
                        address(
                            &format!("https://play.qobuz.com/album/{id}"),
                            ItemKind::Album,
                            id,
                        ),
                        Display {
                            label: Some((*id).to_uppercase()),
                            ..Display::default()
                        },
                    )
                })
                .collect()
        };

        let counts = queue.enqueue_many(batch(&["done2", "new", "waiting", "DONE1", "done2"]));

        assert_eq!(
            counts,
            EnqueuedCounts {
                added: 1,
                requeued: 2,
                already_queued: 2
            }
        );
        assert_eq!(
            order(&queue),
            [
                "https://play.qobuz.com/album/waiting",
                "https://play.qobuz.com/album/done2",
                "https://play.qobuz.com/album/new",
                "https://play.qobuz.com/album/done1",
            ]
        );
        assert!(
            queue
                .items()
                .iter()
                .all(|item| item.status == ItemStatus::Pending)
        );
        assert_eq!(queue.items()[1].label, "DONE2", "what is now known is kept");
    }

    #[test]
    fn a_long_list_imported_again_is_recognised_without_looking_for_each_address() {
        let list = |from: usize, to: usize| -> Vec<(QobuzUrl, Display)> {
            (from..to)
                .map(|number| {
                    (
                        address(
                            &format!("https://play.qobuz.com/album/a{number}"),
                            ItemKind::Album,
                            "x",
                        ),
                        Display::default(),
                    )
                })
                .collect()
        };
        let mut queue = Queue::default();
        queue.enqueue_many(list(0, 50_000));
        let started = std::time::Instant::now();

        let counts = queue.enqueue_many(list(0, 50_000));

        assert_eq!(counts.already_queued, 50_000);
        assert_eq!(queue.items().len(), 50_000);
        // Looking for each address in the queue took minutes here; this takes well under a second
        assert!(
            started.elapsed() < std::time::Duration::from_secs(20),
            "took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_new_address_is_added_waiting_with_its_address_as_label() {
        let mut queue = Queue::default();

        let result = queue.enqueue(
            "https://play.qobuz.com/album/a",
            ItemKind::Album,
            "a",
            Display::default(),
        );

        assert_eq!(result, Enqueued::Added);
        let item = &queue.items()[0];
        assert_eq!(
            (item.status, item.label.as_str()),
            (ItemStatus::Pending, "https://play.qobuz.com/album/a")
        );
    }

    #[test]
    fn what_the_interface_knows_about_an_item_is_kept() {
        let mut queue = Queue::default();
        let display = Display {
            label: Some("Kind of Blue".into()),
            sub_label: Some("Miles Davis".into()),
            thumbnail: Some("t.jpg".into()),
        };

        queue.enqueue("u", ItemKind::Album, "a", display);

        let item = &queue.items()[0];
        assert_eq!(
            (
                item.label.as_str(),
                item.sub_label.as_deref(),
                item.thumbnail.as_deref()
            ),
            ("Kind of Blue", Some("Miles Davis"), Some("t.jpg"))
        );
    }

    #[test]
    fn an_address_already_waiting_or_running_is_not_added_twice() {
        let mut queue = queue_with(&["u"]);

        assert_eq!(
            queue.enqueue("U", ItemKind::Album, "x", Display::default()),
            Enqueued::AlreadyQueued
        );
        queue.start_next();
        assert_eq!(
            queue.enqueue("u", ItemKind::Album, "x", Display::default()),
            Enqueued::AlreadyQueued
        );
        assert_eq!(queue.items().len(), 1);
    }

    #[test]
    fn a_processed_address_goes_back_to_the_end_with_a_clean_slate() {
        let mut queue = queue_with(&["a", "b"]);
        let id = finished(&mut queue, "a", ItemStatus::Failed);
        queue.get_mut(&id).unwrap().downloaded = 3;
        queue.get_mut(&id).unwrap().error = Some("boom".into());

        let result = queue.enqueue(
            "a",
            ItemKind::Album,
            "x",
            Display {
                label: Some("New name".into()),
                ..Display::default()
            },
        );

        assert_eq!(result, Enqueued::Requeued);
        assert_eq!(order(&queue), ["b", "a"]);
        let item = queue.get(&id).unwrap();
        assert_eq!(
            (
                item.status,
                item.downloaded,
                item.error.as_deref(),
                item.label.as_str()
            ),
            (ItemStatus::Pending, 0, None, "New name")
        );
    }

    #[test]
    fn items_start_in_the_order_they_were_queued() {
        let mut queue = queue_with(&["a", "b"]);

        assert_eq!(queue.start_next().unwrap().url, "a");
        assert_eq!(queue.start_next().unwrap().url, "b");
        assert!(queue.start_next().is_none());
        assert!(
            queue
                .items()
                .iter()
                .all(|item| item.status == ItemStatus::Running && item.started_at.is_some())
        );
    }

    #[test]
    fn finishing_an_item_records_when_and_why() {
        let mut queue = queue_with(&["a"]);
        let id = id_of(&queue, "a");

        queue.finish(&id, ItemStatus::Failed, Some("restricted".into()));

        let item = queue.get(&id).unwrap();
        assert_eq!(
            (item.status, item.error.as_deref()),
            (ItemStatus::Failed, Some("restricted"))
        );
        assert!(item.finished_at.is_some());
    }

    #[test]
    fn a_waiting_item_can_be_moved_past_other_waiting_items_only() {
        let mut queue = queue_with(&["a", "b", "c", "d"]);
        finished(&mut queue, "b", ItemStatus::Completed); // finished items keep their place

        let c = id_of(&queue, "c");
        assert!(queue.move_item(&c, -1));
        assert_eq!(order(&queue), ["c", "b", "a", "d"]);

        let d = id_of(&queue, "d");
        assert!(!queue.move_item(&d, 1), "nothing below the last one");
        let a = id_of(&queue, "a");
        assert!(queue.move_item(&a, 1));
        assert_eq!(order(&queue), ["c", "b", "d", "a"]);
    }

    #[test]
    fn only_a_waiting_item_can_be_moved() {
        let mut queue = queue_with(&["a", "b"]);
        let a = id_of(&queue, "a");
        queue.start_next();

        assert!(!queue.move_item(&a, 1));
        assert!(!queue.move_item("missing", 1));
    }

    #[test]
    fn the_running_item_cannot_be_removed_but_the_others_can() {
        let mut queue = queue_with(&["a", "b"]);
        let a = id_of(&queue, "a");
        let b = id_of(&queue, "b");
        queue.start_next();

        assert!(!queue.remove(&a));
        assert!(queue.remove(&b));
        assert_eq!(order(&queue), ["a"]);
    }

    #[test]
    fn clearing_removes_what_waits_or_what_finished() {
        let mut queue = queue_with(&["a", "b", "c"]);
        finished(&mut queue, "a", ItemStatus::Completed);
        queue.start_next(); // b runs

        assert!(queue.clear_pending());
        assert_eq!(order(&queue), ["a", "b"]);
        assert!(queue.clear_finished());
        assert_eq!(order(&queue), ["b"]);
        assert!(!queue.clear_finished());
    }

    #[test]
    fn a_retry_processes_a_finished_item_again_from_scratch() {
        let mut queue = queue_with(&["a", "b"]);
        let a = finished(&mut queue, "a", ItemStatus::Completed);
        queue.get_mut(&a).unwrap().downloaded = 5;

        assert!(queue.retry(&a));

        assert_eq!(order(&queue), ["b", "a"]);
        assert_eq!(
            (
                queue.get(&a).unwrap().status,
                queue.get(&a).unwrap().downloaded
            ),
            (ItemStatus::Pending, 0)
        );
        assert!(!queue.retry("missing"));
        assert!(!queue.retry(&a), "a waiting item is not retried");
    }

    #[test]
    fn retrying_the_failures_keeps_the_outcome_and_targets_the_failed_tracks() {
        let mut queue = queue_with(&["a"]);
        let a = finished(&mut queue, "a", ItemStatus::Completed);
        let item = queue.get_mut(&a).unwrap();
        item.downloaded = 4;
        item.skipped = 1;
        item.failures = vec![
            FailedTrack {
                track_id: 7,
                title: "Seven".into(),
                error: "restricted".into(),
            },
            FailedTrack {
                track_id: 9,
                title: "Nine".into(),
                error: "boom".into(),
            },
        ];

        assert!(queue.retry_failures(&a));

        let item = queue.get(&a).unwrap();
        assert_eq!(
            item.only_track_ids
                .as_ref()
                .unwrap()
                .iter()
                .copied()
                .collect::<Vec<_>>(),
            [7, 9]
        );
        assert!(item.failures.is_empty());
        assert_eq!(
            (item.downloaded, item.skipped, item.status),
            (4, 1, ItemStatus::Pending)
        );
    }

    #[test]
    fn there_is_nothing_to_retry_without_failures() {
        let mut queue = queue_with(&["a"]);
        let a = finished(&mut queue, "a", ItemStatus::Completed);

        assert!(!queue.retry_failures(&a));
    }

    #[test]
    fn a_running_item_found_at_start_up_is_waiting_again_and_restarts_from_scratch() {
        let mut queue = queue_with(&["a"]);
        queue.start_next();
        queue.items.iter_mut().for_each(|item| item.downloaded = 2);

        queue.interrupt_running();

        let item = &queue.items()[0];
        assert_eq!(
            (item.status, item.downloaded, item.started_at),
            (ItemStatus::Pending, 0, None)
        );
    }

    #[test]
    fn an_interrupted_retry_of_failures_keeps_its_earlier_outcome() {
        let mut queue = queue_with(&["a"]);
        let a = finished(&mut queue, "a", ItemStatus::Completed);
        let item = queue.get_mut(&a).unwrap();
        item.downloaded = 4;
        item.failures = vec![FailedTrack {
            track_id: 7,
            title: "Seven".into(),
            error: "x".into(),
        }];
        queue.retry_failures(&a);
        queue.start_next();

        queue.interrupt_running();

        let item = queue.get(&a).unwrap();
        assert_eq!((item.status, item.downloaded), (ItemStatus::Pending, 4));
        assert!(item.only_track_ids.is_some());
    }

    #[test]
    fn the_queue_tells_what_is_remaining_active_and_done() {
        let mut queue = queue_with(&["a", "b", "c"]);
        finished(&mut queue, "a", ItemStatus::Completed);
        finished(&mut queue, "b", ItemStatus::Failed);

        assert_eq!(queue.remaining(), 1);
        assert!(queue.is_active("c"));
        assert!(!queue.is_active("a"));
        assert!(queue.is_done("A"));
        assert!(!queue.is_done("b"), "a failure is not a success");
        assert!(queue.has_pending());
    }

    /// Ten finished items, the running one, then `waiting` waiting ones.
    fn long_queue(waiting: usize) -> Queue {
        let mut queue = Queue::default();
        let total = 10 + 1 + waiting;
        for number in 0..total {
            queue.enqueue(
                &format!("https://play.qobuz.com/album/{number}"),
                ItemKind::Album,
                &number.to_string(),
                Display::default(),
            );
        }
        for _ in 0..10 {
            let id = queue.start_next().unwrap().id;
            queue.finish(&id, ItemStatus::Completed, None);
        }
        queue.start_next().unwrap();
        queue
    }

    #[test]
    fn a_window_holds_the_first_waiting_items_the_last_finished_ones_and_the_running_one() {
        let queue = long_queue(50);

        let view = queue.view(Window {
            pending: 5,
            finished: 3,
        });

        let statuses: Vec<ItemStatus> = view.items.iter().map(|item| item.status).collect();
        assert_eq!(statuses.len(), 3 + 1 + 5);
        assert_eq!(
            statuses
                .iter()
                .filter(|s| **s == ItemStatus::Running)
                .count(),
            1
        );
        // The latest three of the ten finished, in order
        assert_eq!(view.items[0].url, "https://play.qobuz.com/album/7");
        assert_eq!(view.items[3].status, ItemStatus::Running);
        assert_eq!(view.items[4].url, "https://play.qobuz.com/album/11");
        assert_eq!((view.hidden_finished, view.hidden_pending), (7, 45));
        assert_eq!(
            view.counts,
            Counts {
                pending: 50,
                running: 1,
                finished: 10,
                failed: 0
            }
        );
    }

    #[test]
    fn asking_for_everything_gives_the_whole_queue() {
        let queue = long_queue(30);

        let view = queue.view(Window::ALL);

        assert_eq!(view.items.len(), queue.items().len());
        assert_eq!((view.hidden_finished, view.hidden_pending), (0, 0));
    }

    #[test]
    fn a_window_larger_than_the_queue_hides_nothing() {
        let view = long_queue(3).view(Window {
            pending: 100,
            finished: 20,
        });

        assert_eq!(view.items.len(), 14);
        assert_eq!((view.hidden_finished, view.hidden_pending), (0, 0));
    }

    #[test]
    fn what_waits_is_counted_by_how_well_its_size_is_known() {
        let mut queue = Queue::default();
        queue.enqueue(
            "https://play.qobuz.com/album/a",
            ItemKind::Album,
            "a",
            Display::default(),
        );
        queue.enqueue(
            "https://play.qobuz.com/album/b",
            ItemKind::Album,
            "b",
            Display::default(),
        );
        queue.enqueue(
            "https://play.qobuz.com/track/1",
            ItemKind::Track,
            "1",
            Display::default(),
        );
        queue.enqueue(
            "https://play.qobuz.com/artist/2",
            ItemKind::Artist,
            "2",
            Display::default(),
        );
        queue.enqueue(
            "https://play.qobuz.com/playlist/3",
            ItemKind::Playlist,
            "3",
            Display::default(),
        );

        let work = queue.view(Window::default()).work;

        assert_eq!(
            work,
            Work {
                albums: 2,
                tracks: 1,
                uncounted: 2
            }
        );
    }

    /// Finishes the album `url` having written `downloaded` tracks.
    fn complete_album(queue: &mut Queue, url: &str, downloaded: u32) -> String {
        queue.enqueue(url, ItemKind::Album, "x", Display::default());
        let id = queue
            .items()
            .iter()
            .find(|item| item.url == url)
            .unwrap()
            .id
            .clone();
        let item = queue.get_mut(&id).unwrap();
        item.downloaded = downloaded;
        item.started_at = Some(1000);
        item.bytes = 5;
        queue.finish(&id, ItemStatus::Completed, None);
        id
    }

    #[test]
    fn the_history_is_the_latest_finished_albums_with_what_they_cost() {
        let mut queue = long_queue(2);
        for number in 0..8 {
            complete_album(
                &mut queue,
                &format!("https://x/album/{number}"),
                12 + number,
            );
        }
        // One that is not an album, one that wrote nothing and saw nothing
        let playlist = queue.items[0].id.clone();
        queue.items[0].kind = ItemKind::Playlist;
        queue.finish(&playlist, ItemStatus::Completed, None);
        complete_album(&mut queue, "https://x/album/empty", 0);

        let history = queue.view(Window::default()).history;

        assert_eq!(history.len(), 8);
        assert_eq!(history[0].downloaded, 12);
        assert_eq!(history[0].bytes, 5);
        assert!(history[0].seconds.is_some());
        assert_eq!(history.last().unwrap().downloaded, 19, "oldest first");
    }

    #[test]
    fn the_history_is_bounded() {
        let mut queue = Queue::default();
        for number in 0..(HISTORY + 20) {
            complete_album(&mut queue, &format!("https://x/album/{number}"), 3);
        }

        assert_eq!(queue.view(Window::default()).history.len(), HISTORY);
    }

    #[test]
    fn clearing_the_finished_items_keeps_what_they_cost() {
        let mut queue = Queue::default();
        for number in 0..5 {
            complete_album(&mut queue, &format!("https://x/album/{number}"), 10);
        }

        assert!(queue.clear_finished());

        assert!(queue.items().is_empty());
        assert_eq!(queue.view(Window::default()).history.len(), 5);
    }

    #[test]
    fn an_item_done_again_replaces_its_figures_instead_of_adding_others() {
        let mut queue = Queue::default();
        let id = complete_album(&mut queue, "https://x/album/1", 10);
        complete_album(&mut queue, "https://x/album/2", 10);

        assert!(queue.retry(&id));
        queue.get_mut(&id).unwrap().downloaded = 14;
        queue.finish(&id, ItemStatus::Completed, None);

        let history = queue.view(Window::default()).history;
        assert_eq!(history.len(), 2);
        assert_eq!(history.last().unwrap().downloaded, 14, "the newest is last");
    }

    #[test]
    fn a_history_read_back_comes_before_what_the_queue_still_holds() {
        let mut old = Queue::default();
        complete_album(&mut old, "https://x/album/old", 7);
        let mut queue = Queue::default();
        complete_album(&mut queue, "https://x/album/new", 9);

        queue.restore_history(old.history().to_vec());

        let history = queue.view(Window::default()).history;
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].downloaded, 7);
        assert_eq!(history[1].downloaded, 9);
    }

    #[test]
    fn addresses_are_told_apart_by_what_became_of_them() {
        let mut queue = long_queue(2);
        let urls: Vec<String> = [3, 10, 11, 12, 99]
            .iter()
            .map(|number| format!("https://PLAY.qobuz.com/album/{number}"))
            .collect();

        let states = queue.states(&urls);

        assert_eq!(states.len(), 4);
        assert_eq!(states["https://play.qobuz.com/album/3"], UrlState::Done);
        assert_eq!(states["https://play.qobuz.com/album/10"], UrlState::Queued);
        assert_eq!(states["https://play.qobuz.com/album/11"], UrlState::Queued);
        assert_eq!(states["https://play.qobuz.com/album/12"], UrlState::Queued);
        assert!(!states.contains_key("https://play.qobuz.com/album/99"));

        // Done, then queued again: queued wins
        queue.enqueue(
            "https://play.qobuz.com/album/3",
            ItemKind::Album,
            "3",
            Display::default(),
        );
        assert_eq!(
            queue.states(&urls[..1])["https://play.qobuz.com/album/3"],
            UrlState::Queued
        );
    }
}
