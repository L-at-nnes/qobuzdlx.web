mod common;

use std::collections::BTreeSet;
use std::ops::Deref;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use common::catalogue::{Catalogue, page};
use common::{Recorder, Reply, TINY_JPEG, flac_bytes};
use qobuzdlx::download::{
    Covers, Display, Environment, Fetcher, ItemKind, Job, JobError, JobSetup, LogEvent, Outcome,
    QueueItem, Refusals, Tuning,
};
use qobuzdlx::settings::{Quality, RateLimit, Settings};
use serde_json::json;
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

/// A small Qobuz and everything a job needs around it.
struct Rig {
    catalogue: Catalogue,
    music: TempDir,
    recorder: Arc<Recorder>,
    cancel: CancellationToken,
    skip: Arc<AtomicBool>,
    settings: Settings,
}

impl Deref for Rig {
    type Target = Catalogue;

    fn deref(&self) -> &Catalogue {
        &self.catalogue
    }
}

impl Rig {
    async fn new() -> Self {
        Self {
            catalogue: Catalogue::new().await,
            music: TempDir::new().unwrap(),
            recorder: Arc::new(Recorder::default()),
            cancel: CancellationToken::new(),
            skip: Arc::new(AtomicBool::new(false)),
            settings: Settings {
                rate_limit: RateLimit::off(),
                ..Settings::default()
            },
        }
    }

    fn music_path(&self) -> std::path::PathBuf {
        self.music.path().to_path_buf()
    }

    fn item(kind: ItemKind, ref_id: &str) -> QueueItem {
        QueueItem::new(
            format!("https://play.qobuz.com/x/{ref_id}"),
            kind,
            ref_id.to_owned(),
            Display {
                label: Some("An item".into()),
                ..Display::default()
            },
        )
    }

    async fn run(&self, kind: ItemKind, ref_id: &str) -> (Result<(), JobError>, Outcome) {
        self.run_item(&Self::item(kind, ref_id)).await
    }

    async fn run_item(&self, item: &QueueItem) -> (Result<(), JobError>, Outcome) {
        let mut settings = self.settings.clone();
        settings.download.directory = self.music_path();
        settings.download.quality = Quality::Flac16;
        let http = wreq::Client::new();
        let mut job = Job::new(
            JobSetup {
                env: Environment {
                    client: self.client.clone(),
                    fetcher: Fetcher::new(http.clone(), Duration::from_secs(5)),
                    tuning: Tuning {
                        attempts_per_quality: 2,
                        backoff: Duration::ZERO,
                    },
                    refusals: Refusals::default(),
                },
                settings,
                reporter: self.recorder.clone(),
                cancel: self.cancel.clone(),
                skip: Arc::clone(&self.skip),
                covers: Covers::new(http),
                user_id: 99,
            },
            item,
        );
        let result = job.run(item).await;
        (result, job.into_outcome())
    }

    fn file(&self, relative: &str) -> std::path::PathBuf {
        self.music.path().join(relative)
    }
}

const KIND_OF_BLUE: [(u64, u32, &str); 3] = [
    (11, 1, "So What"),
    (12, 2, "Freddie Freeloader"),
    (13, 3, "Blue in Green"),
];

// ─── Album ───

#[tokio::test]
async fn album_tracks_are_fetched_again_only_when_the_listing_is_missing_metadata() {
    let rig = Rig::new().await;
    rig.add_album("alb", "Album", "Artist", &[(11, 1, "One"), (12, 2, "Two")]);
    {
        let mut albums = rig.albums.lock().unwrap();
        let tracks = albums["alb"]["tracks"]["items"].as_array().unwrap();
        let mut full = tracks[0].clone();
        full["streamable"] = json!(true);
        full["parental_warning"] = json!(false);
        full["duration"] = json!(60);
        full["isrc"] = json!("TEST00000001");
        full["url"] = json!("https://play.qobuz.com/track/11");
        full["performer"] = json!({"id": 1, "name": "Artist"});
        full["composer"] = json!({"id": 2, "name": "Composer"});
        full["album"] = json!({"id": "alb", "release_date_original": "2026-01-01"});
        albums.get_mut("alb").unwrap()["tracks"]["items"][0] = full;
    }

    let (result, outcome) = rig.run(ItemKind::Album, "alb").await;
    result.unwrap();
    assert_eq!(outcome.downloaded, 2);
    let calls = rig.server.calls_to("/api/track/get");
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].param("track_id"), "12");
}

#[tokio::test]
async fn an_album_missing_its_advertised_track_list_fails() {
    let rig = Rig::new().await;
    rig.server.on("/api/album/get", |_| {
        Reply::json(json!({
            "id": "alb", "title": "Album", "tracks_count": 12, "streamable": true
        }))
    });

    let (result, outcome) = rig.run(ItemKind::Album, "alb").await;
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("announced 12 tracks")
    );
    assert_eq!(outcome.downloaded, 0);
}

