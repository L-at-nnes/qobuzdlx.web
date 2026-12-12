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
const HOUR_SECONDS: i64 = 3_600;
const DAY_SECONDS: i64 = 24 * HOUR_SECONDS;
/// How many days of hours are kept.
const KEPT_DAYS: u64 = 35;
/// The days a chart of days shows, today included.
const CHART_DAYS: usize = 30;
/// The days that have a chart of their hours: today, yesterday and the two days before.
const HOURLY_DAYS: usize = 4;
/// The furthest a clock can be from UTC, in minutes.
const MAX_OFFSET_MINUTES: i32 = 14 * 60;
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

    /// What it all comes to over the days `back` counted from today (`0` is today), the time held
    /// back right now included when today is one of them.
    fn over(&self, now: u64, clock: Clock, back: std::ops::RangeInclusive<i64>) -> Counters {
        let mut sum = Counters::default();
        for hour in self
            .hours
            .iter()
            .filter(|hour| back.contains(&clock.days_back(now, hour.at)))
        {
            sum.merge(&hour.counters);
        }
        if back.contains(&0) {
            self.add_open_hold(now, &mut sum);
        }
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

    /// The figures, as a page shows them. Days are the calendar days of someone `utc_offset_minutes`
    /// ahead of UTC (a negative number: behind it), and today is the one that is going on.
    pub(super) fn view(&self, now: u64, utc_offset_minutes: i32) -> StatsView {
        let clock = Clock::new(utc_offset_minutes);
        let mut all = self.totals.counters.clone();
        self.add_open_hold(now, &mut all);

        // The hours of the latest days, from midnight on, and one bar a day for the chart of days
        let mut hours: Vec<Vec<Bar>> = (0..HOURLY_DAYS)
            .map(|back| {
                let start = clock.day_start(now, back);
                (0..24)
                    .map(|hour| Bar::new(start + hour * HOUR, std::iter::empty()))
                    .collect()
            })
            .collect();
        let mut daily: Vec<Bar> = (0..CHART_DAYS)
            .rev()
            .map(|back| Bar::new(clock.day_start(now, back), std::iter::empty()))
            .collect();
        for hour in &self.hours {
            let back = clock.days_back(now, hour.at);
            let Ok(back) = usize::try_from(back) else {
                continue;
            };
            if let Some(bar) = hours
                .get_mut(back)
                .and_then(|day| day.get_mut(clock.hour_of_day(hour.at)))
            {
                bar.add(&hour.counters);
            }
            if let Some(bar) = CHART_DAYS
                .checked_sub(back + 1)
                .and_then(|index| daily.get_mut(index))
            {
                bar.add(&hour.counters);
            }
        }

        let summary = |back| Summary::of(&self.over(now, clock, back));
        StatsView {
            since: self.totals.since,
            today: summary(0..=0),
            yesterday: summary(1..=1),
            two_days_ago: summary(2..=2),
            three_days_ago: summary(3..=3),
            last_7_days: summary(0..=6),
            last_15_days: summary(0..=14),
            last_30_days: summary(0..=29),
            all: Summary::of(&all),
            hours,
            daily,
            qualities: self.totals.qualities.clone(),
        }
    }
}

/// Where the days begin: the calendar of someone whose clock is `offset` seconds ahead of UTC.
/// An hour of the history belongs to the day its start is in.
#[derive(Debug, Clone, Copy)]
struct Clock {
    offset: i64,
}

impl Clock {
    fn new(utc_offset_minutes: i32) -> Self {
        let minutes = utc_offset_minutes.clamp(-MAX_OFFSET_MINUTES, MAX_OFFSET_MINUTES);
        Self {
            offset: i64::from(minutes) * 60,
        }
    }

    /// The local time of `at`, in seconds from the local epoch.
    fn local(self, at: u64) -> i64 {
        i64::try_from(at)
            .unwrap_or(i64::MAX)
            .saturating_add(self.offset)
    }

    /// How many days before today `at` falls: `0` is today, `1` yesterday, and a time to come is
    /// negative.
    fn days_back(self, now: u64, at: u64) -> i64 {
        self.local(now).div_euclid(DAY_SECONDS) - self.local(at).div_euclid(DAY_SECONDS)
    }

    /// Which hour of its local day `at` falls in, from `0` to `23`.
    fn hour_of_day(self, at: u64) -> usize {
        usize::try_from(self.local(at).rem_euclid(DAY_SECONDS) / HOUR_SECONDS).unwrap_or(0)
    }

