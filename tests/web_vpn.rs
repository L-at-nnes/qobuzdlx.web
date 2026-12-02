mod common;

use common::app::TestApp;
use serde_json::json;
use wgproxyrs::keys::generate_keypair;

fn config(private: &str) -> String {
    let server = generate_keypair();
    format!(
        "[Interface]\nPrivateKey = {private}\nAddress = 10.2.0.2/32\nDNS = 10.2.0.1\n\n[Peer]\nPublicKey = {}\nAllowedIPs = 0.0.0.0/0\nEndpoint = 203.0.113.7:51820\n",
        server.public_key_b64
    )
}

#[tokio::test]
async fn the_vpn_is_off_and_empty_at_first() {
    let app = TestApp::start().await;

    let answer = app.browser().get("/api/vpn").await;

    assert_eq!(answer.status, 200);
    let overview = answer.json();
    assert_eq!(overview["status"]["enabled"], false);
    assert_eq!(overview["status"]["phase"], "off");
    assert_eq!(overview["servers"], json!([]));
    assert_eq!(overview["selected"], json!(null));
}

#[tokio::test]
async fn the_vpn_is_behind_the_password() {
    let app = TestApp::start_with(Some("correct horse battery")).await;

    assert_eq!(app.browser().get("/api/vpn").await.status, 401);
    assert_eq!(
        app.browser()
            .put("/api/vpn", json!({ "enabled": true }))
            .await
            .status,
        401
    );
}

#[tokio::test]
async fn a_server_is_added_and_listed_without_its_key() {
    let app = TestApp::start().await;
    let pair = generate_keypair();

    let answer = app
        .browser()
        .post(
            "/api/vpn/servers",
            json!({ "name": "Zurich", "config": config(&pair.private_key_b64) }),
        )
        .await;

    assert_eq!(answer.status, 200);
    assert!(
        !answer.text.contains(&pair.private_key_b64),
        "the key came back: {}",
        answer.text
    );
    let overview = answer.json();
    assert_eq!(overview["servers"][0]["name"], "Zurich");
    assert_eq!(overview["servers"][0]["endpoint"], "203.0.113.7:51820");
    assert_eq!(overview["servers"][0]["address"], "10.2.0.2/32");
    assert_eq!(overview["selected"], overview["servers"][0]["id"]);
    let reread = app.browser().get("/api/vpn").await;
    assert!(!reread.text.contains(&pair.private_key_b64));
}

#[tokio::test]
async fn a_configuration_that_is_not_one_is_refused_without_quoting_it() {
    let app = TestApp::start().await;
    let pair = generate_keypair();

    let answer = app
        .browser()
        .post(
            "/api/vpn/servers",
            json!({ "config": format!("[Interface]\nPrivateKey = {}\nAddress = nonsense\n", pair.private_key_b64) }),
        )
        .await;

    assert_eq!(answer.status, 422);
    assert_eq!(answer.json()["error"], "invalid_vpn_config");
    assert!(!answer.text.contains(&pair.private_key_b64));
}

#[tokio::test]
async fn the_vpn_cannot_be_switched_on_without_a_server() {
    let app = TestApp::start().await;

    let answer = app
        .browser()
        .put("/api/vpn", json!({ "enabled": true }))
        .await;

    assert_eq!(answer.status, 422);
    assert_eq!(answer.json()["error"], "no_vpn_server");
}

#[tokio::test]
async fn changing_server_needs_one() {
    let app = TestApp::start().await;

    let answer = app.browser().post("/api/vpn/change", json!({})).await;

    assert_eq!(answer.status, 422);
}

#[tokio::test]
async fn a_server_can_be_removed_and_an_unknown_one_is_not_found() {
    let app = TestApp::start().await;
    let pair = generate_keypair();
    let added = app
        .browser()
        .post(
            "/api/vpn/servers",
            json!({ "config": config(&pair.private_key_b64) }),
        )
        .await
        .json();
    let id = added["servers"][0]["id"].as_str().unwrap().to_owned();

    let missing = app
        .browser()
        .delete("/api/vpn/servers/nothing", json!({}))
        .await;
    let removed = app
        .browser()
        .delete(&format!("/api/vpn/servers/{id}"), json!({}))
        .await;

    assert_eq!(missing.status, 404);
    assert_eq!(removed.status, 200);
    assert_eq!(removed.json()["servers"], json!([]));
}