/// Answers `album/get` with the album of the rig, but without its tracks until `listed_from` calls
/// have been made, and with the ids of its tracks when they are asked for apart.
fn withhold_the_listing(rig: &Rig, listed_from: usize) {
    let whole = rig.albums.lock().unwrap()["alb"].clone();
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    rig.server.on("/api/album/get", move |call| {
        if call.param("extra") == "track_ids" {
            let ids: Vec<u64> = whole["tracks"]["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|track| track["id"].as_u64().unwrap())
                .collect();
            return Reply::json(json!({ "id": "alb", "track_ids": ids }));
        }
        let mut album = whole.clone();
        if calls.fetch_add(1, Ordering::SeqCst) + 1 < listed_from {
            album["tracks"] = json!(null);
        }
        Reply::json(album)
    });
}

#[tokio::test]
async fn an_album_whose_listing_comes_back_empty_once_is_asked_for_again() {
    let rig = Rig::new().await;
    rig.add_album("alb", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE);
    withhold_the_listing(&rig, 2);

    let (result, outcome) = rig.run(ItemKind::Album, "alb").await;

    result.unwrap();
    assert_eq!(outcome.downloaded, 3);
}

#[tokio::test]
async fn an_album_whose_listing_stays_empty_is_had_track_by_track() {
    let rig = Rig::new().await;
    rig.add_album("alb", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE);
    withhold_the_listing(&rig, usize::MAX);

    let (result, outcome) = rig.run(ItemKind::Album, "alb").await;

    result.unwrap();
    assert_eq!(outcome.downloaded, 3);
    // The fake's tracks are too bare to be trusted as they are, so each is asked for again when it is
    // downloaded: what matters is that every track was found by its id
    let asked: BTreeSet<_> = rig
        .server
        .calls_to("/api/track/get")
        .iter()
        .map(|call| call.param("track_id").to_owned())
        .collect();
    assert_eq!(
        asked,
        BTreeSet::from(["11".into(), "12".into(), "13".into()])
    );
}

#[tokio::test]
async fn an_album_with_no_listing_and_no_ids_still_fails_and_says_why() {
    let rig = Rig::new().await;
    rig.add_album("alb", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE);
    let whole = rig.albums.lock().unwrap()["alb"].clone();
    rig.server.on("/api/album/get", move |_| {
        let mut album = whole.clone();
        album["tracks"] = json!(null);
        Reply::json(album)
    });

    let (result, outcome) = rig.run(ItemKind::Album, "alb").await;

    let message = result.unwrap_err().to_string();
    assert!(message.contains("announced 3 tracks"), "{message}");
    assert!(
        message.contains("may not be available to this account"),
        "{message}"
    );
    assert_eq!(outcome.downloaded, 0);
}

#[tokio::test]
async fn an_album_found_whole_on_the_disk_costs_its_listing_and_nothing_else() {
    let rig = Rig::new().await;
    rig.add_album("alb", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE);
    let (first, _) = rig.run(ItemKind::Album, "alb").await;
    first.unwrap();
    let asked = |path: &str| rig.server.count(path);
    let before = (
        asked("/api/album/get"),
        asked("/api/track/get"),
        asked("/api/track/getFileUrl"),
        asked("/cdn/cover"),
        asked("/cdn/audio"),
    );
    assert!(before.3 >= 1, "the cover was fetched the first time");

    let (again, outcome) = rig.run(ItemKind::Album, "alb").await;

    again.unwrap();
    assert_eq!((outcome.downloaded, outcome.skipped), (0, 3));
    assert_eq!(
        (
            asked("/api/album/get"),
            asked("/api/track/get"),
            asked("/api/track/getFileUrl"),
            asked("/cdn/cover"),
            asked("/cdn/audio"),
        ),
        (before.0 + 1, before.1, before.2, before.3, before.4),
        "one request for the listing: no track, no file, no picture"
    );
}

#[tokio::test]
async fn a_track_missing_from_an_album_on_the_disk_still_gets_its_cover() {
    let rig = Rig::new().await;
    rig.add_album("alb", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE);
    let (first, _) = rig.run(ItemKind::Album, "alb").await;
    first.unwrap();
    let covers = rig.server.count("/cdn/cover");
    std::fs::remove_file(rig.file("Miles Davis/Kind of Blue/2 - Freddie Freeloader.flac")).unwrap();

    let (again, outcome) = rig.run(ItemKind::Album, "alb").await;

    again.unwrap();
    assert_eq!((outcome.downloaded, outcome.skipped), (1, 2));
    assert_eq!(
        rig.server.count("/cdn/cover"),
        covers + 1,
        "the track that is fetched has its picture"
    );
}

#[tokio::test]
async fn two_tracks_the_templates_give_the_same_name_are_both_downloaded() {
    let mut rig = Rig::new().await;
    // No track number in the name, and two movements with the same title
    rig.settings.naming.track = "%TrackTitle%".to_owned();
    rig.add_album(
        "alb",
        "Sonatas",
        "Artist",
        &[(31, 1, "Allegro"), (32, 2, "Adagio"), (33, 3, "Allegro")],
    );

    let (result, outcome) = rig.run(ItemKind::Album, "alb").await;

    result.unwrap();
    assert_eq!((outcome.downloaded, outcome.skipped), (3, 0));
    assert!(rig.file("Artist/Sonatas/Allegro.flac").exists());
    assert!(rig.file("Artist/Sonatas/Adagio.flac").exists());
    assert!(
        rig.file("Artist/Sonatas/Allegro (33).flac").exists(),
        "the second one of the name takes its id"
    );

    // Going through the album again finds the three of them in place
    let (result, outcome) = rig.run(ItemKind::Album, "alb").await;
    result.unwrap();
    assert_eq!((outcome.downloaded, outcome.skipped), (0, 3));
}

#[tokio::test]
async fn a_cover_that_hangs_does_not_keep_a_cancel_waiting() {
    let rig = Rig::new().await;
    rig.add_album("alb", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE);
    rig.server.on("/cdn/cover", |_| {
        Reply::bytes(common::TINY_JPEG.to_vec()).after(Duration::from_secs(30))
    });
    let cancel = rig.cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        cancel.cancel();
    });
    let started = std::time::Instant::now();

    let (result, _) = rig.run(ItemKind::Album, "alb").await;

    assert!(matches!(result, Err(JobError::Cancelled)), "{result:?}");
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn an_album_gives_its_tracks_and_its_cover_in_the_folder_of_the_artist() {
    let rig = Rig::new().await;
    rig.add_album("alb", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE);

    let (result, outcome) = rig.run(ItemKind::Album, "alb").await;

    result.unwrap();
    assert_eq!(outcome.downloaded, 3);
    for name in ["1 - So What", "2 - Freddie Freeloader", "3 - Blue in Green"] {
        assert!(
            rig.file(&format!("Miles Davis/Kind of Blue/{name}.flac"))
                .exists(),
            "{name}"
        );
    }
    assert_eq!(
        std::fs::read(rig.file("Miles Davis/Kind of Blue/Cover.jpg")).unwrap(),
        TINY_JPEG
    );
    assert!(rig.recorder.has(|event| matches!(
        event,
        LogEvent::ItemSummary {
            downloaded: 3,
            already_there: 0,
            unavailable: 0,
            unclassified: 0,
            failed: 0
        }
    )));
    assert!(
        rig.recorder
            .has(|event| matches!(event, LogEvent::Complete))
    );
}