    /// The Unix second at which the day `back` days before today begins.
    fn day_start(self, now: u64, back: usize) -> u64 {
        let back = i64::try_from(back).unwrap_or(0);
        let start = (self.local(now).div_euclid(DAY_SECONDS) - back) * DAY_SECONDS - self.offset;
        u64::try_from(start).unwrap_or(0)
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
    /// Each of the last four calendar days, today's being what has happened so far.
    pub today: Summary,
    pub yesterday: Summary,
    pub two_days_ago: Summary,
    pub three_days_ago: Summary,
    /// The last 7, 15 and 30 calendar days, today included.
    pub last_7_days: Summary,
    pub last_15_days: Summary,
    pub last_30_days: Summary,
    pub all: Summary,
    /// The 24 hours of today, of yesterday, of the day before and of the one before that, in that
    /// order, from midnight on: the hours that did not come yet are empty.
    pub hours: Vec<Vec<Bar>>,
    /// The last 30 calendar days, one bar a day, today last.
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
    const T0: u64 = 1_000_000 * HOUR; // an exact hour, 16:00 UTC
    const MIDNIGHT: u64 = T0 - 16 * HOUR; // the day it is in begins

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

        let view = stats.view(T0 + HOUR + 60, 0);
        assert_eq!(view.today.bytes, 60 * MB);
        assert_eq!(view.today.tracks, 3);
        assert_eq!(
            view.today.albums, 2,
            "two tracks of one album are one album"
        );
        assert_eq!(view.all.tracks, 3);
        let hours = &view.hours[0];
        assert_eq!(hours.len(), 24);
        assert_eq!(hours[17].bytes, 10 * MB, "the current hour");
        assert_eq!(hours[16].bytes, 50 * MB);
        assert_eq!(hours[0].bytes, 0);
        assert_eq!(hours[0].at, MIDNIGHT, "the day begins at midnight");
        assert_eq!(hours[23].bytes, 0, "the hours to come are empty");
    }

    #[test]
    fn the_periods_are_calendar_days_and_today_is_the_one_going_on() {
        let (mut stats, _directory) = stats();
        let day = |number: u64| MIDNIGHT + number * DAY + 10 * HOUR;
        stats.track_saved(day(10), 4 * MB, "a", ""); // 30 days back
        stats.track_saved(day(11), 2 * MB, "b", ""); // 29
        stats.track_saved(day(20), 5 * MB, "c", ""); // 20
        stats.track_saved(day(30), 7 * MB, "d", ""); // 10
        stats.track_saved(day(33), MB, "e", ""); // 7
        stats.track_saved(day(34), 3 * MB, "f", ""); // 6
        stats.track_saved(day(40), 11 * MB, "g", "");
        // Early in the morning: yesterday is a full day behind, not the last 24 hours
        let now = MIDNIGHT + 40 * DAY + 5 * 60;
        stats.track_saved(now - 60, MB, "h", "");

        let view = stats.view(now, 0);

        assert_eq!(view.today.bytes, 12 * MB, "what is done so far counts");
        assert_eq!(view.yesterday.bytes, 0);
        assert_eq!(view.two_days_ago.bytes, 0);
        assert_eq!(view.three_days_ago.bytes, 0);
        assert_eq!(
            view.last_7_days.bytes,
            15 * MB,
            "today and the six days before"
        );
        assert_eq!(view.last_15_days.bytes, 23 * MB);
        assert_eq!(view.last_30_days.bytes, 30 * MB);
        assert_eq!(view.all.bytes, 34 * MB);
    }

    #[test]
    fn a_single_day_looks_at_that_day_only() {
        let (mut stats, _directory) = stats();
        stats.track_saved(MIDNIGHT + 23 * HOUR, MB, "a", "");
        stats.track_saved(MIDNIGHT + DAY + 3 * HOUR, 2 * MB, "b", "");
        stats.track_saved(MIDNIGHT + 2 * DAY + 3 * HOUR, 4 * MB, "c", "");
        stats.track_saved(MIDNIGHT + 3 * DAY + 3 * HOUR, 8 * MB, "d", "");
        let now = MIDNIGHT + 3 * DAY + 12 * HOUR;

        let view = stats.view(now, 0);

        assert_eq!(view.today.bytes, 8 * MB);
        assert_eq!(view.yesterday.bytes, 4 * MB);
        assert_eq!(view.two_days_ago.bytes, 2 * MB);
        assert_eq!(view.three_days_ago.bytes, MB);
        assert_eq!(
            view.hours[3][23].bytes, MB,
            "the hours of each day, from midnight"
        );
        assert_eq!(view.hours[2][3].bytes, 2 * MB);
    }

