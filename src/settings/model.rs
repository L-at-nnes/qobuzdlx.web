//! The preferences a user can change from the interface.
//!
//! Credentials and the access password are deliberately not part of this file: it can be shared or
//! pasted into a bug report without leaking anything. Every group falls back to its defaults when
//! missing, so a file written by an older version keeps loading.

use std::path::{Path, PathBuf};
use std::time::Duration;

use rand::RngExt;

use serde::{Deserialize, Serialize};

/// Languages the interface is translated into.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    En,
    Fr,
}

/// Audio quality requested from Qobuz. Lower qualities are used when a release has no better.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    /// MP3, 320 kbps.
    Mp3,
    /// FLAC, 16 bit / 44.1 kHz.
    Flac16,
    /// FLAC, 24 bit up to 96 kHz.
    Flac24,
    /// FLAC, 24 bit up to 192 kHz.
    Flac24Max,
}

impl Quality {
    /// The `format_id` Qobuz knows this quality by.
    #[must_use]
    pub const fn format_id(self) -> u32 {
        match self {
            Self::Mp3 => 5,
            Self::Flac16 => 6,
            Self::Flac24 => 7,
            Self::Flac24Max => 27,
        }
    }

    #[must_use]
    pub const fn is_flac(self) -> bool {
        !matches!(self, Self::Mp3)
    }

    /// File extension of the audio files, with its leading dot.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        if self.is_flac() { ".flac" } else { ".mp3" }
    }
}

/// What to do when the file a track would be written to already exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DuplicateMode {
    /// Leave the existing file alone and count the track as skipped.
    Skip,
    /// Write the new file next to it under a numbered name.
    Rename,
    /// Replace the existing file.
    Overwrite,
}

/// How much the download log keeps. Each level contains the previous one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogDetail {
    /// Failures and the summary of each item.
    Errors,
    /// What is going on: item, track, quality, skipped files.
    Normal,
    /// Normal, plus the quality, size and speed of every track and every failed attempt.
    Detailed,
}

/// Size of a cover: a width in pixels, or the original file the label supplied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtworkSize {
    Original,
    Pixels(u16),
}

impl ArtworkSize {
    /// Sizes Qobuz serves; anything else is refused when settings are updated.
    pub const PIXEL_RANGE: std::ops::RangeInclusive<u16> = 50..=600;