/// A release whose versions Qobuz spells out: the first track is the release as it is.
fn versioned(rig: &Rig) {
    rig.add_album(
        "alb",
        "Right Back",
        "E-Mantra",
        &[(21, 1, "Right Back"), (22, 2, "Right Back")],
    );
    rig.change_album("alb", |album| {
        album["version"] = json!("Original Mix");
        album["tracks"]["items"][0]["version"] = json!("Original Mix");
        album["tracks"]["items"][1]["version"] = json!("Extended Mix");
    });
    // What the track listing says, and what the track itself says
    let mut tracks = rig.tracks.lock().unwrap();
    tracks.get_mut(&21).unwrap()["version"] = json!("Original Mix");
    tracks.get_mut(&22).unwrap()["version"] = json!("Extended Mix");
}

#[tokio::test]
async fn original_mix_stays_in_the_names_unless_the_user_asks_otherwise() {
    let rig = Rig::new().await;
    versioned(&rig);

    let (result, _) = rig.run(ItemKind::Album, "alb").await;

    result.unwrap();
    assert!(
        rig.file("E-Mantra/Right Back (Original Mix)/1 - Right Back (Original Mix).flac")
            .exists()
    );
}

#[tokio::test]
async fn original_mix_can_be_left_out_while_the_other_versions_stay() {
    let mut rig = Rig::new().await;
    rig.settings.tags.hide_original_mix = true;
    versioned(&rig);

    let (result, outcome) = rig.run(ItemKind::Album, "alb").await;

    result.unwrap();
    assert_eq!(outcome.downloaded, 2);
    assert!(rig.file("E-Mantra/Right Back/1 - Right Back.flac").exists());
    assert!(
        rig.file("E-Mantra/Right Back/2 - Right Back (Extended Mix).flac")
            .exists()
    );
}

#[tokio::test]
async fn running_an_album_again_leaves_every_file_alone() {
    let rig = Rig::new().await;
    rig.add_album("alb", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE);
    rig.run(ItemKind::Album, "alb").await.0.unwrap();

    let (result, outcome) = rig.run(ItemKind::Album, "alb").await;

    result.unwrap();
    assert_eq!((outcome.downloaded, outcome.skipped), (0, 3));
}

#[tokio::test]
async fn an_album_that_is_not_streamable_is_left_out() {
    let rig = Rig::new().await;
    rig.add_album("alb", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE);
    rig.change_album("alb", |album| album["streamable"] = json!(false));

    let (result, outcome) = rig.run(ItemKind::Album, "alb").await;

    result.unwrap();
    assert_eq!(outcome.downloaded, 0);
    assert!(
        rig.recorder
            .has(|event| matches!(event, LogEvent::AlbumNotStreamable))
    );
    assert_eq!(rig.server.count("/api/track/getFileUrl"), 0);
}

const SIX_TRACKS: [(u64, u32, &str); 6] = [
    (11, 1, "One"),
    (12, 2, "Two"),
    (13, 3, "Three"),
    (14, 4, "Four"),
    (15, 5, "Five"),
    (16, 6, "Six"),
];

/// An album whose files take 300 ms each to arrive.
fn slow_album(rig: &Rig) {
    rig.add_album("alb", "Six Pieces", "Anna", &SIX_TRACKS);
    let audio = flac_bytes();
    rig.server.on("/cdn/audio", move |_| {
        Reply::bytes(audio.clone()).after(Duration::from_millis(300))
    });
}

