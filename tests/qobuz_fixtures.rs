//! Real answers of Qobuz, kept as they came (see `docs/qobuz-api-notes.md`).
//!
//! If Qobuz changes the shape of an answer, one of these fails before the application does.

use qobuzdlx::qobuz::{Album, Playlist, Track};

const ALBUM: &str = include_str!("fixtures/qobuz/album_get.json");
const PLAYLIST: &str = include_str!("fixtures/qobuz/playlist_get.json");
const TRACK: &str = include_str!("fixtures/qobuz/track_get.json");

#[test]
fn the_tracks_of_an_album_listing_say_all_the_tags_need() {
    let album: Album = serde_json::from_str(ALBUM).unwrap();
    let tracks = album.tracks.expect("an album comes with its tracks").items;

    assert_eq!(album.tracks_count, 11);
    assert_eq!(tracks.len(), 3);
    for track in &tracks {
        assert!(
            track.has_full_details(),
            "{}: a request for the track would be wasted",
            track.title
        );
    }
}

#[test]
fn the_tracks_of_an_album_listing_do_not_carry_their_address_or_their_album() {
    // What the tags take from the album, as they do for a track asked for alone: if Qobuz starts to
    // send them, this says so
    let album: Album = serde_json::from_str(ALBUM).unwrap();
    let tracks = album.tracks.unwrap().items;

    assert!(tracks.iter().all(|track| track.url.is_none()));
    assert!(tracks.iter().all(|track| track.album.is_none()));
    assert!(
        album.url.is_some(),
        "the album has an address to fall back to"
    );
    assert!(album.release_date_original.is_some());
}

#[test]
fn the_tracks_of_a_playlist_name_their_album() {
    let playlist: Playlist = serde_json::from_str(PLAYLIST).unwrap();
    let tracks = playlist
        .tracks
        .expect("a playlist comes with its tracks")
        .items;

    assert_eq!(tracks.len(), 3);
    for track in &tracks {
        let album = track
            .album
            .as_ref()
            .expect("a track of a playlist has its album");
        assert!(
            !album.id.is_empty(),
            "{}: without the album the job has to ask for the track",
            track.title
        );
        assert!(track.position > 0, "a playlist ranks its tracks");
    }
}

#[test]
fn a_track_asked_for_alone_has_its_album_and_no_address_either() {
    // The address tag of a track therefore always came from its album
    let track: Track = serde_json::from_str(TRACK).unwrap();

    assert!(track.has_full_details());
    assert!(track.url.is_none());
    assert!(
        track
            .album
            .as_ref()
            .is_some_and(|album| !album.id.is_empty())
    );
}
