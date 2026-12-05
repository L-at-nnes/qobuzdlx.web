//! What was downloaded in the last 24 hours, which is what the daily limit is measured against.
//!
//! It is kept on disk: a restart must not give back a day's worth of downloads.

use std::collections::VecDeque;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::storage::{Access, JsonFile};

/// The length of the window the limit is counted over, in seconds.
const WINDOW: u64 = 86_400;

/// Files written within the same minute are one entry: the file stays small however many tracks.
const GRAIN: u64 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    /// When, in Unix seconds.
    at: u64,
    bytes: u64,
    #[serde(default)]
    tracks: u32,
}

#[derive(Debug)]
pub(super) struct Budget {
    file: JsonFile,
    entries: VecDeque<Entry>,
    dirty: bool,
}

pub(super) struct UsageSnapshot {
    file: JsonFile,
    entries: VecDeque<Entry>,
}

impl UsageSnapshot {
    pub(super) fn save(self) -> std::io::Result<()> {
        self.file.save_compact(&self.entries)
    }
}

impl Budget {
    pub(super) fn load(config_dir: &Path) -> Self {
        let file = JsonFile::new(config_dir.join("usage.json"), Access::Normal);
        let entries = file.load::<VecDeque<Entry>>().unwrap_or_default();
        Self {
            file,
            entries,
            dirty: false,
        }
    }

    /// A file of `bytes` was written at `now`.
    pub(super) fn record(&mut self, now: u64, bytes: u64) {
        self.forget_before(now);
        match self.entries.back_mut() {
            Some(last) if last.at / GRAIN == now / GRAIN => {
                last.bytes = last.bytes.saturating_add(bytes);
                last.at = now;
                last.tracks = last.tracks.saturating_add(1);
            }
            _ => self.entries.push_back(Entry {
                at: now,
                bytes,
                tracks: 1,
            }),
        }
        self.dirty = true;
    }

    /// Take the small snapshot under the lock, leaving the disk write to the caller.
    pub(super) fn snapshot(&mut self) -> Option<UsageSnapshot> {
        std::mem::take(&mut self.dirty).then(|| UsageSnapshot {
            file: self.file.clone(),
            entries: self.entries.clone(),
        })
    }

    pub(super) fn retry_save(&mut self) {
        self.dirty = true;
    }

    /// What was written in the 24 hours before `now`.
    pub(super) fn used(&self, now: u64) -> u64 {
        self.entries
            .iter()
            .filter(|entry| entry.at + WINDOW > now)
            .fold(0, |total, entry| total.saturating_add(entry.bytes))
    }

    /// After 80 saved tracks, give the last transfer a 30-minute gap before the next one.
    pub(super) fn ultra_wait(&self, now: u64) -> Option<Duration> {
        let last = self.entries.back()?;
        let wait = last.at.saturating_add(1800).saturating_sub(now);
        if wait == 0 {
            return None;
        }
        let tracks = self
            .entries
            .iter()
            .rev()
            .take_while(|entry| entry.at.saturating_add(WINDOW) > now)
            .fold(0_u32, |count, entry| count.saturating_add(entry.tracks));
        (tracks >= 80).then(|| Duration::from_secs(wait))
    }

    /// How many tracks were written in the `seconds` before `now`.
    pub(super) fn tracks_within(&self, now: u64, seconds: u64) -> u32 {
        self.entries
            .iter()
            .filter(|entry| entry.at + seconds > now)
            .fold(0_u32, |count, entry| count.saturating_add(entry.tracks))
    }

    pub(super) fn next_reset(&self, now: u64) -> Option<u64> {
        self.entries
            .iter()
            .map(|entry| entry.at.saturating_add(WINDOW))
            .find(|until| *until > now)
    }

    /// How long until what was written in the last 24 hours comes under `limit`, `None` when it is
    /// already under it, or when there is no limit (`0`).
    pub(super) fn wait(&self, now: u64, limit: u64) -> Option<Duration> {
        if limit == 0 {
            return None;
        }
        let mut used = self.used(now);
        if used < limit {
            return None;
        }
        // The oldest entries leave the window first: the wait is that of the one whose leaving
        // makes room
        for entry in self.entries.iter().filter(|entry| entry.at + WINDOW > now) {
            used = used.saturating_sub(entry.bytes);
            if used < limit {
                return Some(Duration::from_secs((entry.at + WINDOW - now).max(1)));
            }
        }
        None
    }