    #[must_use]
    pub fn is_valid(self) -> bool {
        match self {
            Self::Original => true,
            Self::Pixels(width) => Self::PIXEL_RANGE.contains(&width),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum ArtworkSizeRepr {
    Pixels(u16),
    Named(String),
}

impl Serialize for ArtworkSize {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Original => ArtworkSizeRepr::Named("original".to_owned()),
            Self::Pixels(width) => ArtworkSizeRepr::Pixels(*width),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ArtworkSize {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match ArtworkSizeRepr::deserialize(deserializer)? {
            ArtworkSizeRepr::Pixels(width) => Ok(Self::Pixels(width)),
            ArtworkSizeRepr::Named(name) if name.eq_ignore_ascii_case("original") => {
                Ok(Self::Original)
            }
            // Older files stored the width as text
            ArtworkSizeRepr::Named(name) => name
                .parse()
                .map(Self::Pixels)
                .map_err(|_| serde::de::Error::custom(format!("unknown artwork size {name:?}"))),
        }
    }
}

/// Where a marker added to a track title goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarkerPosition {
    Prefix,
    Suffix,
}

/// A text appended to (or put before) the title of explicit or clean tracks, such as ` (Explicit)`.
/// The spaces are kept exactly as typed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TitleMarker {
    pub enabled: bool,
    pub text: String,
    pub position: MarkerPosition,
}

impl TitleMarker {
    fn new(text: &str) -> Self {
        Self {
            enabled: false,
            text: text.to_owned(),
            position: MarkerPosition::Suffix,
        }
    }
}

impl Default for TitleMarker {
    fn default() -> Self {
        Self::new("")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DownloadSettings {
    /// Where the music goes. Empty until the user picks a folder: the runtime default applies then.
    pub directory: PathBuf,
    pub quality: Quality,
    /// Where an album is written while it downloads, to be moved to `directory` once it is whole,
    /// so that a folder watched by another program only ever sees finished albums. Empty: albums
    /// are written in place.
    pub incomplete_directory: PathBuf,
}

impl Default for DownloadSettings {
    fn default() -> Self {
        Self {
            directory: PathBuf::new(),
            quality: Quality::Flac24Max,
            incomplete_directory: PathBuf::new(),
        }
    }
}

impl DownloadSettings {
    /// Whether albums are written apart until they are whole.
    #[must_use]
    pub fn is_staging(&self) -> bool {
        !self.incomplete_directory.as_os_str().is_empty()
    }

    /// Where the file that ends up at `path` is written meanwhile: `path` itself unless albums are
    /// staged, else the same place under the incomplete folder.
    #[must_use]
    pub fn staged(&self, path: &Path) -> PathBuf {
        if !self.is_staging() {
            return path.to_path_buf();
        }
        path.strip_prefix(&self.directory).map_or_else(
            |_| path.to_path_buf(),
            |inside| self.incomplete_directory.join(inside),
        )
    }

    /// Whether a file is in place, or waits in the incomplete folder to be.
    #[must_use]
    pub fn holds(&self, path: &Path) -> bool {
        path.exists() || self.staged(path).exists()
    }
}

/// Templates for folder and file names, with `%Variable%` placeholders.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Naming {
    pub artist: String,
    pub album: String,
    pub track: String,
    /// Track file name inside a compilation ("Various Artists"), which needs the track artist.
    pub compilation_track: String,
    pub playlist: String,
    /// Sub-folder of each disc of a multi-disc release. Empty: no sub-folder.
    pub disc: String,
    /// Name the album artist "A, B & C" when a release has several main artists.
    pub merge_artists: bool,
    /// Same, in the artist folder name. Only applies when `merge_artists` is on.
    pub merge_artists_in_folders: bool,
}

impl Default for Naming {
    fn default() -> Self {
        Self {
            artist: "%ArtistName%".to_owned(),
            album: "%AlbumTitle%".to_owned(),
            track: "%TrackNumber% - %TrackTitle%".to_owned(),
            compilation_track: "%TrackNumber% - %TrackArtist% - %TrackTitle%".to_owned(),
            playlist: "%PlaylistTitle%".to_owned(),
            disc: "CD %DiscNumber%".to_owned(),
            merge_artists: false,
            merge_artists_in_folders: false,
        }
    }
}

/// Which tags are written to the audio files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools)] // one switch per tag is the point of this group
pub struct Tags {
    pub album: bool,
    pub album_artist: bool,
    pub artist: bool,
    pub title: bool,
    pub track_number: bool,
    pub total_tracks: bool,
    pub disc_number: bool,
    pub total_discs: bool,
    pub genre: bool,
    pub year: bool,
    pub release_date: bool,
    pub composer: bool,
    pub copyright: bool,
    pub label: bool,
    pub isrc: bool,
    pub upc: bool,
    pub release_type: bool,
    pub explicit: bool,
    pub cover: bool,
    pub url: bool,
    pub comment: bool,
    /// Text of the comment. `%Description%` stands for the album description.
    pub comment_text: String,
    pub explicit_marker: TitleMarker,
    pub clean_marker: TitleMarker,
    /// Leave `(Original Mix)`, the version Qobuz gives a release as it is, out of titles, tags and
    /// file names. Any other version stays: it tells tracks apart.
    pub hide_original_mix: bool,
}

impl Default for Tags {
    fn default() -> Self {
        Self {
            album: true,
            album_artist: true,
            artist: true,
            title: true,
            track_number: true,
            total_tracks: true,
            disc_number: true,
            total_discs: true,
            genre: true,
            year: true,
            release_date: true,
            composer: true,
            copyright: true,
            label: true,
            isrc: true,
            upc: true,
            release_type: true,
            explicit: true,
            cover: true,
            url: true,
            comment: false,
            comment_text: String::new(),
            explicit_marker: TitleMarker::new(" (Explicit)"),
            clean_marker: TitleMarker::new(" (Clean)"),
            hide_original_mix: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Artwork {
    /// Cover embedded in each audio file.
    pub embedded_size: ArtworkSize,
    /// Cover saved next to the audio files.
    pub saved_size: ArtworkSize,
    pub save_to_disk: bool,
}

impl Default for Artwork {
    fn default() -> Self {
        Self {
            embedded_size: ArtworkSize::Pixels(600),
            saved_size: ArtworkSize::Pixels(600),
            save_to_disk: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools)] // independent switches
pub struct Advanced {
    /// Skip tracks Qobuz marks as not streamable.
    pub streamable_check: bool,
    /// Decode every downloaded FLAC to check it, and download it again when it is damaged.
    pub verify_integrity: bool,
    /// Write the checksum of FLAC files that carry none.
    pub fix_md5: bool,
    /// Download booklets and other bonus material of an album.
    pub download_goodies: bool,
    /// Number the tracks of a playlist by their position in it instead of in their album.
    pub playlist_positions: bool,
    /// Write an `.m3u8` file next to the tracks of a playlist.
    pub playlist_file: bool,
    /// Ask GitHub now and then whether a newer version has been released, and say so. Nothing is
    /// ever installed: the update stays the user's to make.
    pub update_check: bool,
    /// How many tracks of an album are downloaded at the same time. Qobuz serves a file at a modest
    /// speed per connection: several at once is what makes a large library finish in days, not weeks.
    pub parallel_tracks: u8,
    pub log_detail: LogDetail,
    pub duplicates: DuplicateMode,
}

impl Advanced {
    /// What `parallel_tracks` may be set to.
    pub const PARALLEL_TRACKS: std::ops::RangeInclusive<u8> = 1..=6;

    /// `parallel_tracks` held to its range: a file edited by hand cannot ask for a hundred.
    #[must_use]
    pub fn parallel(&self) -> usize {
        usize::from(
            self.parallel_tracks
                .clamp(*Self::PARALLEL_TRACKS.start(), *Self::PARALLEL_TRACKS.end()),
        )
    }
}

impl Default for Advanced {
    fn default() -> Self {
        Self {
            streamable_check: true,
            verify_integrity: true,
            fix_md5: false,
            download_goodies: true,
            playlist_positions: true,
            playlist_file: true,
            update_check: true,
            parallel_tracks: 2,
            log_detail: LogDetail::Normal,
            duplicates: DuplicateMode::Skip,
        }
    }
}

/// A wait drawn at random, each time, between two bounds in milliseconds. A fixed pause is a
/// pattern a server can recognise; a drawn one is not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Delay {
    pub min_ms: u32,
    pub max_ms: u32,
}

impl Delay {
    /// The longest wait that is accepted: one hour.
    pub const LIMIT_MS: u32 = 3_600_000;

    #[must_use]
    pub const fn new(min_ms: u32, max_ms: u32) -> Self {
        Self { min_ms, max_ms }
    }

    /// No wait at all.
    pub const NONE: Self = Self::new(0, 0);

    /// Whether the bounds are in order and not beyond the limit.
    #[must_use]
    pub const fn is_valid(self) -> bool {
        self.min_ms <= self.max_ms && self.max_ms <= Self::LIMIT_MS
    }

    /// The bounds as a file edited by hand may have left them: in order and within the limit.
    fn bounds(self) -> (u32, u32) {
        let max = self.max_ms.min(Self::LIMIT_MS);
        (self.min_ms.min(max), max)
    }

    /// A wait between the bounds, drawn now.
    #[must_use]
    pub fn pick(self) -> Duration {
        let (min, max) = self.bounds();
        Duration::from_millis(u64::from(rand::rng().random_range(min..=max)))
    }

    /// The shortest wait the bounds allow.
    #[must_use]
    pub fn shortest(self) -> Duration {
        Duration::from_millis(u64::from(self.bounds().0))
    }
}

impl Default for Delay {
    fn default() -> Self {
        Self::NONE
    }
}

/// Hours of the day when nothing is downloaded, from a start to an end that may be on the next day
/// (23:00 to 07:00). The time of the day is the one of the person who set it: `utc_offset_minutes`
/// says how far that is from UTC, because the server may be anywhere (a container runs on UTC).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuietHours {
    pub enabled: bool,
    /// Minutes since midnight, 0 to 1439.
    pub from_minute: u16,
    pub to_minute: u16,
    /// Local time minus UTC, in minutes: 60 for UTC+1, -300 for UTC-5.
    pub utc_offset_minutes: i16,
    /// IANA zone from the browser. The fixed offset is a fallback for older settings.
    pub timezone: Option<String>,
}

impl QuietHours {
    const DAY: u64 = 86_400;
    /// The largest offset from UTC there is, UTC+14, in minutes.
    pub const OFFSET_LIMIT_MINUTES: i16 = 840;

    pub const OFF: Self = Self {
        enabled: false,
        from_minute: 23 * 60,
        to_minute: 7 * 60,
        utc_offset_minutes: 0,
        timezone: None,
    };

    #[must_use]
    pub const fn is_valid(&self) -> bool {
        self.from_minute < 1440
            && self.to_minute < 1440
            && self.utc_offset_minutes >= -Self::OFFSET_LIMIT_MINUTES
            && self.utc_offset_minutes <= Self::OFFSET_LIMIT_MINUTES
    }

    /// How long until the quiet hours end, when `now` (Unix seconds) is inside them. `None` outside
    /// them, when they are off, and when they start and end at the same minute (an empty span).
    #[must_use]
    pub fn remaining(&self, now: u64) -> Option<Duration> {
        if !self.enabled || !self.is_valid() || self.from_minute == self.to_minute {
            return None;
        }
        if let Some(zone) = self
            .timezone
            .as_deref()
            .and_then(|name| jiff::tz::TimeZone::get(name).ok())
        {
            return self.remaining_in_zone(now, &zone);
        }
        let offset = i64::from(self.utc_offset_minutes) * 60;
        let local = i64::try_from(now)
            .unwrap_or(i64::MAX)
            .saturating_add(offset);
        let second_of_day =
            u64::try_from(local.rem_euclid(i64::try_from(Self::DAY).unwrap_or(0))).unwrap_or(0);
        let (from, to) = (
            u64::from(self.from_minute) * 60,
            u64::from(self.to_minute) * 60,
        );
        let inside = if from < to {
            (from..to).contains(&second_of_day)
        } else {
            second_of_day >= from || second_of_day < to
        };
        if !inside {
            return None;
        }
        let wait = if second_of_day < to {
            to - second_of_day
        } else {
            Self::DAY - second_of_day + to
        };
        Some(Duration::from_secs(wait))
    }

    fn remaining_in_zone(&self, now: u64, zone: &jiff::tz::TimeZone) -> Option<Duration> {
        let now = jiff::Timestamp::from_second(i64::try_from(now).ok()?).ok()?;
        let today = zone.to_datetime(now).date();
        let clock = |date: jiff::civil::Date, minutes: u16| {
            let hour = i8::try_from(minutes / 60).ok()?;
            let minute = i8::try_from(minutes % 60).ok()?;
            Some(date.at(hour, minute, 0, 0))
        };
        let starts = [
            Some(today),
            today.checked_sub(jiff::Span::new().days(1)).ok(),
        ];
        for day in starts.into_iter().flatten() {
            let end_day = if self.from_minute < self.to_minute {
                day
            } else {
                day.checked_add(jiff::Span::new().days(1)).ok()?
            };
            let from = zone
                .to_ambiguous_timestamp(clock(day, self.from_minute)?)
                .compatible()
                .ok()?;
            let to = zone
                .to_ambiguous_timestamp(clock(end_day, self.to_minute)?)
                .later()
                .ok()?;
            if (from..to).contains(&now) {
                return Some(Duration::from_secs(
                    u64::try_from(to.as_second() - now.as_second()).ok()?,
                ));
            }
        }
        None
    }
}

impl Default for QuietHours {
    fn default() -> Self {
        Self::OFF
    }
}

/// How gently Qobuz is asked for things. Qobuz publishes no limit: these waits keep a large queue
/// from looking like a machine going as fast as it can.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RateLimit {
    /// Before each track that has to be asked for. A file already in place costs no wait.
    pub between_tracks: Delay,
    /// Between two albums, and between two items of the queue.
    pub between_albums: Delay,
    /// A long break is taken as soon as any of these is reached since the last one. `0`: that
    /// condition is not used.
    pub break_after_tracks: u32,
    pub break_after_albums: u32,
    /// Megabytes written, a megabyte being a million bytes.
    pub break_after_megabytes: u32,
    pub break_length: Delay,
    /// First wait after Qobuz answered "too many requests"; it doubles each time it happens again
    /// without an item going well in between.
    pub cooldown_ms: u32,
    /// The most that is received per second, all the tracks downloading at once together, in
    /// megabytes (a million bytes). `0`: no limit.
    pub max_speed_mb: u32,
    /// The most that is written in any 24 hours, in gigabytes (a billion bytes). When it is reached
    /// the queue waits until enough of the day has gone by, and goes on by itself. `0`: no limit.
    pub daily_limit_gb: u32,
    /// Track downloads started in any hour. Zero disables the hourly limit.
    pub tracks_per_hour: u32,
    /// Add a 30-minute wait per track after 80 tracks in the last 24 hours.
    pub ultra_patient: bool,
    /// Hours of the day when nothing is downloaded.
    pub quiet_hours: QuietHours,
}

impl RateLimit {
    /// The most tracks, albums and megabytes that a break condition may be set to.
    pub const BREAK_TRACKS_LIMIT: u32 = 100_000;
    pub const BREAK_ALBUMS_LIMIT: u32 = 10_000;
    pub const BREAK_MEGABYTES_LIMIT: u32 = 10_000_000;
    /// The cooldown can double up to this many times its first value.
    pub const COOLDOWN_DOUBLINGS: u32 = 6;
    /// The highest speed limit that may be set, in megabytes per second.
    pub const SPEED_LIMIT_MAX_MB: u32 = 10_000;
    /// The highest daily limit that may be set, in gigabytes.
    pub const DAILY_LIMIT_MAX_GB: u32 = 100_000;
    pub const TRACKS_PER_HOUR_MAX: u32 = 1000;

