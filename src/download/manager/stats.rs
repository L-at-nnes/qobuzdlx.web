//! What the downloads did, hour by hour, to understand how the limits of an account were reached.
//!
//! The budget only remembers the last 24 hours, and only what the daily limit needs (bytes). This
//! keeps more, and for another purpose: how much, how fast, how often the queue had to hold back and
//! why. Hours are the grain (a month is under 800 entries), and what goes beyond the kept days is
//! folded into totals, so nothing is ever lost, only blurred.

use std::collections::{BTreeMap, VecDeque};
use std::path::Path;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::download::progress::{BreakCondition, Wait, WaitReason};
use crate::storage::{Access, JsonFile};

const HOUR: u64 = 3_600;
const DAY: u64 = 24 * HOUR;
/// How many days of hours are kept.
const KEPT_DAYS: u64 = 35;
/// The days a chart of days shows.
const CHART_DAYS: usize = 30;
/// Two updates of a transfer further apart than this are not one continuous transfer: nothing was
/// being received in between.
const CONTINUOUS_MS: u128 = 2_000;

/// What happened over some time. Hours hold it, and so do the totals.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counters {
    pub bytes: u64,
    pub tracks: u32,
    /// Albums of which at least one track was written.
    pub albums: u32,
    /// Tracks left alone because they were there already, or could not be had.
    pub skipped: u32,
    pub failed: u32,
    /// How long something was being received, in milliseconds.
    pub active_ms: u64,
    /// The fastest the transfers together went, in bytes per second.
    pub peak_bps: u64,
    /// Why the queue held back, how many times and for how long.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub holds: BTreeMap<String, Hold>,
}

/// How often the queue held back for a reason, and the time it spent so.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hold {
    pub count: u32,
    pub seconds: u64,
}