    #[test]
    fn the_days_follow_the_clock_of_the_one_who_asks() {
        let (mut stats, _directory) = stats();
        // 23:30 UTC on day 1: already day 2 two hours ahead of UTC, still day 1 five hours behind
        stats.track_saved(MIDNIGHT + DAY + 23 * HOUR + 1800, 5 * MB, "a", "");
        let now = MIDNIGHT + 2 * DAY + 12 * HOUR;

        let ahead = stats.view(now, 120);
        let behind = stats.view(now, -300);

        assert_eq!(ahead.today.bytes, 5 * MB, "01:30 on day 2 there");
        assert_eq!(ahead.yesterday.bytes, 0);
        assert_eq!(behind.today.bytes, 0);
        assert_eq!(behind.yesterday.bytes, 5 * MB, "18:30 on day 1");
        assert_eq!(behind.daily[CHART_DAYS - 2].bytes, 5 * MB);
        assert_eq!(
            behind.hours[1][18].at,
            MIDNIGHT + DAY + 5 * HOUR + 18 * HOUR,
            "the bars start where the local day does"
        );
    }

    #[test]
    fn the_chart_of_days_ends_with_today_and_counts_each_hour_once() {
        let (mut stats, _directory) = stats();
        let now = T0 + 40 * DAY;
        stats.track_saved(now - 10, MB, "a", "");
        stats.track_saved(now - DAY - 10, 2 * MB, "b", "");
        stats.track_saved(now - 3 * DAY - HOUR * 5, 4 * MB, "c", "");

        let view = stats.view(now, 0);

        assert_eq!(view.daily.len(), CHART_DAYS);
        assert_eq!(view.daily[CHART_DAYS - 1].bytes, MB);
        assert_eq!(view.daily[CHART_DAYS - 2].bytes, 2 * MB);
        assert_eq!(view.daily[CHART_DAYS - 4].bytes, 4 * MB);
        let total: u64 = view.daily.iter().map(|bar| bar.bytes).sum();
        assert_eq!(total, 7 * MB, "nothing is counted twice or dropped");
    }

    #[test]
    fn what_is_older_than_the_kept_days_stays_in_the_totals() {
        let (mut stats, _directory) = stats();
        stats.track_saved(T0, 5 * MB, "a", "FLAC");
        stats.track_saved(T0 + (KEPT_DAYS + 2) * DAY, MB, "b", "FLAC");

        let view = stats.view(T0 + (KEPT_DAYS + 2) * DAY + 5, 0);

        assert_eq!(stats.hours.len(), 1, "the old hour is gone");
        assert_eq!(view.all.bytes, 6 * MB);
        assert_eq!(view.last_30_days.bytes, MB);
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

        let day = stats.view(T0 + 20, 0).today;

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

        assert_eq!(stats.view(T0, 0).today.active_seconds, 0);
        assert_eq!(stats.view(T0, 0).today.average_bps, 0);
    }

    #[test]
    fn a_reason_to_hold_back_is_counted_once_and_timed_until_it_ends() {
        let (mut stats, _directory) = stats();
        let hourly = wait(WaitReason::HourlyLimit, None);

        stats.holding(T0 + 10, Some(&hourly));
        stats.holding(T0 + 20, Some(&hourly));
        stats.holding(T0 + 30, Some(&hourly));
        assert_eq!(
            stats.view(T0 + 40, 0).today.holds["hourly_limit"],
            Hold {
                count: 1,
                seconds: 30
            },
            "the open wait is in"
        );
        stats.holding(T0 + 70, None);

        let hold = stats.view(T0 + 500, 0).today.holds["hourly_limit"];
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

        let holds = stats.view(T0 + 400, 0).today.holds;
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

        let day = stats.view(T0, 0).today;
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

        let view = second.view(T0 + 100, 0);
        assert_eq!(view.all.bytes, 9 * MB);
        assert_eq!(
            view.today.holds["daily_limit"],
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

        let view = stats.view(T0, 0);

        assert_eq!(view.all.bytes, 0);
        assert_eq!(view.since, None);
        assert_eq!(view.hours.len(), HOURLY_DAYS);
        assert!(view.hours.iter().all(|day| day.len() == 24));
        assert_eq!(view.daily.len(), CHART_DAYS);
        assert!(view.qualities.is_empty());
    }
}