    /// No wait anywhere but after Qobuz asked for one, for programs that talk to a server of their
    /// own.
    #[must_use]
    pub const fn off() -> Self {
        Self {
            between_tracks: Delay::NONE,
            between_albums: Delay::NONE,
            break_after_tracks: 0,
            break_after_albums: 0,
            break_after_megabytes: 0,
            break_length: Delay::NONE,
            cooldown_ms: 1000,
            max_speed_mb: 0,
            daily_limit_gb: 0,
            tracks_per_hour: 0,
            ultra_patient: false,
            quiet_hours: QuietHours::OFF,
        }
    }

    /// The shortest wait after a refusal. Without one, an item Qobuz refuses would be asked for
    /// again at once, in a loop, which is the very thing Qobuz is refusing.
    pub const COOLDOWN_MIN_MS: u32 = 1000;

    #[must_use]
    pub const fn is_valid(&self) -> bool {
        self.between_tracks.is_valid()
            && self.between_albums.is_valid()
            && self.break_length.is_valid()
            && self.break_after_tracks <= Self::BREAK_TRACKS_LIMIT
            && self.break_after_albums <= Self::BREAK_ALBUMS_LIMIT
            && self.break_after_megabytes <= Self::BREAK_MEGABYTES_LIMIT
            && self.cooldown_ms >= Self::COOLDOWN_MIN_MS
            && self.cooldown_ms <= Delay::LIMIT_MS
            && self.max_speed_mb <= Self::SPEED_LIMIT_MAX_MB
            && self.daily_limit_gb <= Self::DAILY_LIMIT_MAX_GB
            && self.tracks_per_hour <= Self::TRACKS_PER_HOUR_MAX
            && self.quiet_hours.is_valid()
    }

