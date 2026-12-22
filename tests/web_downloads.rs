mod common;

use std::time::Duration;

use common::app::{Browser, TestApp};
use serde_json::{Value, json};

const KIND_OF_BLUE: [(u64, u32, &str); 2] = [(11, 1, "So What"), (12, 2, "Freddie Freeloader")];

fn album_url(id: &str) -> String {
    format!("https://play.qobuz.com/album/{id}")
}

/// A list of `count` album addresses, one per line, as a file to import holds them.
fn album_list(count: usize) -> String {
    use std::fmt::Write;

    (0..count).fold(String::new(), |mut list, number| {
        // Writing into a String cannot fail
        let _ = writeln!(list, "https://play.qobuz.com/album/{number:013}");
        list
    })
}

fn add_one(app: &TestApp) {
    app.catalogue
        .add_album("alb", "Kind of Blue", "Miles Davis", &KIND_OF_BLUE);
}

async fn eventually(what: &str, mut condition: impl AsyncFnMut() -> bool) {
    for _ in 0..300 {
        if condition().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("timed out waiting for: {what}");
}

/// The whole queue: a page asks for a part of it, the tests want all of it.
async fn queue_of(browser: &Browser) -> Vec<Value> {
    browser
        .get("/api/downloads?pending=100000000&finished=100000000")
        .await
        .json()["queue"]
        .as_array()
        .unwrap()
        .clone()
}

async fn finished(browser: &Browser) {
    eventually("the queue to finish", async || {
        let queue = queue_of(browser).await;
        !queue.is_empty()
            && queue
                .iter()
                .all(|item| item["status"] != "pending" && item["status"] != "running")
    })
    .await;
}

#[tokio::test]
async fn an_album_asked_for_is_downloaded() {
    let app = TestApp::start().await;
    add_one(&app);
    let browser = app.browser();

    let answer = browser
        .post(
            "/api/downloads",
            json!({ "items": [{
                "url": album_url("alb"), "label": "Kind of Blue", "sub_label": "Miles Davis",
                "thumbnail": "https://static.example/t.jpg",
            }] }),
        )
        .await;

    assert_eq!(answer.status, 200);
    assert_eq!(
        answer.json(),
        json!({ "added": 1, "requeued": 0, "duplicates": 0, "invalid": 0 })
    );
    finished(&browser).await;
    let queue = queue_of(&browser).await;
    assert_eq!(queue[0]["status"], "completed");
    assert_eq!(queue[0]["label"], "Kind of Blue");
    assert_eq!(queue[0]["sub_label"], "Miles Davis");
    assert_eq!(queue[0]["downloaded"], 2);
    assert!(queue[0]["bytes"].as_u64().unwrap() > 0, "{}", queue[0]);
    assert!(
        app.music
            .path()
            .join("Miles Davis/Kind of Blue/1 - So What.flac")
            .exists()
    );
}

#[tokio::test]
async fn several_addresses_are_counted_by_what_became_of_them() {
    let app = TestApp::start().await;
    add_one(&app);
    app.state.client.end_session();
    let browser = app.browser();

    let answer = browser
        .post(
            "/api/downloads",
            json!({ "items": [
                { "url": album_url("alb") },
                { "url": "https://www.qobuz.com/fr-fr/album/kind-of-blue/alb?utm=x" },
                { "url": "https://example.com/not-qobuz" },
                { "url": album_url("other") },
            ] }),
        )
        .await;

    assert_eq!(
        answer.json(),
        json!({ "added": 2, "requeued": 0, "duplicates": 1, "invalid": 1 })
    );
    assert_eq!(queue_of(&browser).await.len(), 2);
}

#[tokio::test]
async fn an_empty_request_is_refused() {
    let app = TestApp::start().await;

    let answer = app
        .browser()
        .post("/api/downloads", json!({ "items": [] }))
        .await;

    assert_eq!(answer.status, 400);
    assert_eq!(answer.json()["error"], "nothing_to_add");
}

#[tokio::test]
async fn the_queue_tells_how_many_are_left() {
    let app = TestApp::start().await;
    app.state.client.end_session();
    let browser = app.browser();
    browser
        .post(
            "/api/downloads",
            json!({ "items": [{ "url": album_url("a") }, { "url": album_url("b") }] }),
        )
        .await;

    let snapshot = browser.get("/api/downloads").await.json();

    assert_eq!(snapshot["remaining"], 2);
    assert_eq!(snapshot["progress"]["running"], false);
}

#[tokio::test]
async fn waiting_items_can_be_moved_removed_and_cleared() {
    let app = TestApp::start().await;
    app.state.client.end_session();
    let browser = app.browser();
    browser
        .post(
            "/api/downloads",
            json!({ "items": [{ "url": album_url("a") }, { "url": album_url("b") }, { "url": album_url("c") }] }),
        )
        .await;
    let ids: Vec<String> = queue_of(&browser)
        .await
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect();

    let moved = browser
        .post(
            &format!("/api/downloads/{}/move", ids[2]),
            json!({ "direction": -1 }),
        )
        .await;
    let removed = browser
        .delete(&format!("/api/downloads/{}", ids[0]), json!({}))
        .await;

    assert_eq!((moved.status, removed.status), (204, 204));
    let order: Vec<String> = queue_of(&browser)
        .await
        .iter()
        .map(|item| item["url"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(order, [album_url("c"), album_url("b")]);

    assert_eq!(
        browser
            .post("/api/downloads/clear-pending", json!({}))
            .await
            .status,
        204
    );
    assert!(queue_of(&browser).await.is_empty());
}

#[tokio::test]
async fn a_direction_other_than_up_or_down_is_refused() {
    let app = TestApp::start().await;

    let answer = app
        .browser()
        .post("/api/downloads/x/move", json!({ "direction": 5 }))
        .await;

    assert_eq!(answer.status, 400);
    assert_eq!(answer.json()["error"], "bad_direction");
}

#[tokio::test]
async fn finished_items_are_cleared_and_can_be_retried() {
    let app = TestApp::start().await;
    add_one(&app);
    let browser = app.browser();
    browser
        .post(
            "/api/downloads",
            json!({ "items": [{ "url": album_url("alb") }] }),
        )
        .await;
    finished(&browser).await;
    let id = queue_of(&browser).await[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let retried = browser
        .post(&format!("/api/downloads/{id}/retry"), json!({}))
        .await;
    finished(&browser).await;
    let cleared = browser
        .post("/api/downloads/clear-finished", json!({}))
        .await;

    assert_eq!((retried.status, cleared.status), (204, 204));
    assert!(queue_of(&browser).await.is_empty());
    assert_eq!(
        app.catalogue.server.count("/api/album/get"),
        2,
        "it ran twice"
    );
}

#[tokio::test]
async fn everything_that_failed_is_retried_with_one_request() {
    let app = TestApp::start().await;
    let browser = app.browser();
    // Neither album exists yet: both items fail
    browser
        .post(
            "/api/downloads",
            json!({ "items": [{ "url": album_url("alb") }, { "url": album_url("other") }] }),
        )
        .await;
    finished(&browser).await;
    let counts = browser.get("/api/downloads").await.json()["counts"].clone();
    assert_eq!(counts["failed"], 2);

    add_one(&app);
    let answer = browser.post("/api/downloads/retry-failed", json!({})).await;

    assert_eq!(answer.status, 200);
    assert_eq!(answer.json()["items"], 2);
    finished(&browser).await;
    let queue = queue_of(&browser).await;
    let status_of = |url: String| {
        queue
            .iter()
            .find(|item| item["url"] == url)
            .map(|item| item["status"].clone())
    };
    assert_eq!(status_of(album_url("alb")), Some(json!("completed")));
    assert_eq!(status_of(album_url("other")), Some(json!("failed")));
    assert_eq!(
        browser.get("/api/downloads").await.json()["counts"]["failed"],
        1
    );
}

#[tokio::test]
async fn cancel_and_skip_are_accepted_when_nothing_runs() {
    let app = TestApp::start().await;
    let browser = app.browser();

    assert_eq!(
        browser
            .post("/api/downloads/cancel", json!({}))
            .await
            .status,
        204
    );
    assert_eq!(
        browser.post("/api/downloads/skip", json!({})).await.status,
        204
    );
}

// ─── The log ───

#[tokio::test]
async fn the_log_tells_what_happened_as_events_the_interface_can_translate() {
    let app = TestApp::start().await;
    add_one(&app);
    let browser = app.browser();
    browser
        .post(
            "/api/downloads",
            json!({ "items": [{ "url": album_url("alb") }] }),
        )
        .await;
    finished(&browser).await;

    let lines = browser.get("/api/log").await.json();

    let events: Vec<&str> = lines
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line["event"].as_str().unwrap())
        .collect();
    assert!(events.contains(&"item_started"), "{events:?}");
    assert!(events.contains(&"downloading_track"), "{events:?}");
    assert!(events.contains(&"complete"), "{events:?}");
    let track = lines
        .as_array()
        .unwrap()
        .iter()
        .find(|line| line["event"] == "downloading_track")
        .unwrap();
    assert_eq!(track["title"], "So What");
    assert_eq!(track["number"], 1);
}

#[tokio::test]
async fn daily_usage_reports_the_written_bytes_and_the_next_expiration() {
    let app = TestApp::start().await;
    add_one(&app);
    app.state
        .settings
        .update(|settings| settings.rate_limit.daily_limit_gb = 2)
        .unwrap();
    let browser = app.browser();
    let endpoint = "/api/downloads/usage";
    assert_eq!(
        browser.get(endpoint).await.json(),
        json!({
            "used_bytes": 0, "limit_bytes": 2_000_000_000_u64, "next_reset_at": null
        })
    );
    browser
        .post(
            "/api/downloads",
            json!({ "items": [{ "url": album_url("alb") }] }),
        )
        .await;
    finished(&browser).await;

    let answer = browser.get(endpoint).await.json();
    let queue = queue_of(&browser).await;
    assert_eq!(answer["used_bytes"], queue[0]["bytes"]);
    assert!(answer["used_bytes"].as_u64().unwrap() > 0);
    let finish = queue[0]["finished_at"].as_u64().unwrap();
    let next = answer["next_reset_at"].as_u64().unwrap();
    assert!((finish + 86_395..=finish + 86_400).contains(&next));
}

#[tokio::test]
async fn the_log_is_exported_as_an_english_text_file() {
    let app = TestApp::start().await;
    add_one(&app);
    let browser = app.browser();
    browser
        .post(
            "/api/downloads",
            json!({ "items": [{ "url": album_url("alb") }] }),
        )
        .await;
    finished(&browser).await;

    let answer = browser.get("/api/log/export").await;

    assert_eq!(answer.status, 200);
    assert!(
        answer.headers["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/plain")
    );
    let disposition = answer.headers["content-disposition"]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(
        disposition.starts_with("attachment; filename=\"qobuzdlx-log-"),
        "{disposition}"
    );
    assert!(
        answer.text.starts_with("# QobuzDLX 1.0.0 - "),
        "{}",
        answer.text
    );
    assert!(
        answer.text.contains("Downloading - 01 So What..."),
        "{}",
        answer.text
    );
}

#[tokio::test]
async fn the_log_can_be_emptied() {
    let app = TestApp::start().await;
    add_one(&app);
    let browser = app.browser();
    browser
        .post(
            "/api/downloads",
            json!({ "items": [{ "url": album_url("alb") }] }),
        )
        .await;
    finished(&browser).await;

    let answer = browser.delete("/api/log", json!({})).await;

    assert_eq!(answer.status, 204);
    assert!(
        browser
            .get("/api/log")
            .await
            .json()
            .as_array()
            .unwrap()
            .is_empty()
    );
}

// ─── Live ───

// ─── A part of the queue ───

#[tokio::test]
async fn a_page_is_given_the_part_of_the_queue_it_asks_for_and_what_the_rest_comes_to() {
    let app = TestApp::start().await;
    app.catalogue.client.end_session();
    let browser = app.browser();
    let list = album_list(300);
    browser.post_text("/api/downloads/import", &list).await;

    let usual = browser.get("/api/downloads").await.json();
    let asked = browser
        .get("/api/downloads?pending=7&finished=0")
        .await
        .json();
    let everything = browser.get("/api/downloads?pending=1000").await.json();

    // What a page shows at first: a hundred waiting items
    assert_eq!(usual["queue"].as_array().unwrap().len(), 100);
    assert_eq!(usual["hidden_pending"], 200);
    assert_eq!(asked["queue"].as_array().unwrap().len(), 7);
    assert_eq!(asked["hidden_pending"], 293);
    assert_eq!(
        asked["queue"][0]["url"],
        "https://play.qobuz.com/album/0000000000000"
    );
    // The whole queue is counted whatever part is given
    assert_eq!(asked["counts"]["pending"], 300);
    assert_eq!(asked["remaining"], 300);
    assert_eq!(everything["queue"].as_array().unwrap().len(), 300);
    assert_eq!(everything["hidden_pending"], 0);
    assert_eq!(everything["work"]["albums"], 300);
}

#[tokio::test]
async fn the_live_view_starts_with_the_part_that_was_asked_for() {
    let app = TestApp::start().await;
    app.catalogue.client.end_session();
    let list = album_list(40);
    app.browser()
        .post_text("/api/downloads/import", &list)
        .await;

    let mut stream = reqwest::get(format!("{}/api/downloads/events?pending=3", app.base))
        .await
        .unwrap();
    let mut seen = String::new();
    read_until(&mut stream, &mut seen, "event: progress").await;

    assert!(seen.contains("\"hidden_pending\":37"), "{seen}");
    assert!(seen.contains("0000000000002"), "{seen}");
    assert!(!seen.contains("0000000000003"), "{seen}");
}

#[tokio::test]
async fn what_the_queue_does_with_some_addresses_is_told_without_giving_the_queue() {
    let app = TestApp::start().await;
    add_one(&app);
    let browser = app.browser();
    browser
        .post(
            "/api/downloads",
            json!({ "items": [{ "url": album_url("alb") }] }),
        )
        .await;
    finished(&browser).await;
    app.catalogue.client.end_session();
    browser
        .post_text(
            "/api/downloads/import",
            &format!(
                "{}
",
                album_url("other")
            ),
        )
        .await;

    let answer = browser
        .post(
            "/api/downloads/states",
            json!({ "urls": [album_url("alb"), album_url("other"), album_url("unknown")] }),
        )
        .await;

    assert_eq!(answer.status, 200);
    let states = answer.json();
    assert_eq!(states[album_url("alb")], "done");
    assert_eq!(states[album_url("other")], "queued");
    assert!(states.get(album_url("unknown")).is_none(), "{states}");
}

#[tokio::test]
async fn too_many_addresses_at_once_are_refused() {
    let app = TestApp::start().await;
    let urls: Vec<String> = (0..1001)
        .map(|number| album_url(&number.to_string()))
        .collect();

    let answer = app
        .browser()
        .post("/api/downloads/states", json!({ "urls": urls }))
        .await;

    assert_eq!(answer.status, 400);
}

/// The text of a stream of events, read until `wanted` appears in it.
async fn read_until(response: &mut reqwest::Response, seen: &mut String, wanted: &str) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while !seen.contains(wanted) {
        let chunk = tokio::time::timeout_at(deadline, response.chunk())
            .await
            .unwrap_or_else(|_| panic!("timed out waiting for {wanted:?} in:\n{seen}"))
            .unwrap()
            .expect("the stream ended");
        seen.push_str(&String::from_utf8_lossy(&chunk));
    }
}

#[tokio::test]
async fn the_interface_follows_the_queue_live() {
    let app = TestApp::start().await;
    add_one(&app);
    let mut stream = reqwest::get(format!("{}/api/downloads/events", app.base))
        .await
        .unwrap();
    assert_eq!(stream.headers()["content-type"], "text/event-stream");
    let mut seen = String::new();

    // The state as it is, first
    read_until(&mut stream, &mut seen, "event: progress").await;
    assert!(seen.contains("event: queue"), "{seen}");

    app.browser()
        .post(
            "/api/downloads",
            json!({ "items": [{ "url": album_url("alb") }] }),
        )
        .await;

    read_until(&mut stream, &mut seen, "\"event\":\"complete\"").await;
    assert!(seen.contains("event: log"), "{seen}");
    read_until(&mut stream, &mut seen, "\"status\":\"completed\"").await;
}

#[tokio::test]
async fn a_locked_application_gives_no_live_view() {
    let app = TestApp::start_with(Some("correct horse battery")).await;

    let response = reqwest::get(format!("{}/api/downloads/events", app.base))
        .await
        .unwrap();

    assert_eq!(response.status(), 401);
}

// ─── Importing a list ───

#[tokio::test]
async fn a_text_list_is_queued_in_order_and_what_is_not_qobuz_is_ignored() {
    let app = TestApp::start().await;
    let browser = app.browser();
    let list = format!(
        "# my list\n\n{}\nwww.youtube.com\n{} # note\nhello\n{}\n",
        album_url("first"),
        album_url("second"),
        album_url("first")
    );

    let answer = browser.post_text("/api/downloads/import", &list).await;

    assert_eq!(answer.status, 200);
    assert_eq!(
        answer.json(),
        json!({ "added": 2, "requeued": 0, "duplicates": 1, "invalid": 2 })
    );
    let urls: Vec<String> = queue_of(&browser)
        .await
        .iter()
        .map(|item| item["url"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(urls, [album_url("first"), album_url("second")]);
}

#[tokio::test]
async fn a_list_without_any_line_is_refused() {
    let app = TestApp::start().await;

    let answer = app
        .browser()
        .post_text("/api/downloads/import", "# only a comment\n\n")
        .await;

    assert_eq!(answer.status, 400);
}

#[tokio::test]
async fn a_list_of_only_foreign_links_says_so_instead_of_being_refused() {
    let app = TestApp::start().await;

    let answer = app
        .browser()
        .post_text("/api/downloads/import", "www.youtube.com\n")
        .await;

    assert_eq!(answer.status, 200);
    assert_eq!(answer.json()["invalid"], 1);
    assert_eq!(answer.json()["added"], 0);
}

#[tokio::test]
async fn a_big_list_is_queued_at_once() {
    let app = TestApp::start().await;
    let browser = app.browser();
    let list = (0..5000)
        .map(|number| album_url(&format!("a{number}")))
        .collect::<Vec<_>>()
        .join("\n");

    let answer = browser.post_text("/api/downloads/import", &list).await;

    assert_eq!(answer.json()["added"], 5000);
    assert_eq!(queue_of(&browser).await.len(), 5000);
}

#[tokio::test]
async fn a_long_mixed_list_keeps_only_qobuz_links_in_their_order() {
    let app = TestApp::start().await;
    // Nobody is signed in: the queue is kept as it was imported, nothing is taken from it
    app.catalogue.client.end_session();
    let browser = app.browser();
    let mut expected = Vec::new();
    let mut lines = vec!["# my library".to_owned(), String::new()];
    for number in 0..2400 {
        let id = format!("{number:013}");
        lines.push(match number % 6 {
            0 => format!("https://play.qobuz.com/album/{id}"),
            1 => format!("https://www.qobuz.com/fr-fr/album/some-title-{number}/{id}"),
            2 => format!("https://open.qobuz.com/album/{id}"),
            3 => format!("qobuz.com/us-en/album/other-{number}/{id}"),
            4 => format!("play.qobuz.com/album/{id}?utm_source=share"),
            _ => format!("   https://play.qobuz.com/album/{id}   "),
        });
        expected.push(format!("https://play.qobuz.com/album/{id}"));
        // Between the links: notes, blanks and whatever else a list picks up
        match number % 4 {
            0 => lines.push("# --- next part ---".to_owned()),
            1 => lines.push(String::new()),
            2 => lines.push(format!("https://www.youtube.com/watch?v={number}")),
            _ => lines.push(format!("https://example.com/album/{number}")),
        }
    }

    let answer = browser
        .post_text(
            "/api/downloads/import",
            &lines.join(
                "
",
            ),
        )
        .await;

    assert_eq!(answer.status, 200);
    let counts = answer.json();
    assert_eq!(counts["added"], 2400);
    assert_eq!(counts["duplicates"], 0);
    // The youtube and example.com lines
    assert_eq!(counts["invalid"], 1200);
    let urls: Vec<String> = queue_of(&browser)
        .await
        .iter()
        .map(|item| item["url"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(urls, expected);
    assert!(
        queue_of(&browser)
            .await
            .iter()
            .all(|item| item["status"] == "pending")
    );
}

/// The list of docs/demo, which the screenshots of the README import: real links to classical
/// albums, a few comments, and links to other sites.
#[tokio::test]
async fn the_demo_list_of_classical_albums_is_read_whole() {
    let app = TestApp::start().await;
    app.catalogue.client.end_session();
    let browser = app.browser();
    let list = include_str!("../docs/demo/classical-links.txt");

    let answer = browser.post_text("/api/downloads/import", list).await;

    assert_eq!(answer.status, 200);
    let counts = answer.json();
    assert_eq!(counts["added"], 141);
    assert_eq!(counts["duplicates"], 0);
    // The youtube and spotify links, and the line that is not a link
    assert_eq!(counts["invalid"], 10);
    let queue = queue_of(&browser).await;
    assert_eq!(queue.len(), 141);
    assert!(queue.iter().all(|item| item["kind"] == "album"));
}

#[tokio::test]
async fn the_queue_sent_to_the_page_leaves_out_what_only_the_server_needs() {
    let app = TestApp::start().await;
    add_one(&app);
    app.catalogue
        .add_playlist(5, "Evening Concert", &[(11, 1), (12, 2)]);
    let browser = app.browser();
    browser
        .post(
            "/api/downloads",
            json!({ "items": [{ "url": "https://play.qobuz.com/playlist/5" }] }),
        )
        .await;
    finished(&browser).await;

    let queue = queue_of(&browser).await;

    assert_eq!(queue[0]["status"], "completed");
    assert_eq!(queue[0]["downloaded"], 2);
    assert!(queue[0].get("playlist_entries").is_none(), "{}", queue[0]);
    assert!(queue[0].get("only_track_ids").is_none(), "{}", queue[0]);
}

#[tokio::test]
async fn the_statistics_start_empty_and_follow_what_is_downloaded() {
    let app = TestApp::start().await;
    add_one(&app);
    app.state
        .settings
        .update(|settings| settings.rate_limit.daily_limit_gb = 2)
        .unwrap();
    let browser = app.browser();

    let empty = browser.get("/api/stats").await.json();
    assert_eq!(empty["all"]["tracks"], 0);
    assert_eq!(empty["since"], json!(null));
    assert_eq!(empty["hours"].as_array().unwrap().len(), 4);
    assert_eq!(empty["hours"][0].as_array().unwrap().len(), 24);
    assert_eq!(empty["daily"].as_array().unwrap().len(), 30);
    assert_eq!(empty["limits"]["daily_limit_bytes"], 2_000_000_000_u64);
    assert_eq!(empty["live"]["running"], false);

    browser
        .post(
            "/api/downloads",
            json!({ "items": [{ "url": album_url("alb") }] }),
        )
        .await;
    finished(&browser).await;

    let stats = browser.get("/api/stats").await.json();
    let bytes = queue_of(&browser).await[0]["bytes"].as_u64().unwrap();
    assert!(bytes > 0);
    for period in [
        "today",
        "last_7_days",
        "last_15_days",
        "last_30_days",
        "all",
    ] {
        assert_eq!(stats[period]["tracks"], 2, "{period}");
        assert_eq!(stats[period]["albums"], 1, "{period}");
        assert_eq!(stats[period]["bytes"], bytes, "{period}");
    }
    let hours = stats["hours"][0].as_array().unwrap();
    assert_eq!(
        hours
            .iter()
            .map(|bar| bar["tracks"].as_u64().unwrap())
            .sum::<u64>(),
        2
    );
    for period in ["yesterday", "two_days_ago", "three_days_ago"] {
        assert_eq!(stats[period]["tracks"], 0, "{period}");
    }
    assert_eq!(stats["daily"][29]["bytes"], bytes);
    assert_eq!(stats["limits"]["used_bytes"], bytes);
    assert_eq!(stats["limits"]["tracks_last_day"], 2);
    assert!(stats["since"].as_u64().is_some());
    assert_eq!(stats["qualities"].as_object().unwrap().len(), 1, "{stats}");
}

#[tokio::test]
async fn the_statistics_are_kept_behind_the_lock() {
    let app = TestApp::start_with(Some("a long password")).await;

    let answer = app.browser().get("/api/stats").await;

    assert_eq!(answer.status, 401);
}
