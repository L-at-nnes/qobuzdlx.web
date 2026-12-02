mod common;

use std::net::UdpSocket;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use base64::Engine as _;
use boringtun::noise::{Tunn, TunnResult};
use boringtun::x25519::{PublicKey, StaticSecret};
use common::{FakeServer, Reply};
use qobuzdlx::qobuz::Client;
use qobuzdlx::vpn::{Failure, Phase, Profiles, Verdict, Vpn};
use serde_json::json;
use wgproxyrs::keys::generate_keypair;

fn config(endpoint: &str, server_public: &str, private: &str) -> String {
    format!(
        "[Interface]\nPrivateKey = {private}\nAddress = 10.2.0.2/32\nDNS = 10.2.0.1\n\n[Peer]\nPublicKey = {server_public}\nAllowedIPs = 0.0.0.0/0\nEndpoint = {endpoint}\nPersistentKeepalive = 25\n"
    )
}

/// A configuration for a server that does not exist: nobody answers on that port.
fn silent_server_config() -> String {
    let client = generate_keypair();
    let server = generate_keypair();
    let silent = UdpSocket::bind("127.0.0.1:0").unwrap();
    let port = silent.local_addr().unwrap().port();
    // The socket is closed here: the port stays silent
    drop(silent);
    config(
        &format!("127.0.0.1:{port}"),
        &server.public_key_b64,
        &client.private_key_b64,
    )
}

struct Fixture {
    server: FakeServer,
    client: Client,
    profiles: Profiles,
    vpn: Vpn,
    _directory: tempfile::TempDir,
}

async fn fixture() -> Fixture {
    let server = FakeServer::start().await;
    let client = server.client();
    client.start_session(common::session());
    let directory = tempfile::tempdir().unwrap();
    let profiles = Profiles::open(directory.path());
    let vpn = Vpn::with_timeouts(
        profiles.clone(),
        client.clone(),
        Duration::from_millis(1500),
        Duration::from_millis(300),
    );
    Fixture {
        server,
        client,
        profiles,
        vpn,
        _directory: directory,
    }
}

/// A `WireGuard` server that only answers handshakes, for as long as it lives.
struct Responder {
    endpoint: String,
    public_key: String,
    stop: Arc<AtomicBool>,
}

fn key(text: &str) -> [u8; 32] {
    base64::engine::general_purpose::STANDARD
        .decode(text)
        .unwrap()
        .try_into()
        .unwrap()
}

impl Responder {
    fn start(client_public: &str) -> Self {
        let server = generate_keypair();
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket
            .set_read_timeout(Some(Duration::from_millis(100)))
            .unwrap();
        let endpoint = socket.local_addr().unwrap().to_string();
        let stop = Arc::new(AtomicBool::new(false));

        let mut tunnel = Tunn::new(
            StaticSecret::from(key(&server.private_key_b64)),
            PublicKey::from(key(client_public)),
            None,
            None,
            7,
            None,
        );
        let stopping = Arc::clone(&stop);
        std::thread::spawn(move || {
            let mut received = vec![0u8; 2048];
            let mut out = vec![0u8; 2048];
            while !stopping.load(Ordering::Relaxed) {
                let Ok((length, from)) = socket.recv_from(&mut received) else {
                    continue;
                };
                let mut input: &[u8] = &received[..length];
                while let TunnResult::WriteToNetwork(packet) =
                    tunnel.decapsulate(None, input, &mut out)
                {
                    let _ = socket.send_to(packet, from);
                    input = &[];
                }
            }
        });
        Self {
            endpoint,
            public_key: server.public_key_b64,
            stop,
        }
    }
}

impl Drop for Responder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn answering_config() -> (String, Responder) {
    let client = generate_keypair();
    let responder = Responder::start(&client.public_key_b64);
    let text = config(
        &responder.endpoint,
        &responder.public_key,
        &client.private_key_b64,
    );
    (text, responder)
}

#[tokio::test]
async fn a_vpn_that_was_never_set_up_is_off() {
    let fixture = fixture().await;

    let status = fixture.vpn.status();

    assert!(!status.enabled);
    assert_eq!(status.phase, Phase::Off);
    assert!(status.server.is_none());
    assert!(status.exit.is_none());
}

#[tokio::test]
async fn the_vpn_cannot_be_switched_on_without_a_server() {
    let fixture = fixture().await;

    assert!(fixture.vpn.enable().is_err());
    assert_eq!(fixture.vpn.status().phase, Phase::Off);
}