    /// How long to wait after Qobuz said "too many requests" for the `strikes`-th time in a row
    /// (from 1).
    #[must_use]
    pub fn cooldown(&self, strikes: u32) -> Duration {
        let doublings = strikes.saturating_sub(1).min(Self::COOLDOWN_DOUBLINGS);
        // A file written before the wait had a minimum may hold none at all
        let base = if self.cooldown_ms == 0 {
            Self::COOLDOWN_MIN_MS
        } else {
            self.cooldown_ms
        };
        let wait = u64::from(base) << doublings;
        Duration::from_millis(wait.min(u64::from(Delay::LIMIT_MS)))
    }

    /// The speed limit in bytes per second, `0` when there is none.
    #[must_use]
    pub fn max_speed(&self) -> u64 {
        u64::from(self.max_speed_mb.min(Self::SPEED_LIMIT_MAX_MB)) * 1_000_000
    }

    /// The daily limit in bytes, `0` when there is none.
    #[must_use]
    pub fn daily_limit(&self) -> u64 {
        u64::from(self.daily_limit_gb.min(Self::DAILY_LIMIT_MAX_GB)) * 1_000_000_000
    }

    /// The longest wait after Qobuz could not be reached.
    pub const OUTAGE_MAX: Duration = Duration::from_secs(600);