#[tokio::test]
async fn several_tracks_of_an_album_download_at_the_same_time() {
    let mut rig = Rig::new().await;
    rig.settings.advanced.parallel_tracks = 3;
    slow_album(&rig);

    let started = std::time::Instant::now();
    let (result, outcome) = rig.run(ItemKind::Album, "alb").await;
    let took = started.elapsed();

    result.unwrap();
    assert_eq!(outcome.downloaded, 6);
    for name in ["1 - One", "4 - Four", "6 - Six"] {
        assert!(rig.file(&format!("Anna/Six Pieces/{name}.flac")).exists());
    }
    // Two rounds of three files; one after the other it would take at least six
    assert!(took < Duration::from_millis(1500), "{took:?}");
}

#[tokio::test]
async fn tracks_are_started_in_the_order_of_the_album() {
    let mut rig = Rig::new().await;
    rig.settings.advanced.parallel_tracks = 3;
    rig.add_album("alb", "Six Pieces", "Anna", &SIX_TRACKS);

    let (result, _) = rig.run(ItemKind::Album, "alb").await;

    result.unwrap();
    let asked: Vec<String> = rig
        .server
        .calls_to("/api/track/get")
        .iter()
        .map(|call| call.param("track_id").to_owned())
        .collect();
    assert_eq!(asked, ["11", "12", "13", "14", "15", "16"]);
}

#[tokio::test]
async fn one_at_a_time_is_one_at_a_time() {
    let mut rig = Rig::new().await;
    rig.settings.advanced.parallel_tracks = 1;
    slow_album(&rig);

    let started = std::time::Instant::now();
    let (result, outcome) = rig.run(ItemKind::Album, "alb").await;

    result.unwrap();
    assert_eq!(outcome.downloaded, 6);
    assert!(started.elapsed() >= Duration::from_millis(1800));
}

#[tokio::test]
async fn an_album_already_in_place_is_gone_through_without_asking_for_each_track() {
    let rig = Rig::new().await;
    rig.add_album("alb", "Six Pieces", "Anna", &SIX_TRACKS);
    let (first, _) = rig.run(ItemKind::Album, "alb").await;
    first.unwrap();
    assert_eq!(rig.server.count("/api/track/get"), 6);

    let (second, outcome) = rig.run(ItemKind::Album, "alb").await;

    second.unwrap();
    assert_eq!((outcome.downloaded, outcome.skipped), (0, 6));
    assert_eq!(
        rig.server.count("/api/track/get"),
        6,
        "no request for a track that is there"
    );
    assert_eq!(rig.server.count("/api/track/getFileUrl"), 6);
}

#[tokio::test]
async fn the_progress_of_an_album_counts_the_tracks_in_place() {
    let mut rig = Rig::new().await;
    rig.settings.advanced.parallel_tracks = 2;
    rig.add_album("alb", "Six Pieces", "Anna", &SIX_TRACKS);

    let (result, _) = rig.run(ItemKind::Album, "alb").await;

    result.unwrap();
    let steps = rig.recorder.steps();
    assert_eq!(steps, [16, 33, 50, 66, 83, 100]);
}

#[tokio::test]
async fn a_track_that_fails_is_recorded_and_the_others_go_on() {
    let rig = Rig::new().await;
    rig.add_album("alb", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE);
    let url = format!("{}/cdn/audio", rig.server.url());
    rig.server.on("/api/track/getFileUrl", move |call| {
        if call.param("track_id") == "12" {
            Reply::error(403, "Track restricted")
        } else {
            Reply::json(
                json!({ "url": url, "format_id": 6, "bit_depth": 16, "sampling_rate": 44.1 }),
            )
        }
    });

    let (result, outcome) = rig.run(ItemKind::Album, "alb").await;

    result.unwrap();
    assert_eq!(outcome.downloaded, 2);
    assert_eq!(outcome.failures.len(), 1);
    assert_eq!(outcome.failures[0].track_id, 12);
    assert_eq!(outcome.failures[0].title, "Freddie Freeloader");
    assert!(
        outcome.failures[0].error.contains("restricted"),
        "{}",
        outcome.failures[0].error
    );
}

#[tokio::test]
async fn retrying_the_failures_only_does_those_tracks() {
    let rig = Rig::new().await;
    rig.add_album("alb", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE);
    let mut item = Rig::item(ItemKind::Album, "alb");
    item.downloaded = 2;
    item.only_track_ids = Some(BTreeSet::from([12]));

    let (result, outcome) = rig.run_item(&item).await;

    result.unwrap();
    assert_eq!(
        outcome.downloaded, 3,
        "builds on what the item had achieved"
    );
    assert!(
        rig.file("Miles Davis/Kind of Blue/2 - Freddie Freeloader.flac")
            .exists()
    );
    assert!(
        !rig.file("Miles Davis/Kind of Blue/1 - So What.flac")
            .exists()
    );
}

#[tokio::test]
async fn a_skip_drops_the_album_in_progress() {
    let rig = Rig::new().await;
    rig.add_album("alb", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE);
    rig.skip.store(true, Ordering::SeqCst);

    let (result, outcome) = rig.run(ItemKind::Album, "alb").await;

    result.unwrap();
    assert_eq!(outcome.downloaded, 0);
    assert!(
        rig.recorder
            .has(|event| matches!(event, LogEvent::AlbumSkipped))
    );
    assert!(
        !rig.skip.load(Ordering::SeqCst),
        "asking again is needed for the next one"
    );
}

