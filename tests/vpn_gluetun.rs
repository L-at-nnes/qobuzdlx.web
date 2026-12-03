mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{FakeServer, Reply};
use qobuzdlx::qobuz::Client;
use qobuzdlx::vpn::{Failure, GluetunConfig, Phase, Timing, Unavailable, Verdict, Vpn};
use serde_json::json;

fn timing() -> Timing {
    Timing {
        question: Duration::from_millis(500),
        poll: Duration::from_millis(10),
        change: Duration::from_secs(5),
        pause_unit: Duration::from_millis(1),
        max_changes: 10,
    }
}

/// An address where nothing listens.
const NOBODY: &str = "http://127.0.0.1:1";

/// A `gluetun` that answers: the server of the test, with the state of its VPN.
fn gluetun(server: &FakeServer, state: &str) -> Arc<Mutex<String>> {
    let state = Arc::new(Mutex::new(state.to_owned()));
    let shared = Arc::clone(&state);
    server.on("/v1/vpn/status", move |call| {
        if call.method == axum::http::Method::PUT {
            let asked: serde_json::Value = serde_json::from_slice(&call.body).unwrap();
            *shared.lock().unwrap() = asked["status"].as_str().unwrap().to_owned();
            return Reply::json(json!({ "outcome": "ok" }));
        }
        Reply::json(json!({ "status": *shared.lock().unwrap() }))
    });
    server.on_json(
        "/v1/publicip/ip",
        json!({
            "public_ip": "203.0.113.9",
            "region": "Provence-Alpes-Côte d'Azur",
            "country": "France",
            "city": "Marseille",
            "hostname": "node-1.example.net",
            "organization": "AS64500 Example Network"
        }),
    );
    state
}

struct Fixture {
    server: FakeServer,
    client: Client,
    vpn: Vpn,
    directory: tempfile::TempDir,
}

/// `named`: the operator named the `gluetun`, which switches the VPN on by default.
async fn fixture(control: Option<&str>, named: bool) -> Fixture {
    let server = FakeServer::start().await;
    let client = server.client();
    client.start_session(common::session());
    let directory = tempfile::tempdir().unwrap();
    let vpn = Vpn::with_timing(
        client.clone(),
        directory.path(),
        GluetunConfig {
            control: control.map_or_else(|| server.url().to_owned(), str::to_owned),
            // Nothing listens at the proxy: a request that goes through it fails
            proxy: NOBODY.to_owned(),
            on_by_default: named,
        },
        timing(),
    );
    Fixture {
        server,
        client,
        vpn,
        directory,
    }
}

#[tokio::test]
async fn without_a_gluetun_the_vpn_is_unavailable_and_cannot_be_switched_on() {
    let fixture = fixture(Some(NOBODY), false).await;

    fixture.vpn.refresh().await;
    let status = fixture.vpn.status();

    assert!(!status.available);
    assert!(!status.enabled);
    assert_eq!(status.phase, Phase::Off);
    assert!(matches!(
        fixture.vpn.set_enabled(true).await,
        Err(Unavailable)
    ));
    assert!(matches!(fixture.vpn.change().await, Err(Unavailable)));
}

#[tokio::test]
async fn a_gluetun_that_answers_is_available_but_off_until_the_user_switches_it_on() {
    let fixture = fixture(None, false).await;
    gluetun(&fixture.server, "running");

    fixture.vpn.refresh().await;
    let status = fixture.vpn.status();

    assert!(status.available);
    assert!(!status.enabled);
    assert_eq!(status.phase, Phase::Off);
    // The requests do not go through it: what it shows is not theirs
    assert!(status.exit.is_none());
}

#[tokio::test]
async fn switched_on_it_says_where_the_requests_come_from() {
    let fixture = fixture(None, false).await;
    gluetun(&fixture.server, "running");

    let status = fixture.vpn.set_enabled(true).await.unwrap();

    assert!(status.enabled);
    assert_eq!(status.phase, Phase::Connected);
    assert_eq!(status.server.as_deref(), Some("node-1.example.net"));
    let exit = status.exit.unwrap();
    assert_eq!(exit.ip, "203.0.113.9");
    assert_eq!(exit.country.as_deref(), Some("France"));
    assert_eq!(exit.city.as_deref(), Some("Marseille"));
    assert_eq!(exit.network.as_deref(), Some("AS64500 Example Network"));
}