impl Counters {
    fn merge(&mut self, other: &Self) {
        self.bytes = self.bytes.saturating_add(other.bytes);
        self.tracks = self.tracks.saturating_add(other.tracks);
        self.albums = self.albums.saturating_add(other.albums);
        self.skipped = self.skipped.saturating_add(other.skipped);
        self.failed = self.failed.saturating_add(other.failed);
        self.active_ms = self.active_ms.saturating_add(other.active_ms);
        self.peak_bps = self.peak_bps.max(other.peak_bps);
        for (reason, hold) in &other.holds {
            let into = self.holds.entry(reason.clone()).or_default();
            into.count = into.count.saturating_add(hold.count);
            into.seconds = into.seconds.saturating_add(hold.seconds);
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Hour {
    /// When the hour starts, in Unix seconds, a multiple of 3600.
    at: u64,
    #[serde(flatten)]
    counters: Counters,
}

/// What a quality came to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QualityTotal {
    pub tracks: u32,
    pub bytes: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Totals {
    /// When the first thing was counted, in Unix seconds.
    since: Option<u64>,
    #[serde(flatten)]
    counters: Counters,
    #[serde(default)]
    qualities: BTreeMap<String, QualityTotal>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    hours: VecDeque<Hour>,
    #[serde(default)]
    totals: Totals,
}

/// The reason the queue is holding back for now, and since when.
#[derive(Debug)]
struct Holding {
    reason: &'static str,
    since: u64,
}

#[derive(Debug)]
pub(super) struct Stats {
    file: JsonFile,
    hours: VecDeque<Hour>,
    totals: Totals,
    dirty: bool,
    /// The last time a transfer reported, to tell how long it has been going.
    last_tick: Option<Instant>,
    last_album: Option<String>,
    holding: Option<Holding>,
}

pub(super) struct StatsSnapshot {
    file: JsonFile,
    saved: Saved,
}

impl StatsSnapshot {
    pub(super) fn save(self) -> std::io::Result<()> {
        self.file.save_compact(&self.saved)
    }
}

/// The key under which a reason to hold back is counted.
pub(super) fn hold_key(wait: &Wait) -> &'static str {
    match (wait.reason, wait.condition) {
        (WaitReason::Break, Some(BreakCondition::Tracks)) => "break_tracks",
        (WaitReason::Break, Some(BreakCondition::Albums)) => "break_albums",
        (WaitReason::Break, Some(BreakCondition::Volume)) => "break_volume",
        (WaitReason::Break, None) => "break",
        (WaitReason::BetweenAlbums, _) => "between_albums",
        (WaitReason::RateLimited, _) => "rate_limited",
        (WaitReason::Unreachable, _) => "unreachable",
        (WaitReason::DailyLimit, _) => "daily_limit",
        (WaitReason::HourlyLimit, _) => "hourly_limit",
        (WaitReason::UltraPatient, _) => "ultra_patient",
        (WaitReason::QuietHours, _) => "quiet_hours",
    }
}

impl Stats {
    pub(super) fn load(config_dir: &Path) -> Self {
        let file = JsonFile::new(config_dir.join("stats.json"), Access::Normal);
        let saved = file.load::<Saved>().unwrap_or_default();
        Self {
            file,
            hours: saved.hours,
            totals: saved.totals,
            dirty: false,
            last_tick: None,
            last_album: None,
            holding: None,
        }
    }

    /// Applies a change to the hour of `now` and to the totals.
    fn record(&mut self, now: u64, change: impl Fn(&mut Counters)) {
        let start = now - now % HOUR;
        self.forget_before(start);
        if self.hours.back().is_none_or(|last| last.at != start) {
            self.hours.push_back(Hour {
                at: start,
                counters: Counters::default(),
            });
        }
        if let Some(hour) = self.hours.back_mut() {
            change(&mut hour.counters);
        }
        change(&mut self.totals.counters);
        self.totals.since.get_or_insert(now);
        self.dirty = true;
    }

    /// Hours older than the kept days are only in the totals.
    fn forget_before(&mut self, start: u64) {
        let oldest = start.saturating_sub(KEPT_DAYS * DAY);
        while self.hours.front().is_some_and(|hour| hour.at < oldest) {
            self.hours.pop_front();
        }
    }

    /// A file of `bytes` was written, of the album `album_id`, in this `quality`.
    pub(super) fn track_saved(&mut self, now: u64, bytes: u64, album_id: &str, quality: &str) {
        let new_album = self.last_album.as_deref() != Some(album_id);
        if new_album {
            self.last_album = Some(album_id.to_owned());
        }
        self.record(now, |counters| {
            counters.bytes = counters.bytes.saturating_add(bytes);
            counters.tracks = counters.tracks.saturating_add(1);
            if new_album {
                counters.albums = counters.albums.saturating_add(1);
            }
        });
        if !quality.is_empty() {
            let total = self.totals.qualities.entry(quality.to_owned()).or_default();
            total.tracks = total.tracks.saturating_add(1);
            total.bytes = total.bytes.saturating_add(bytes);
        }
    }

    /// Tracks were left alone or failed.
    pub(super) fn tracks_not_written(&mut self, now: u64, skipped: u32, failed: u32) {
        if skipped == 0 && failed == 0 {
            return;
        }
        self.record(now, |counters| {
            counters.skipped = counters.skipped.saturating_add(skipped);
            counters.failed = counters.failed.saturating_add(failed);
        });
    }

    /// A transfer reported that the files in progress receive `bytes_per_second` together.
    pub(super) fn transfer(&mut self, now: u64, tick: Instant, bytes_per_second: u64) {
        let elapsed = self
            .last_tick
            .map(|last| tick.saturating_duration_since(last).as_millis())
            .filter(|elapsed| *elapsed <= CONTINUOUS_MS);
        self.last_tick = Some(tick);
        if bytes_per_second == 0 {
            return;
        }
        let elapsed = u64::try_from(elapsed.unwrap_or(0)).unwrap_or(0);
        self.record(now, |counters| {
            counters.active_ms = counters.active_ms.saturating_add(elapsed);
            counters.peak_bps = counters.peak_bps.max(bytes_per_second);
        });
    }

    /// The queue holds back for this reason, or does not any more. A reason that goes on is told
    /// again and again: it is counted once, when it starts, and its time when it ends.
    pub(super) fn holding(&mut self, now: u64, wait: Option<&Wait>) {
        let key = wait.map(hold_key);
        if self.holding.as_ref().map(|holding| holding.reason) == key {
            return;
        }
        if let Some(ended) = self.holding.take() {
            let seconds = now.saturating_sub(ended.since);
            self.record(now, |counters| {
                counters
                    .holds
                    .entry(ended.reason.to_owned())
                    .or_default()
                    .seconds += seconds;
            });
        }
        if let Some(reason) = key {
            self.holding = Some(Holding { reason, since: now });
            self.record(now, |counters| {
                counters.holds.entry(reason.to_owned()).or_default().count += 1;
            });
        }
    }

    /// Take the snapshot under the lock, leaving the disk write to the caller.
    pub(super) fn snapshot(&mut self) -> Option<StatsSnapshot> {
        std::mem::take(&mut self.dirty).then(|| StatsSnapshot {
            file: self.file.clone(),
            saved: Saved {
                hours: self.hours.clone(),
                totals: self.totals.clone(),
            },
        })
    }

    pub(super) fn retry_save(&mut self) {
        self.dirty = true;
    }

    /// What it all comes to over the last `seconds`, the time held back right now included.
    fn over(&self, now: u64, seconds: u64) -> Counters {
        let mut sum = Counters::default();
        // An hour counts if it ends after the period starts
        let from = now.saturating_sub(seconds);
        for hour in self.hours.iter().filter(|hour| hour.at + HOUR > from) {
            sum.merge(&hour.counters);
        }
        self.add_open_hold(now, &mut sum);
        sum
    }

    fn add_open_hold(&self, now: u64, sum: &mut Counters) {
        if let Some(holding) = &self.holding {
            sum.holds
                .entry(holding.reason.to_owned())
                .or_default()
                .seconds += now.saturating_sub(holding.since);
        }
    }

    /// The figures, as a page shows them.
    pub(super) fn view(&self, now: u64) -> StatsView {
        let mut all = self.totals.counters.clone();
        self.add_open_hold(now, &mut all);

        let top = now - now % HOUR;
        let hourly = (0..24)
            .rev()
            .map(|back| {
                let at = top - back * HOUR;
                let counters = self
                    .hours
                    .iter()
                    .find(|hour| hour.at == at)
                    .map(|hour| &hour.counters);
                Bar::new(at, counters.into_iter())
            })
            .collect();

        // Days that end now: the same 24 hours the daily limit looks at, not calendar days. An hour
        // goes to the day its start is in, so that each is counted once
        let mut daily: Vec<Bar> = (0..CHART_DAYS as u64)
            .rev()
            .map(|back| Bar::new(now.saturating_sub((back + 1) * DAY), std::iter::empty()))
            .collect();
        for hour in &self.hours {
            let back = usize::try_from(now.saturating_sub(hour.at) / DAY).unwrap_or(usize::MAX);
            if let Some(bar) = CHART_DAYS
                .checked_sub(back + 1)
                .and_then(|index| daily.get_mut(index))
            {
                bar.add(&hour.counters);
            }
        }

        StatsView {
            since: self.totals.since,
            day: Summary::of(&self.over(now, DAY)),
            week: Summary::of(&self.over(now, 7 * DAY)),
            month: Summary::of(&self.over(now, 30 * DAY)),
            all: Summary::of(&all),
            hourly,
            daily,
            qualities: self.totals.qualities.clone(),
        }
    }
}

/// A period, boiled down.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Summary {
    pub bytes: u64,
    pub tracks: u32,
    pub albums: u32,
    pub skipped: u32,
    pub failed: u32,
    /// How long something was being received, in seconds.
    pub active_seconds: u64,
    /// Bytes per second over the time something was being received.
    pub average_bps: u64,
    pub peak_bps: u64,
    pub holds: BTreeMap<String, Hold>,
}

impl Summary {
    fn of(counters: &Counters) -> Self {
        let active_seconds = counters.active_ms / 1_000;
        Self {
            bytes: counters.bytes,
            tracks: counters.tracks,
            albums: counters.albums,
            skipped: counters.skipped,
            failed: counters.failed,
            active_seconds,
            average_bps: (counters.bytes * 1_000)
                .checked_div(counters.active_ms)
                .unwrap_or(0),
            peak_bps: counters.peak_bps,
            holds: counters.holds.clone(),
        }
    }
}

/// An hour or a day of a chart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Bar {
    /// Where it starts, in Unix seconds.
    pub at: u64,
    pub bytes: u64,
    pub tracks: u32,
    pub albums: u32,
}