#[tokio::test]
async fn bonus_files_are_downloaded_once_with_the_id_in_their_name() {
    let rig = Rig::new().await;
    rig.add_album("alb", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE[..1]);
    rig.server
        .on("/cdn/booklet.pdf", |_| Reply::bytes(b"%PDF".to_vec()));
    // A signed address: the query must not end up in the name
    let booklet = format!("{}/cdn/booklet.pdf?Expires=1", rig.server.url());
    rig.change_album("alb", |album| {
        album["goodies"] = json!([
            { "id": 5, "file_format_id": 21, "description": "Livret", "url": booklet },
            { "id": 6, "file_format_id": 52, "description": "Link", "url": booklet },
        ]);
    });

    rig.run(ItemKind::Album, "alb").await.0.unwrap();
    rig.run(ItemKind::Album, "alb").await.0.unwrap();

    assert_eq!(
        std::fs::read(rig.file("Miles Davis/Kind of Blue/Livret (5).pdf")).unwrap(),
        b"%PDF"
    );
    assert!(!rig.file("Miles Davis/Kind of Blue/Link (6).pdf").exists());
    assert_eq!(rig.server.count("/cdn/booklet.pdf"), 1);
    assert!(
        rig.recorder
            .has(|event| matches!(event, LogEvent::GoodyExists))
    );
}

#[tokio::test]
async fn a_failed_bonus_file_does_not_fail_the_album() {
    let rig = Rig::new().await;
    rig.add_album("alb", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE[..1]);
    let broken = format!("{}/cdn/missing.pdf", rig.server.url());
    rig.change_album("alb", |album| {
        album["goodies"] =
            json!([{ "id": 5, "file_format_id": 21, "description": "Livret", "url": broken }]);
    });

    let (result, outcome) = rig.run(ItemKind::Album, "alb").await;

    result.unwrap();
    assert_eq!(outcome.downloaded, 1);
    assert!(
        rig.recorder
            .has(|event| matches!(event, LogEvent::GoodyFailed { .. }))
    );
    assert!(!rig.file("Miles Davis/Kind of Blue/Livret (5).pdf").exists());
    assert!(
        !rig.file("Miles Davis/Kind of Blue/Livret (5).part")
            .exists()
    );
}

// ─── Stopping ───

#[tokio::test]
async fn a_rejected_session_ends_the_item_instead_of_failing_every_track() {
    let mut rig = Rig::new().await;
    rig.settings.advanced.parallel_tracks = 1;
    rig.add_album("alb", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE);
    rig.server.on("/api/track/get", |_| {
        Reply::error(401, "Invalid or expired user_auth_token")
    });

    let (result, outcome) = rig.run(ItemKind::Album, "alb").await;

    assert!(
        matches!(result, Err(JobError::SessionExpired)),
        "{result:?}"
    );
    assert!(outcome.failures.is_empty());
    assert_eq!(rig.server.count("/api/track/get"), 1);
}

#[tokio::test]
async fn a_rejected_session_ends_an_album_downloading_several_tracks_at_once() {
    let mut rig = Rig::new().await;
    rig.settings.advanced.parallel_tracks = 3;
    rig.add_album("alb", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE);
    rig.server.on("/api/track/get", |_| {
        Reply::error(401, "Invalid or expired user_auth_token")
    });

    let (result, outcome) = rig.run(ItemKind::Album, "alb").await;

    assert!(
        matches!(result, Err(JobError::SessionExpired)),
        "{result:?}"
    );
    assert!(
        outcome.failures.is_empty(),
        "the others stopping are not failures"
    );
    assert!(rig.server.count("/api/track/get") <= 3);
}

#[tokio::test]
async fn a_cancelled_item_stops_where_it_is() {
    let rig = Rig::new().await;
    rig.add_album("alb", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE);
    rig.cancel.cancel();

    let (result, outcome) = rig.run(ItemKind::Album, "alb").await;

    assert!(matches!(result, Err(JobError::Cancelled)));
    assert_eq!(outcome.downloaded, 0);
}

// ─── Single track ───

#[tokio::test]
async fn a_track_on_its_own_goes_to_the_folder_of_its_album() {
    let rig = Rig::new().await;
    rig.add_album("alb", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE);

    let (result, outcome) = rig.run(ItemKind::Track, "12").await;

    result.unwrap();
    assert_eq!(outcome.downloaded, 1);
    assert!(
        rig.file("Miles Davis/Kind of Blue/2 - Freddie Freeloader.flac")
            .exists()
    );
    assert!(
        !rig.file("Miles Davis/Kind of Blue/1 - So What.flac")
            .exists()
    );
}

#[tokio::test]
async fn a_track_that_does_not_exist_is_a_failure_of_the_item() {
    let rig = Rig::new().await;

    let (result, outcome) = rig.run(ItemKind::Track, "777").await;

    result.unwrap();
    assert_eq!(outcome.failures.len(), 1);
    assert!(
        rig.recorder
            .has(|event| matches!(event, LogEvent::TrackNotFound))
    );
}

#[tokio::test]
async fn a_track_that_cannot_be_downloaded_fails_the_item_with_the_reason() {
    let rig = Rig::new().await;
    rig.add_album("alb", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE);
    rig.server.on("/api/track/getFileUrl", |_| {
        Reply::error(403, "Track restricted")
    });

    let (result, _) = rig.run(ItemKind::Track, "12").await;

    let error = result.unwrap_err();
    assert!(error.to_string().contains("restricted"), "{error}");
}

// ─── Playlist ───