#[tokio::test]
async fn with_the_vpn_on_nothing_goes_out_directly_and_off_it_does() {
    let fixture = fixture(None, false).await;
    gluetun(&fixture.server, "running");
    fixture
        .server
        .on_json("/api/track/get", json!({ "id": 7, "title": "Song" }));
    fixture.vpn.set_enabled(true).await.unwrap();

    // The proxy is down: the request fails, it does not leave from the real address
    assert!(fixture.client.track(7).await.is_err());
    assert_eq!(fixture.server.count("/api/track/get"), 0);

    fixture.vpn.set_enabled(false).await.unwrap();

    assert_eq!(fixture.client.track(7).await.unwrap().title, "Song");
}

#[tokio::test]
async fn a_gluetun_named_by_the_operator_switches_the_vpn_on_from_the_start() {
    let fixture = fixture(None, true).await;
    gluetun(&fixture.server, "running");
    fixture.vpn.start();
    fixture.vpn.wait_until_ready(Duration::from_secs(2)).await;

    let status = fixture.vpn.status();

    assert!(status.enabled);
    assert_eq!(status.phase, Phase::Connected);
}

#[tokio::test]
async fn a_stopped_vpn_of_gluetun_is_a_failure_and_so_is_a_gluetun_that_went_away() {
    let stopped = fixture(None, true).await;
    gluetun(&stopped.server, "stopped");
    stopped.vpn.refresh().await;
    let status = stopped.vpn.status();
    assert_eq!(status.phase, Phase::Failed);
    assert_eq!(status.failure, Some(Failure::Stopped));
    assert!(status.available);

    let gone = fixture(Some(NOBODY), true).await;
    gone.vpn.refresh().await;
    let status = gone.vpn.status();
    assert_eq!(status.phase, Phase::Failed);
    assert_eq!(status.failure, Some(Failure::Unreachable));
    assert!(!status.available);
}