#[tokio::test]
async fn a_server_that_does_not_answer_fails_and_nothing_goes_out_directly() {
    let fixture = fixture().await;
    fixture
        .server
        .on_json("/api/track/get", json!({ "id": 7, "title": "Song" }));
    fixture
        .profiles
        .add(Some("silent"), &silent_server_config())
        .unwrap();

    let started = fixture.vpn.enable().unwrap();
    assert_eq!(
        started.phase,
        Phase::Connecting,
        "the answer comes before the end"
    );
    let status = fixture.vpn.settled().await;

    assert!(status.enabled);
    assert_eq!(status.phase, Phase::Failed);
    assert_eq!(status.failure, Some(Failure::Handshake));
    assert_eq!(status.server.as_ref().unwrap().name, "silent");
    // The VPN is on: with no tunnel the request fails, it does not leave from the real address
    assert!(
        fixture.client.track(7).await.is_err(),
        "the request went out without the tunnel"
    );
    assert_eq!(fixture.server.count("/api/track/get"), 0);
}

#[tokio::test]
async fn switching_the_vpn_off_sends_requests_directly_again() {
    let fixture = fixture().await;
    fixture
        .server
        .on_json("/api/track/get", json!({ "id": 7, "title": "Song" }));
    fixture.profiles.add(None, &silent_server_config()).unwrap();
    fixture.vpn.enable().unwrap();
    fixture.vpn.settled().await;
    assert!(fixture.client.track(7).await.is_err());

    let status = fixture.vpn.disable().await.unwrap();

    assert_eq!(status.phase, Phase::Off);
    assert!(!status.enabled);
    assert_eq!(fixture.client.track(7).await.unwrap().title, "Song");
}

#[tokio::test]
async fn a_server_that_answers_the_handshake_connects() {
    let fixture = fixture().await;
    let (text, _responder) = answering_config();
    fixture.profiles.add(Some("alpine"), &text).unwrap();

    fixture.vpn.enable().unwrap();
    let status = fixture.vpn.settled().await;

    assert_eq!(status.phase, Phase::Connected, "{status:?}");
    assert_eq!(status.failure, None);
    assert!(status.handshake_age_seconds.is_some());
    assert_eq!(status.server.unwrap().name, "alpine");
}

#[tokio::test]
async fn changing_server_goes_to_the_next_one_and_reconnects() {
    let fixture = fixture().await;
    let (first, _first_server) = answering_config();
    let (second, _second_server) = answering_config();
    fixture.profiles.add(Some("one"), &first).unwrap();
    fixture.profiles.add(Some("two"), &second).unwrap();
    fixture.vpn.enable().unwrap();
    fixture.vpn.settled().await;
    assert_eq!(fixture.vpn.status().server.unwrap().name, "one");

    fixture.vpn.change().unwrap();
    let status = fixture.vpn.settled().await;

    assert_eq!(status.phase, Phase::Connected, "{status:?}");
    assert_eq!(status.server.unwrap().name, "two");
}

#[tokio::test]
async fn a_test_through_a_blocked_route_says_so() {
    let fixture = fixture().await;
    fixture.server.on("/api/genre/list", |_| {
        Reply::text("<html>Access Denied</html>").with_status(403)
    });

    assert_eq!(fixture.vpn.test_qobuz().await, Verdict::Blocked);
    assert_eq!(
        fixture.vpn.status().qobuz.map(|test| test.verdict),
        Some(Verdict::Blocked)
    );
}

#[tokio::test]
async fn a_test_that_gets_an_answer_says_reachable() {
    let fixture = fixture().await;
    fixture
        .server
        .on_json("/api/genre/list", json!({ "genres": { "items": [] } }));

    assert_eq!(fixture.vpn.test_qobuz().await, Verdict::Reachable);
}

#[tokio::test]
async fn switching_off_while_connecting_does_not_wait_for_the_server() {
    let fixture = fixture().await;
    fixture.profiles.add(None, &silent_server_config()).unwrap();
    fixture.vpn.enable().unwrap();

    let started = std::time::Instant::now();
    let status = fixture.vpn.disable().await.unwrap();

    assert!(
        started.elapsed() < Duration::from_millis(1000),
        "it waited for the handshake"
    );
    assert_eq!(status.phase, Phase::Off);
    assert!(!status.enabled);
}