#[tokio::test]
async fn a_playlist_gathers_tracks_of_several_albums_with_an_m3u8_in_order() {
    let rig = Rig::new().await;
    rig.add_album("a1", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE);
    rig.add_album(
        "a2",
        "A Love Supreme",
        "John Coltrane",
        &[(21, 1, "Acknowledgement")],
    );
    rig.add_playlist(7, "Evening", &[(21, 1), (12, 2)]);

    let (result, outcome) = rig.run(ItemKind::Playlist, "7").await;

    result.unwrap();
    assert_eq!(outcome.downloaded, 2);
    assert!(rig.file("Evening/1 - Acknowledgement.flac").exists());
    assert!(rig.file("Evening/2 - Freddie Freeloader.flac").exists());
    let playlist = std::fs::read_to_string(rig.file("Evening/Evening.m3u8")).unwrap();
    assert_eq!(
        playlist,
        "#EXTM3U\n#EXTINF:100,John Coltrane - Acknowledgement\n1 - Acknowledgement.flac\n\
         #EXTINF:100,Miles Davis - Freddie Freeloader\n2 - Freddie Freeloader.flac\n"
    );
    assert_eq!(rig.recorder.albums(), ["A Love Supreme", "Kind of Blue"]);
}

#[tokio::test]
async fn a_playlist_that_names_the_album_of_each_track_does_not_ask_for_each_track() {
    let rig = Rig::new().await;
    rig.add_album("a1", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE);
    rig.add_playlist(7, "Evening", &[(11, 1), (12, 2)]);

    let (result, outcome) = rig.run(ItemKind::Playlist, "7").await;

    result.unwrap();
    assert_eq!(outcome.downloaded, 2);
    assert_eq!(
        rig.server.count("/api/track/get"),
        0,
        "the listing names the album: one request per track saved"
    );
    assert_eq!(
        rig.server.count("/api/album/get"),
        1,
        "the album is read once"
    );
}

#[tokio::test]
async fn a_playlist_that_does_not_name_the_album_asks_for_the_track() {
    let rig = Rig::new().await;
    rig.add_album("a1", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE);
    rig.add_playlist(7, "Evening", &[(11, 1)]);
    // The listing of the playlist: tracks without their album
    rig.server.on("/api/playlist/get", |_| {
        Reply::json(json!({
            "id": 7, "name": "Evening", "tracks_count": 1,
            "tracks": { "offset": 0, "limit": 500, "total": 1, "items": [
                { "id": 11, "title": "So What", "position": 1, "playlist_track_id": 5_000_000_011u64 }
            ] }
        }))
    });

    let (result, _) = rig.run(ItemKind::Playlist, "7").await;

    result.unwrap();
    assert_eq!(rig.server.count("/api/track/get"), 1);
}

#[tokio::test]
async fn a_playlist_track_whose_album_no_longer_exists_is_left_out_and_the_rest_goes_on() {
    let rig = Rig::new().await;
    rig.add_album("a1", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE);
    rig.add_album(
        "gone",
        "A Love Supreme",
        "John Coltrane",
        &[(21, 1, "Acknowledgement")],
    );
    rig.add_playlist(7, "Evening", &[(11, 1), (21, 2), (12, 3)]);
    rig.albums.lock().unwrap().remove("gone");

    let (result, outcome) = rig.run(ItemKind::Playlist, "7").await;

    result.unwrap();
    assert_eq!((outcome.downloaded, outcome.skipped), (2, 1));
    assert!(rig.file("Evening/1 - So What.flac").exists());
    assert!(rig.file("Evening/3 - Freddie Freeloader.flac").exists());
    assert!(
        rig.recorder
            .has(|event| matches!(event, LogEvent::AlbumGone { album_id } if album_id == "gone"))
    );
}

#[tokio::test]
async fn two_tracks_with_the_same_name_in_a_playlist_do_not_overwrite_each_other() {
    let mut rig = Rig::new().await;
    // Numbered by their place in their album, both are called "1 - Intro"
    rig.settings.advanced.playlist_positions = false;
    rig.add_album("a1", "First", "Artist", &[(31, 1, "Intro")]);
    rig.add_album("a2", "Second", "Artist", &[(32, 1, "Intro")]);
    rig.add_playlist(8, "Mix", &[(31, 1), (32, 2)]);

    let (result, outcome) = rig.run(ItemKind::Playlist, "8").await;

    result.unwrap();
    assert_eq!(outcome.downloaded, 2);
    assert!(rig.file("Mix/1 - Intro.flac").exists());
    assert!(rig.file("Mix/1 - Intro (32).flac").exists());
    let playlist = std::fs::read_to_string(rig.file("Mix/Mix.m3u8")).unwrap();
    assert!(playlist.contains("1 - Intro.flac\n"));
    assert!(playlist.contains("1 - Intro (32).flac\n"));
}

#[tokio::test]
async fn the_playlist_file_can_be_turned_off() {
    let mut rig = Rig::new().await;
    rig.settings.advanced.playlist_file = false;
    rig.add_album("a1", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE);
    rig.add_playlist(7, "Evening", &[(12, 1)]);

    rig.run(ItemKind::Playlist, "7").await.0.unwrap();

    assert!(!rig.file("Evening/Evening.m3u8").exists());
}