impl Bar {
    fn new<'a>(at: u64, counters: impl Iterator<Item = &'a Counters>) -> Self {
        let mut bar = Self {
            at,
            bytes: 0,
            tracks: 0,
            albums: 0,
        };
        for counters in counters {
            bar.add(counters);
        }
        bar
    }

    fn add(&mut self, counters: &Counters) {
        self.bytes = self.bytes.saturating_add(counters.bytes);
        self.tracks = self.tracks.saturating_add(counters.tracks);
        self.albums = self.albums.saturating_add(counters.albums);
    }
}

/// What the stored history comes to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StatsView {
    /// When the first thing was counted.
    pub since: Option<u64>,
    pub day: Summary,
    pub week: Summary,
    pub month: Summary,
    pub all: Summary,
    /// The last 24 hours, one bar an hour, the current hour last.
    pub hourly: Vec<Bar>,
    /// The last 30 days of 24 hours, ending now.
    pub daily: Vec<Bar>,
    /// By the quality that was served, over the whole history.
    pub qualities: BTreeMap<String, QualityTotal>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::download::progress::Wait;
    use std::time::Duration;
    use tempfile::TempDir;

    const MB: u64 = 1_000_000;
    const T0: u64 = 1_000_000 * HOUR; // an exact hour

    fn stats() -> (Stats, TempDir) {
        let directory = TempDir::new().unwrap();
        (Stats::load(directory.path()), directory)
    }

    fn wait(reason: WaitReason, condition: Option<BreakCondition>) -> Wait {
        Wait {
            reason,
            until: 0,
            condition,
        }
    }

    #[test]
    fn what_is_written_is_counted_by_hour_and_in_total() {
        let (mut stats, _directory) = stats();

        stats.track_saved(T0 + 10, 30 * MB, "a", "FLAC 24-bit/96 kHz");
        stats.track_saved(T0 + 20, 20 * MB, "a", "FLAC 24-bit/96 kHz");
        stats.track_saved(T0 + HOUR + 5, 10 * MB, "b", "FLAC 16-bit/44.1 kHz");

        let view = stats.view(T0 + HOUR + 60);
        assert_eq!(view.day.bytes, 60 * MB);
        assert_eq!(view.day.tracks, 3);
        assert_eq!(view.day.albums, 2, "two tracks of one album are one album");
        assert_eq!(view.all.tracks, 3);
        let hourly = &view.hourly;
        assert_eq!(hourly.len(), 24);
        assert_eq!(hourly[23].bytes, 10 * MB, "the current hour is last");
        assert_eq!(hourly[22].bytes, 50 * MB);
        assert_eq!(hourly[0].bytes, 0);
    }

    #[test]
    fn the_period_looks_back_by_the_hour() {
        let (mut stats, _directory) = stats();
        stats.track_saved(T0, 5 * MB, "a", "");
        stats.track_saved(T0 + DAY, 7 * MB, "b", "");
        stats.track_saved(T0 + 9 * DAY, 11 * MB, "c", "");
        let now = T0 + 9 * DAY + 100;

        let view = stats.view(now);

        assert_eq!(view.day.bytes, 11 * MB);
        assert_eq!(
            view.week.bytes,
            11 * MB,
            "7 days back from day 9 leaves day 1 out"
        );
        assert_eq!(view.month.bytes, 23 * MB);
        assert_eq!(view.all.bytes, 23 * MB);
    }

    #[test]
    fn the_chart_of_days_ends_now_and_counts_each_hour_once() {
        let (mut stats, _directory) = stats();
        let now = T0 + 40 * DAY;
        stats.track_saved(now - 10, MB, "a", "");
        stats.track_saved(now - DAY - 10, 2 * MB, "b", "");
        stats.track_saved(now - 3 * DAY - HOUR * 5, 4 * MB, "c", "");

        let view = stats.view(now);

        assert_eq!(view.daily.len(), CHART_DAYS);
        assert_eq!(view.daily[CHART_DAYS - 1].bytes, MB);
        assert_eq!(view.daily[CHART_DAYS - 2].bytes, 2 * MB);
        let total: u64 = view.daily.iter().map(|bar| bar.bytes).sum();
        assert_eq!(total, 7 * MB, "nothing is counted twice or dropped");
    }

    #[test]
    fn what_is_older_than_the_kept_days_stays_in_the_totals() {
        let (mut stats, _directory) = stats();
        stats.track_saved(T0, 5 * MB, "a", "FLAC");
        stats.track_saved(T0 + (KEPT_DAYS + 2) * DAY, MB, "b", "FLAC");

        let view = stats.view(T0 + (KEPT_DAYS + 2) * DAY + 5);

        assert_eq!(stats.hours.len(), 1, "the old hour is gone");
        assert_eq!(view.all.bytes, 6 * MB);
        assert_eq!(view.month.bytes, MB);
        assert_eq!(view.since, Some(T0));
        assert_eq!(view.qualities["FLAC"].tracks, 2);
    }

    #[test]
    fn the_speed_is_what_arrived_over_the_time_something_was_arriving() {
        let (mut stats, _directory) = stats();
        let start = Instant::now();
        // Four seconds of 2 MB/s, a pause of ten that is not counted, then two seconds of 4 MB/s
        for second in 0..=4 {
            stats.transfer(T0, start + Duration::from_secs(second), 2 * MB);
        }
        for second in 14..=16 {
            stats.transfer(T0 + 14, start + Duration::from_secs(second), 4 * MB);
        }
        stats.track_saved(T0 + 16, 16 * MB, "a", "");

        let day = stats.view(T0 + 20).day;

        assert_eq!(day.active_seconds, 6, "{day:?}");
        assert_eq!(day.peak_bps, 4 * MB);
        assert_eq!(day.average_bps, 16 * MB / 6);
    }

    #[test]
    fn a_stalled_transfer_adds_no_time() {
        let (mut stats, _directory) = stats();
        let start = Instant::now();

        stats.transfer(T0, start, 0);
        stats.transfer(T0, start + Duration::from_secs(1), 0);

        assert_eq!(stats.view(T0).day.active_seconds, 0);
        assert_eq!(stats.view(T0).day.average_bps, 0);
    }

    #[test]
    fn a_reason_to_hold_back_is_counted_once_and_timed_until_it_ends() {
        let (mut stats, _directory) = stats();
        let hourly = wait(WaitReason::HourlyLimit, None);

        stats.holding(T0 + 10, Some(&hourly));
        stats.holding(T0 + 20, Some(&hourly));
        stats.holding(T0 + 30, Some(&hourly));
        assert_eq!(
            stats.view(T0 + 40).day.holds["hourly_limit"],
            Hold {
                count: 1,
                seconds: 30
            },
            "the open wait is in"
        );
        stats.holding(T0 + 70, None);

        let hold = stats.view(T0 + 500).day.holds["hourly_limit"];
        assert_eq!(
            hold,
            Hold {
                count: 1,
                seconds: 60
            }
        );
    }

    #[test]
    fn a_wait_that_changes_reason_closes_the_first_and_opens_the_second() {
        let (mut stats, _directory) = stats();

        stats.holding(T0, Some(&wait(WaitReason::BetweenAlbums, None)));
        stats.holding(
            T0 + 5,
            Some(&wait(WaitReason::Break, Some(BreakCondition::Volume))),
        );
        stats.holding(T0 + 305, None);

        let holds = stats.view(T0 + 400).day.holds;
        assert_eq!(
            holds["between_albums"],
            Hold {
                count: 1,
                seconds: 5
            }
        );
        assert_eq!(
            holds["break_volume"],
            Hold {
                count: 1,
                seconds: 300
            }
        );
    }

    #[test]
    fn tracks_left_alone_and_failed_are_counted() {
        let (mut stats, _directory) = stats();

        stats.tracks_not_written(T0, 3, 1);
        stats.tracks_not_written(T0, 0, 0);

        let day = stats.view(T0).day;
        assert_eq!((day.skipped, day.failed), (3, 1));
    }

    #[test]
    fn the_history_survives_a_restart() {
        let directory = TempDir::new().unwrap();
        let mut first = Stats::load(directory.path());
        first.track_saved(T0, 9 * MB, "a", "FLAC");
        first.holding(T0, Some(&wait(WaitReason::DailyLimit, None)));
        first.holding(T0 + 90, None);
        first.snapshot().unwrap().save().unwrap();
        assert!(first.snapshot().is_none(), "nothing changed since");

        let second = Stats::load(directory.path());

        let view = second.view(T0 + 100);
        assert_eq!(view.all.bytes, 9 * MB);
        assert_eq!(
            view.day.holds["daily_limit"],
            Hold {
                count: 1,
                seconds: 90
            }
        );
        assert_eq!(
            view.qualities["FLAC"],
            QualityTotal {
                tracks: 1,
                bytes: 9 * MB
            }
        );
    }

    #[test]
    fn an_empty_history_is_all_zeros() {
        let (stats, _directory) = stats();

        let view = stats.view(T0);

        assert_eq!(view.all.bytes, 0);
        assert_eq!(view.since, None);
        assert_eq!(view.hourly.len(), 24);
        assert_eq!(view.daily.len(), CHART_DAYS);
        assert!(view.qualities.is_empty());
    }
}