    /// How long to wait after Qobuz could not be reached for the `outages`-th time in a row (from 1):
    /// a sixth of the cooldown (10 s by default), doubled each time, ten minutes at most. A network
    /// that blinks is not Qobuz asking to slow down, and is not waited for as long; the two are
    /// counted apart, so that one does not lengthen the other.
    #[must_use]
    pub fn outage_wait(&self, outages: u32) -> Duration {
        let doublings = outages.saturating_sub(1).min(Self::COOLDOWN_DOUBLINGS);
        let base = u64::from(self.cooldown_ms.max(Self::COOLDOWN_MIN_MS)) / 6;
        Duration::from_millis(base << doublings).min(Self::OUTAGE_MAX)
    }
}

impl Default for RateLimit {
    fn default() -> Self {
        Self {
            between_tracks: Delay::new(2000, 6000),
            between_albums: Delay::new(20_000, 60_000),
            break_after_tracks: 40,
            break_after_albums: 4,
            break_after_megabytes: 1500,
            break_length: Delay::new(300_000, 600_000),
            cooldown_ms: 300_000,
            max_speed_mb: 5,
            daily_limit_gb: 25,
            tracks_per_hour: 60,
            ultra_patient: false,
            quiet_hours: QuietHours::OFF,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// `None` until chosen: the interface then follows the browser's language.
    pub language: Option<Language>,
    pub download: DownloadSettings,
    pub naming: Naming,
    pub tags: Tags,
    pub artwork: Artwork,
    pub advanced: Advanced,
    pub rate_limit: RateLimit,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_at_once_are_held_to_their_range() {
        let mut advanced = Advanced::default();
        assert_eq!(advanced.parallel(), 2);

        advanced.parallel_tracks = 0;
        assert_eq!(advanced.parallel(), 1);
        advanced.parallel_tracks = 200;
        assert_eq!(advanced.parallel(), 6);
    }

    #[test]
    fn the_speed_is_limited_by_default_and_the_limit_is_in_megabytes() {
        assert_eq!(RateLimit::default().max_speed(), 5_000_000);
        assert_eq!(RateLimit::off().max_speed(), 0);
        assert_eq!(RateLimit::default().daily_limit(), 25_000_000_000);
        assert_eq!(RateLimit::off().daily_limit(), 0);
        assert!(
            !RateLimit {
                daily_limit_gb: RateLimit::DAILY_LIMIT_MAX_GB + 1,
                ..RateLimit::default()
            }
            .is_valid()
        );
        let high = RateLimit {
            max_speed_mb: RateLimit::SPEED_LIMIT_MAX_MB + 1,
            ..RateLimit::default()
        };
        assert!(!high.is_valid());
        assert!(
            RateLimit {
                max_speed_mb: 0,
                ..RateLimit::default()
            }
            .is_valid()
        );
    }

    const HOUR: u64 = 3600;

    fn quiet(from: u16, to: u16, offset: i16) -> QuietHours {
        QuietHours {
            enabled: true,
            from_minute: from * 60,
            to_minute: to * 60,
            utc_offset_minutes: offset,
            timezone: None,
        }
    }

    fn secs(hours: f64) -> Duration {
        Duration::from_secs_f64(hours * 3600.0)
    }

    #[test]
    fn quiet_hours_within_a_day_hold_from_their_start_until_their_end() {
        let hours = quiet(9, 17, 0);

        assert_eq!(hours.remaining(8 * HOUR + 59 * 60), None);
        assert_eq!(hours.remaining(9 * HOUR), Some(secs(8.0)));
        assert_eq!(hours.remaining(12 * HOUR), Some(secs(5.0)));
        assert_eq!(hours.remaining(17 * HOUR), None, "the end is outside");
        // The same on any other day
        assert_eq!(hours.remaining(40 * 86_400 + 12 * HOUR), Some(secs(5.0)));
    }

    #[test]
    fn quiet_hours_over_midnight_hold_on_both_sides_of_it() {
        let night = quiet(23, 7, 0);

        assert_eq!(night.remaining(12 * HOUR), None);
        assert_eq!(night.remaining(22 * HOUR + 59 * 60), None);
        assert_eq!(night.remaining(23 * HOUR + 30 * 60), Some(secs(7.5)));
        assert_eq!(night.remaining(0), Some(secs(7.0)));
        assert_eq!(night.remaining(3 * HOUR), Some(secs(4.0)));
        assert_eq!(night.remaining(7 * HOUR), None);
    }

    #[test]
    fn quiet_hours_are_those_of_the_time_zone_they_were_set_in() {
        // UTC+2: 22:00 UTC is midnight there, seven hours before the end of the night
        assert_eq!(quiet(23, 7, 120).remaining(22 * HOUR), Some(secs(7.0)));
        // UTC-5: 05:00 UTC is midnight there
        assert_eq!(quiet(23, 7, -300).remaining(5 * HOUR), Some(secs(7.0)));
        // 12:00 UTC is 14:00 in UTC+2: outside the night
        assert_eq!(quiet(23, 7, 120).remaining(12 * HOUR), None);
    }

    #[test]
    fn quiet_hours_that_are_off_or_empty_or_invalid_hold_nothing() {
        let off = QuietHours {
            enabled: false,
            ..quiet(0, 23, 0)
        };
        assert_eq!(off.remaining(5 * HOUR), None);
        assert_eq!(quiet(8, 8, 0).remaining(8 * HOUR), None, "an empty span");
        let broken = QuietHours {
            from_minute: 2000,
            ..quiet(0, 23, 0)
        };
        assert!(!broken.is_valid());
        assert_eq!(broken.remaining(5 * HOUR), None);
        assert!(!quiet(1, 2, 900).is_valid());
        assert!(quiet(1, 2, -840).is_valid());
        assert!(
            !RateLimit {
                quiet_hours: broken,
                ..RateLimit::default()
            }
            .is_valid()
        );
    }

    #[test]
    fn quiet_hours_keep_the_same_clock_across_dst() {
        let mut hours = quiet(23, 7, 60);
        hours.timezone = Some("Europe/Paris".to_owned());
        let at = |text: &str| {
            u64::try_from(text.parse::<jiff::Timestamp>().unwrap().as_second()).unwrap()
        };

        assert_eq!(
            hours.remaining(at("2026-01-01T22:00:00Z")),
            Some(Duration::from_secs(8 * HOUR))
        );
        assert_eq!(
            hours.remaining(at("2026-07-01T21:00:00Z")),
            Some(Duration::from_secs(8 * HOUR))
        );
        assert_eq!(
            hours.remaining(at("2026-03-28T22:00:00Z")),
            Some(Duration::from_secs(7 * HOUR))
        );
        assert_eq!(
            hours.remaining(at("2026-10-24T21:00:00Z")),
            Some(Duration::from_secs(9 * HOUR))
        );
    }

    #[test]
    fn quiet_hours_are_off_by_default() {
        assert!(!RateLimit::default().quiet_hours.enabled);
        assert!(RateLimit::default().quiet_hours.is_valid());
        assert_eq!(RateLimit::default().quiet_hours.remaining(3 * HOUR), None);
    }

    #[test]
    fn settings_written_before_the_limits_take_their_defaults() {
        let old = r#"{ "rate_limit": { "cooldown_ms": 90000, "break_after_albums": 4 } }"#;

        let settings: Settings = serde_json::from_str(old).unwrap();

        // What the file said is kept, what it did not hold is the default
        assert_eq!(settings.rate_limit.cooldown_ms, 90_000);
        assert_eq!(settings.rate_limit.break_after_albums, 4);
        assert_eq!(settings.rate_limit.max_speed_mb, 5);
        assert_eq!(settings.rate_limit.daily_limit_gb, 25);
        assert_eq!(settings.rate_limit.tracks_per_hour, 60);
        assert!(!settings.rate_limit.ultra_patient);
        assert!(!settings.rate_limit.quiet_hours.enabled);
    }

    #[test]
    fn a_network_outage_is_waited_for_less_than_a_cooldown_and_is_capped() {
        let limits = RateLimit::default();

        // A sixth of the 300 s cooldown, doubled each time, ten minutes at most
        assert_eq!(limits.outage_wait(1), Duration::from_secs(50));
        assert_eq!(limits.outage_wait(2), Duration::from_secs(100));
        assert_eq!(limits.outage_wait(3), Duration::from_secs(200));
        assert_eq!(limits.outage_wait(7), RateLimit::OUTAGE_MAX);
        assert_eq!(limits.outage_wait(1000), RateLimit::OUTAGE_MAX);
        assert!(limits.outage_wait(1) < limits.cooldown(1));
        // A cooldown set very short does not make the wait vanish
        let hasty = RateLimit {
            cooldown_ms: RateLimit::COOLDOWN_MIN_MS,
            ..limits
        };
        assert!(hasty.outage_wait(1) > Duration::ZERO);
    }

    #[test]
    fn a_delay_is_drawn_between_its_bounds() {
        let delay = Delay::new(100, 200);

        for _ in 0..200 {
            let wait = delay.pick();
            assert!(wait >= Duration::from_millis(100) && wait <= Duration::from_millis(200));
        }
        assert_eq!(delay.shortest(), Duration::from_millis(100));
        assert_eq!(Delay::NONE.pick(), Duration::ZERO);
    }

    #[test]
    fn a_delay_edited_by_hand_cannot_panic_or_run_for_days() {
        let reversed = Delay::new(500, 100);
        let huge = Delay::new(0, u32::MAX);

        assert!(!reversed.is_valid() && !huge.is_valid());
        assert_eq!(reversed.pick(), Duration::from_millis(100));
        assert!(huge.pick() <= Duration::from_millis(u64::from(Delay::LIMIT_MS)));
    }

    #[test]
    fn the_cooldown_doubles_up_to_a_bound() {
        let limits = RateLimit {
            cooldown_ms: 1000,
            ..RateLimit::off()
        };

        assert_eq!(limits.cooldown(1), Duration::from_secs(1));
        assert_eq!(limits.cooldown(2), Duration::from_secs(2));
        assert_eq!(limits.cooldown(4), Duration::from_secs(8));
        assert_eq!(limits.cooldown(500), Duration::from_secs(64));
        let long = RateLimit {
            cooldown_ms: Delay::LIMIT_MS,
            ..RateLimit::off()
        };
        assert_eq!(
            long.cooldown(7),
            Duration::from_millis(u64::from(Delay::LIMIT_MS))
        );
    }

    #[test]
    fn the_defaults_are_valid_and_a_file_without_the_group_gets_them() {
        assert!(RateLimit::default().is_valid());
        assert!(RateLimit::off().is_valid());
        let settings: Settings = serde_json::from_str(r#"{"advanced":{}}"#).unwrap();
        assert_eq!(settings.rate_limit, RateLimit::default());
    }

    #[test]
    fn a_group_missing_a_field_keeps_the_default_of_that_field() {
        let settings: Settings =
            serde_json::from_str(r#"{"rate_limit":{"break_after_albums":50}}"#).unwrap();

        assert_eq!(settings.rate_limit.break_after_albums, 50);
        assert_eq!(
            settings.rate_limit.between_albums,
            RateLimit::default().between_albums
        );
    }

    #[test]
    fn the_conditions_of_a_break_are_held_to_their_limits() {
        let mut limits = RateLimit::default();
        assert!(limits.break_after_tracks > 0 && limits.break_after_albums > 0);
        assert!(limits.break_after_megabytes > 0);

        limits.break_after_tracks = RateLimit::BREAK_TRACKS_LIMIT + 1;
        assert!(!limits.is_valid());
        limits.break_after_tracks = 0;
        limits.break_after_albums = RateLimit::BREAK_ALBUMS_LIMIT + 1;
        assert!(!limits.is_valid());
        limits.break_after_albums = 0;
        limits.break_after_megabytes = RateLimit::BREAK_MEGABYTES_LIMIT + 1;
        assert!(!limits.is_valid());
        limits.break_after_megabytes = RateLimit::BREAK_MEGABYTES_LIMIT;
        assert!(limits.is_valid());
    }

    #[test]
    fn an_empty_file_gives_the_defaults() {
        let settings: Settings = serde_json::from_str("{}").unwrap();

        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn a_partial_file_keeps_the_defaults_of_what_it_leaves_out() {
        let settings: Settings = serde_json::from_str(
            r#"{ "naming": { "album": "%Year% - %AlbumTitle%" }, "download": { "quality": "flac16" } }"#,
        )
        .unwrap();

        assert_eq!(settings.naming.album, "%Year% - %AlbumTitle%");
        assert_eq!(settings.naming.track, Naming::default().track);
        assert_eq!(settings.download.quality, Quality::Flac16);
        assert_eq!(
            settings.download.directory,
            DownloadSettings::default().directory
        );
    }

    #[test]
    fn unknown_keys_are_ignored() {
        let settings: Settings = serde_json::from_str(
            r#"{ "theme": "dark", "tags": { "retired": true, "genre": false } }"#,
        )
        .unwrap();

        assert!(!settings.tags.genre);
        assert!(settings.tags.album);
    }

    #[test]
    fn settings_survive_a_round_trip() {
        let settings = Settings {
            language: Some(Language::Fr),
            advanced: Advanced {
                duplicates: DuplicateMode::Rename,
                ..Advanced::default()
            },
            artwork: Artwork {
                embedded_size: ArtworkSize::Original,
                ..Artwork::default()
            },
            tags: Tags {
                explicit_marker: TitleMarker {
                    enabled: true,
                    ..TitleMarker::default()
                },
                ..Tags::default()
            },
            ..Settings::default()
        };

        let json = serde_json::to_string(&settings).unwrap();

        assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), settings);
    }

    #[test]
    fn enums_are_written_as_readable_words() {
        let json = serde_json::to_value(Settings::default()).unwrap();

        assert_eq!(json["download"]["quality"], "flac24_max");
        assert_eq!(json["advanced"]["duplicates"], "skip");
        assert_eq!(json["advanced"]["log_detail"], "normal");
        assert_eq!(json["tags"]["explicit_marker"]["position"], "suffix");
    }

    #[test]
    fn what_is_downloaded_without_a_choice_is_the_highest_flac() {
        let settings = Settings::default();

        assert_eq!(settings.download.quality, Quality::Flac24Max);
        assert!(settings.download.quality.is_flac());
        // And a settings file that says nothing about it gets the same
        let read: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(read.download.quality, Quality::Flac24Max);
    }

    #[test]
    fn qualities_map_to_the_format_ids_and_extensions_of_qobuz() {
        let expected = [
            (Quality::Mp3, 5, ".mp3"),
            (Quality::Flac16, 6, ".flac"),
            (Quality::Flac24, 7, ".flac"),
            (Quality::Flac24Max, 27, ".flac"),
        ];

        for (quality, format_id, extension) in expected {
            assert_eq!(quality.format_id(), format_id);
            assert_eq!(quality.extension(), extension);
        }
    }

    #[test]
    fn log_levels_are_ordered_by_how_much_they_keep() {
        assert!(LogDetail::Errors < LogDetail::Normal);
        assert!(LogDetail::Normal < LogDetail::Detailed);
    }

    #[test]
    fn an_artwork_size_is_a_number_or_the_word_original() {
        let sizes: Vec<ArtworkSize> =
            serde_json::from_str(r#"[600, "original", "300", "Original"]"#).unwrap();

        assert_eq!(
            sizes,
            [
                ArtworkSize::Pixels(600),
                ArtworkSize::Original,
                ArtworkSize::Pixels(300),
                ArtworkSize::Original
            ]
        );
        assert_eq!(
            serde_json::to_string(&ArtworkSize::Pixels(300)).unwrap(),
            "300"
        );
        assert_eq!(
            serde_json::to_string(&ArtworkSize::Original).unwrap(),
            "\"original\""
        );
    }

    #[test]
    fn an_unknown_artwork_size_is_rejected() {
        assert!(serde_json::from_str::<ArtworkSize>(r#""huge""#).is_err());
    }

    #[test]
    fn only_sizes_qobuz_serves_are_valid() {
        assert!(ArtworkSize::Original.is_valid());
        assert!(ArtworkSize::Pixels(50).is_valid());
        assert!(ArtworkSize::Pixels(600).is_valid());
        assert!(!ArtworkSize::Pixels(49).is_valid());
        assert!(!ArtworkSize::Pixels(601).is_valid());
    }
}