#[tokio::test]
async fn a_retry_adds_the_recovered_track_to_the_playlist_file() {
    let rig = Rig::new().await;
    rig.add_album("a1", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE);
    rig.add_playlist(7, "Evening", &[(11, 1), (12, 2)]);
    let mut item = Rig::item(ItemKind::Playlist, "7");
    item.downloaded = 1;
    item.playlist_entries = vec![qobuzdlx::download::PlaylistEntry {
        index: 0,
        file: rig.file("Evening/1 - So What.flac"),
        duration_seconds: 100,
        title: "Miles Davis - So What".into(),
    }];
    item.only_track_ids = Some(BTreeSet::from([12]));

    let (result, outcome) = rig.run_item(&item).await;

    result.unwrap();
    assert_eq!(outcome.playlist_entries.len(), 2);
    let playlist = std::fs::read_to_string(rig.file("Evening/Evening.m3u8")).unwrap();
    assert!(playlist.contains("1 - So What.flac\n"));
    assert!(playlist.contains("2 - Freddie Freeloader.flac\n"));
}

// ─── Artist, label and favorites ───

#[tokio::test]
async fn an_artist_gives_every_album_and_the_progress_covers_the_whole_discography() {
    let rig = Rig::new().await;
    rig.add_album("a1", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE[..2]);
    rig.add_album(
        "a2",
        "Bitches Brew",
        "Miles Davis",
        &[(41, 1, "Pharaoh's Dance")],
    );
    rig.artists.lock().unwrap().insert(
        1,
        json!({ "id": 1, "name": "Miles Davis", "albums": page(vec![json!({"id": "a1", "title": "Kind of Blue", "artist": {"id": 1}}), json!({"id": "a2", "title": "Bitches Brew", "artist": {"id": 1}})]) }),
    );

    let (result, outcome) = rig.run(ItemKind::Artist, "1").await;

    result.unwrap();
    assert_eq!(outcome.downloaded, 3);
    assert!(
        rig.file("Miles Davis/Bitches Brew/1 - Pharaoh's Dance.flac")
            .exists()
    );
    let steps = rig.recorder.steps();
    assert_eq!(steps.first(), Some(&0));
    assert!(
        steps.windows(2).all(|pair| pair[0] <= pair[1]),
        "never goes back: {steps:?}"
    );
    assert!(
        steps.iter().any(|percent| *percent >= 50),
        "the second album starts half way: {steps:?}"
    );
}

/// An artist whose discography lists the given albums, and a Qobuz that answers for them as `reply`
/// says, falling back to its catalogue.
fn artist_with(
    rig: &Rig,
    listed: &[&str],
    reply: impl Fn(&str) -> Option<Reply> + Send + Sync + 'static,
) {
    let entries: Vec<_> = listed
        .iter()
        .map(|id| json!({ "id": id, "title": id, "artist": { "id": 1 } }))
        .collect();
    rig.artists.lock().unwrap().insert(
        1,
        json!({ "id": 1, "name": "Miles Davis", "albums": page(entries) }),
    );
    let albums = rig.albums.clone();
    rig.server.on("/api/album/get", move |call| {
        let key = call.param("album_id").to_owned();
        reply(&key).unwrap_or_else(|| match albums.lock().unwrap().get(&key) {
            Some(album) => Reply::json(album.clone()),
            None => Reply::error(404, "No result matching given argument"),
        })
    });
}

fn album_calls(rig: &Rig, id: &str) -> usize {
    rig.server
        .calls_to("/api/album/get")
        .iter()
        .filter(|call| call.param("album_id") == id)
        .count()
}

#[tokio::test]
async fn an_album_that_no_longer_exists_is_left_alone_and_the_item_is_done() {
    let rig = Rig::new().await;
    rig.add_album(
        "a2",
        "Bitches Brew",
        "Miles Davis",
        &[(41, 1, "Pharaoh's Dance")],
    );
    artist_with(&rig, &["gone", "a2"], |_| None);

    let (result, outcome) = rig.run(ItemKind::Artist, "1").await;

    result.unwrap();
    assert_eq!((outcome.downloaded, outcome.skipped), (1, 1));
    assert!(
        outcome.left_out.is_empty(),
        "asking again would change nothing"
    );
    assert!(
        rig.recorder
            .has(|event| matches!(event, LogEvent::AlbumGone { album_id } if album_id == "gone"))
    );
    assert!(
        rig.recorder
            .has(|event| matches!(event, LogEvent::Complete))
    );
}

#[tokio::test]
async fn an_album_that_fails_is_remembered_the_next_goes_on_and_the_item_fails() {
    let rig = Rig::new().await;
    rig.add_album("bad", "Broken", "Miles Davis", &[(51, 1, "One")]);
    rig.add_album(
        "a2",
        "Bitches Brew",
        "Miles Davis",
        &[(41, 1, "Pharaoh's Dance")],
    );
    artist_with(&rig, &["bad", "a2"], |id| {
        (id == "bad").then(|| Reply::error(400, "broken"))
    });

    let (result, outcome) = rig.run(ItemKind::Artist, "1").await;

    assert!(
        matches!(result, Err(JobError::Incomplete(1))),
        "an item that left an album out is not done: {result:?}"
    );
    assert_eq!(outcome.downloaded, 1, "what could be had is in place");
    assert_eq!(outcome.left_out, ["bad"]);
    assert!(
        rig.recorder.has(
            |event| matches!(event, LogEvent::AlbumFailed { album_id, .. } if album_id == "bad")
        )
    );
    assert!(
        !rig.recorder
            .has(|event| matches!(event, LogEvent::Complete))
    );
}