    fn forget_before(&mut self, now: u64) {
        while self
            .entries
            .front()
            .is_some_and(|entry| entry.at + WINDOW <= now)
        {
            self.entries.pop_front();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    const GB: u64 = 1_000_000_000;

    #[test]
    fn what_was_written_counts_for_a_day() {
        let directory = TempDir::new().unwrap();
        let mut budget = Budget::load(directory.path());

        budget.record(1_000, 3 * GB);
        budget.record(5_000, 2 * GB);

        assert_eq!(budget.used(6_000), 5 * GB);
        assert_eq!(budget.used(1_000 + WINDOW), 2 * GB, "the first has left");
        assert_eq!(budget.used(5_000 + WINDOW), 0);
    }

    #[test]
    fn tracks_are_counted_over_the_period_asked_for() {
        let directory = TempDir::new().unwrap();
        let mut budget = Budget::load(directory.path());
        budget.record(1_000, GB);
        budget.record(10_000, GB);
        budget.record(10_030, GB);

        assert_eq!(budget.tracks_within(10_100, 3_600), 2);
        assert_eq!(budget.tracks_within(10_100, WINDOW), 3);
        assert_eq!(budget.tracks_within(10_100, 10), 0);
    }

    #[test]
    fn under_the_limit_there_is_nothing_to_wait_for() {
        let directory = TempDir::new().unwrap();
        let mut budget = Budget::load(directory.path());
        budget.record(1_000, 49 * GB);

        assert_eq!(budget.wait(2_000, 50 * GB), None);
    }

    #[test]
    fn no_limit_means_no_wait_whatever_was_written() {
        let directory = TempDir::new().unwrap();
        let mut budget = Budget::load(directory.path());
        budget.record(1_000, 500 * GB);

        assert_eq!(budget.wait(2_000, 0), None);
    }

    #[test]
    fn over_the_limit_the_wait_is_until_enough_has_left_the_window() {
        let directory = TempDir::new().unwrap();
        let mut budget = Budget::load(directory.path());
        // 30 GB at t = 1 h, 15 GB at t = 5 h, 10 GB at t = 9 h: 55 GB in all
        budget.record(3_600, 30 * GB);
        budget.record(18_000, 15 * GB);
        budget.record(32_400, 10 * GB);
        let now = 40_000;

        // The first 30 GB leaving brings it to 25 GB: that is enough, and it leaves at 1 h + 24 h
        assert_eq!(
            budget.wait(now, 50 * GB),
            Some(Duration::from_secs(3_600 + WINDOW - now))
        );
        // Under a limit of 20 GB, the second must leave as well
        assert_eq!(
            budget.wait(now, 20 * GB),
            Some(Duration::from_secs(18_000 + WINDOW - now))
        );
    }

    #[test]
    fn a_wait_lasts_a_second_at_least() {
        let directory = TempDir::new().unwrap();
        let mut budget = Budget::load(directory.path());
        budget.record(100, 60 * GB);

        assert_eq!(
            budget.wait(100 + WINDOW - 1, 50 * GB),
            Some(Duration::from_secs(1))
        );
    }

    #[test]
    fn ultra_patient_waits_after_eighty_tracks_and_again_after_the_next() {
        let directory = TempDir::new().unwrap();
        let mut budget = Budget::load(directory.path());
        for at in 1000..1079 {
            budget.record(at, 1);
        }
        assert_eq!(budget.ultra_wait(1079), None);
        budget.record(1079, 1);
        assert_eq!(budget.ultra_wait(1079), Some(Duration::from_secs(1800)));
        assert_eq!(budget.ultra_wait(2879), None);
        budget.record(2879, 1);
        assert_eq!(budget.ultra_wait(2879), Some(Duration::from_secs(1800)));
        assert_eq!(budget.ultra_wait(2879 + WINDOW), None);
    }

    #[test]
    fn files_of_the_same_minute_make_one_entry() {
        let directory = TempDir::new().unwrap();
        let mut budget = Budget::load(directory.path());

        for second in 0..50 {
            budget.record(6_000 + second, GB);
        }

        assert_eq!(budget.entries.len(), 1);
        assert_eq!(budget.used(6_100), 50 * GB);
    }

    #[test]
    fn what_was_written_survives_a_restart() {
        let directory = TempDir::new().unwrap();
        let mut budget = Budget::load(directory.path());
        for second in 1000..1100 {
            budget.record(second, GB);
        }
        assert_eq!(Budget::load(directory.path()).used(2_000), 0);
        assert_eq!(budget.used(2_000), 100 * GB);

        budget.snapshot().unwrap().save().unwrap();
        assert!(budget.snapshot().is_none());
        assert_eq!(Budget::load(directory.path()).used(2_000), 100 * GB);
    }

    #[test]
    fn what_is_older_than_a_day_is_forgotten_at_the_next_write() {
        let directory = TempDir::new().unwrap();
        let mut budget = Budget::load(directory.path());
        budget.record(1_000, 7 * GB);

        budget.record(1_000 + WINDOW + 10, GB);

        assert_eq!(budget.entries.len(), 1);
    }
}