#[tokio::test]
async fn changing_server_stops_gluetun_then_starts_it_again() {
    let fixture = fixture(None, false).await;
    gluetun(&fixture.server, "running");
    fixture.vpn.set_enabled(true).await.unwrap();

    let started = fixture.vpn.change().await.unwrap();
    assert_eq!(
        started.phase,
        Phase::Connecting,
        "the answer comes before the end"
    );

    let mut status = fixture.vpn.status();
    for _ in 0..200 {
        fixture.vpn.refresh().await;
        status = fixture.vpn.status();
        if status.phase == Phase::Connected {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    assert_eq!(status.phase, Phase::Connected, "{status:?}");
    let orders: Vec<String> = fixture
        .server
        .calls_to("/v1/vpn/status")
        .into_iter()
        .filter(|call| call.method == axum::http::Method::PUT)
        .map(|call| String::from_utf8(call.body).unwrap())
        .collect();
    assert_eq!(orders.len(), 2, "{orders:?}");
    assert!(orders[0].contains("stopped"), "{orders:?}");
    assert!(orders[1].contains("running"), "{orders:?}");
}

#[tokio::test]
async fn the_choice_of_the_user_survives_a_restart() {
    let fixture = fixture(None, false).await;
    gluetun(&fixture.server, "running");
    fixture.vpn.set_enabled(true).await.unwrap();

    let reopened = Vpn::with_timing(
        fixture.client.clone(),
        fixture.directory.path(),
        GluetunConfig::new(None, None),
        timing(),
    );

    assert!(reopened.enabled());
}

#[tokio::test]
async fn a_test_with_the_vpn_off_asks_qobuz_directly() {
    let fixture = fixture(None, false).await;
    fixture
        .server
        .on_json("/api/genre/list", json!({ "genres": { "items": [] } }));

    assert_eq!(fixture.vpn.test_qobuz().await, Verdict::Reachable);
    assert_eq!(
        fixture.vpn.status().qobuz.map(|test| test.verdict),
        // Kept, and shown only while the VPN is on
        None
    );
}

// ─── The server changed by itself until Qobuz accepts the address ───

/// A `gluetun` that counts how many times its VPN was started again, and a Qobuz that turns the
/// address away until it has been started again `accepts_after` times. The proxy is the server
/// itself, so that what goes through it is answered.
struct Searching {
    server: FakeServer,
    vpn: Vpn,
    restarts: Arc<AtomicUsize>,
}

async fn searching(
    accepts_after: Option<usize>,
    max_changes: u32,
    pause_unit: Duration,
) -> Searching {
    let server = FakeServer::start().await;
    let client = server.client();
    client.start_session(common::session());
    let restarts = Arc::new(AtomicUsize::new(0));

    let state = Arc::new(Mutex::new("running".to_owned()));
    let shared = Arc::clone(&state);
    let counted = Arc::clone(&restarts);
    server.on("/v1/vpn/status", move |call| {
        if call.method == axum::http::Method::PUT {
            let asked: serde_json::Value = serde_json::from_slice(&call.body).unwrap();
            let status = asked["status"].as_str().unwrap().to_owned();
            if status == "running" {
                counted.fetch_add(1, Ordering::SeqCst);
            }
            *shared.lock().unwrap() = status;
            return Reply::json(json!({ "outcome": "ok" }));
        }
        Reply::json(json!({ "status": *shared.lock().unwrap() }))
    });
    server.on_json(
        "/v1/publicip/ip",
        json!({ "public_ip": "203.0.113.9", "country": "France" }),
    );
    let seen = Arc::clone(&restarts);
    server.on("/api/genre/list", move |_| match accepts_after {
        Some(needed) if seen.load(Ordering::SeqCst) >= needed => {
            Reply::json(json!({ "genres": { "items": [] } }))
        }
        _ => Reply::text("<html>Access Denied</html>").with_status(403),
    });

    let directory = tempfile::tempdir().unwrap();
    let vpn = Vpn::with_timing(
        client,
        directory.path(),
        GluetunConfig {
            control: server.url().to_owned(),
            proxy: server.url().to_owned(),
            on_by_default: false,
        },
        Timing {
            pause_unit,
            max_changes,
            ..timing()
        },
    );
    std::mem::forget(directory);
    Searching {
        server,
        vpn,
        restarts,
    }
}

async fn until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..500 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{what}");
}

#[tokio::test]
async fn a_refused_address_makes_it_change_the_server_until_qobuz_accepts() {
    let search = searching(Some(2), 10, Duration::from_millis(1)).await;

    search.vpn.set_enabled(true).await.unwrap();
    until("the search did not end well", || {
        let status = search.vpn.status();
        status.qobuz.map(|test| test.verdict) == Some(Verdict::Reachable) && !status.auto.searching
    })
    .await;

    let status = search.vpn.status();
    assert_eq!(
        search.restarts.load(Ordering::SeqCst),
        2,
        "two other servers were tried"
    );
    assert_eq!(
        status.auto.attempts, 0,
        "the count begins again once Qobuz accepts"
    );
    assert!(!status.auto.gave_up);
    assert_eq!(status.phase, Phase::Connected);
}

#[tokio::test]
async fn it_gives_up_after_the_limit_and_does_not_go_on() {
    let search = searching(None, 3, Duration::from_millis(1)).await;

    search.vpn.set_enabled(true).await.unwrap();
    until("it did not give up", || search.vpn.status().auto.gave_up).await;

    let status = search.vpn.status();
    assert_eq!(status.auto.attempts, 3);
    assert_eq!(status.auto.max, 3);
    assert!(!status.auto.searching);
    assert_eq!(search.restarts.load(Ordering::SeqCst), 3);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        search.restarts.load(Ordering::SeqCst),
        3,
        "it went on after giving up"
    );
}

#[tokio::test]
async fn with_it_switched_off_the_server_is_left_alone() {
    let search = searching(None, 10, Duration::from_millis(1)).await;
    assert!(search.vpn.auto_change(), "it is on until the user says not");
    search.vpn.set_auto_change(false);

    search.vpn.set_enabled(true).await.unwrap();
    until("the test of Qobuz did not come", || {
        search.vpn.status().qobuz.is_some()
    })
    .await;
    tokio::time::sleep(Duration::from_millis(200)).await;

    let status = search.vpn.status();
    assert_eq!(
        status.qobuz.map(|test| test.verdict),
        Some(Verdict::Blocked)
    );
    assert!(!status.auto.enabled);
    assert!(!status.auto.searching);
    assert_eq!(search.restarts.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn switching_the_vpn_off_stops_the_search() {
    // Long pauses: the search is waiting between two changes
    let search = searching(None, 50, Duration::from_millis(60)).await;
    search.vpn.set_enabled(true).await.unwrap();
    until("the search did not start", || {
        search.vpn.status().auto.searching
    })
    .await;

    search.vpn.set_enabled(false).await.unwrap();
    let tried = search.restarts.load(Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(800)).await;

    let status = search.vpn.status();
    assert!(!status.auto.searching);
    assert!(
        search.restarts.load(Ordering::SeqCst) <= tried + 1,
        "the search went on with the VPN off"
    );
    let _ = &search.server;
}