#[tokio::test]
async fn a_retry_goes_through_the_albums_that_were_left_out_and_no_other() {
    let rig = Rig::new().await;
    rig.add_album("bad", "Broken", "Miles Davis", &[(51, 1, "One")]);
    rig.add_album(
        "a2",
        "Bitches Brew",
        "Miles Davis",
        &[(41, 1, "Pharaoh's Dance")],
    );
    artist_with(&rig, &["bad", "a2"], |_| None);
    let mut item = Rig::item(ItemKind::Artist, "1");
    item.downloaded = 1;
    item.only_parts = Some(BTreeSet::from(["bad".to_owned()]));

    let (result, outcome) = rig.run_item(&item).await;

    result.unwrap();
    assert_eq!(
        outcome.downloaded, 2,
        "builds on what the item had achieved"
    );
    assert!(rig.file("Miles Davis/Broken/1 - One.flac").exists());
    assert_eq!(
        album_calls(&rig, "a2"),
        0,
        "the other album is not even asked for"
    );
    assert_eq!(album_calls(&rig, "bad"), 1);
}

#[tokio::test]
async fn an_item_that_stops_on_something_else_does_not_claim_to_have_gone_through_all() {
    let rig = Rig::new().await;
    rig.add_album("bad", "Broken", "Miles Davis", &[(51, 1, "One")]);
    artist_with(&rig, &["bad", "a2"], |id| match id {
        "bad" => Some(Reply::error(400, "broken")),
        // The session ends before the item gets to the last album
        _ => Some(Reply::error(401, "expired")),
    });

    let (result, outcome) = rig.run(ItemKind::Artist, "1").await;

    assert!(
        matches!(result, Err(JobError::SessionExpired)),
        "{result:?}"
    );
    assert!(
        outcome.left_out.is_empty(),
        "a retry of only the first album would lose the others: {:?}",
        outcome.left_out
    );
}

#[tokio::test]
async fn a_label_gives_its_albums() {
    let rig = Rig::new().await;
    rig.add_album("a1", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE[..1]);
    rig.labels.lock().unwrap().insert(
        3,
        json!({ "id": 3, "name": "Columbia", "albums": page(vec![json!({"id": "a1", "title": "Kind of Blue", "artist": {"id": 1}})]) }),
    );

    let (result, outcome) = rig.run(ItemKind::Label, "3").await;

    result.unwrap();
    assert_eq!(outcome.downloaded, 1);
}

#[tokio::test]
async fn favorites_are_downloaded_by_kind() {
    let rig = Rig::new().await;
    rig.add_album("a1", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE);
    rig.favorites.lock().unwrap().insert(
        "albums".into(),
        json!({ "albums": page(vec![json!({"id": "a1", "title": "Kind of Blue", "artist": {"id": 1}})]) }),
    );
    rig.favorites.lock().unwrap().insert(
        "tracks".into(),
        json!({ "tracks": page(vec![json!({"id": 13, "title": "Blue in Green"})]) }),
    );

    let (albums, outcome) = rig.run(ItemKind::FavoriteAlbums, "").await;
    albums.unwrap();
    assert_eq!(outcome.downloaded, 3);

    let (tracks, outcome) = rig.run(ItemKind::FavoriteTracks, "").await;
    tracks.unwrap();
    assert_eq!(
        (outcome.downloaded, outcome.skipped),
        (0, 1),
        "already there from the album"
    );
    assert_eq!(
        rig.server.calls_to("/api/favorite/getUserFavorites")[0].param("user_id"),
        "99"
    );
}

#[tokio::test]
async fn the_progress_of_favourite_tracks_never_goes_back_to_zero() {
    let rig = Rig::new().await;
    rig.add_album(
        "a1",
        "Album",
        "Artist",
        &[
            (51, 1, "One"),
            (52, 2, "Two"),
            (53, 3, "Three"),
            (54, 4, "Four"),
        ],
    );
    let tracks: Vec<_> = [51, 52, 53, 54]
        .iter()
        .map(|id| rig.tracks.lock().unwrap().get(id).cloned().unwrap())
        .collect();
    rig.favorites
        .lock()
        .unwrap()
        .insert("tracks".into(), json!({ "tracks": page(tracks) }));

    let (result, outcome) = rig.run(ItemKind::FavoriteTracks, "").await;

    result.unwrap();
    assert_eq!(outcome.downloaded, 4);
    let steps = rig.recorder.steps();
    assert!(
        steps.windows(2).all(|pair| pair[0] <= pair[1]),
        "never goes back: {steps:?}"
    );
    assert!(
        steps.iter().any(|percent| *percent >= 75),
        "the last track starts at three quarters: {steps:?}"
    );
}

#[tokio::test]
async fn empty_favorites_say_so() {
    let rig = Rig::new().await;
    rig.favorites
        .lock()
        .unwrap()
        .insert("albums".into(), json!({ "albums": page(vec![]) }));

    let (result, outcome) = rig.run(ItemKind::FavoriteAlbums, "").await;

    result.unwrap();
    assert_eq!(outcome.downloaded, 0);
    assert!(
        rig.recorder
            .has(|event| matches!(event, LogEvent::FavoritesEmpty))
    );
}

#[tokio::test]
async fn an_address_with_a_bad_identifier_is_refused() {
    let rig = Rig::new().await;

    let (result, _) = rig.run(ItemKind::Playlist, "not-a-number").await;

    assert!(matches!(result, Err(JobError::InvalidAddress)));
}
