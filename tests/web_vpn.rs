mod common;

use common::app::TestApp;
use serde_json::json;

#[tokio::test]
async fn without_a_gluetun_the_vpn_is_unavailable_and_off() {
    let app = TestApp::start().await;

    let answer = app.browser().get("/api/vpn").await;

    assert_eq!(answer.status, 200);
    let status = answer.json();
    assert_eq!(status["available"], false);
    assert_eq!(status["enabled"], false);
    assert_eq!(status["phase"], "off");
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
    assert_eq!(
        app.browser()
            .post("/api/vpn/change", json!({}))
            .await
            .status,
        401
    );
}

#[tokio::test]
async fn the_vpn_cannot_be_switched_on_or_changed_without_a_gluetun() {
    let app = TestApp::start().await;

    let switched = app
        .browser()
        .put("/api/vpn", json!({ "enabled": true }))
        .await;
    let changed = app.browser().post("/api/vpn/change", json!({})).await;

    assert_eq!(switched.status, 422);
    assert_eq!(switched.json()["error"], "vpn_unavailable");
    assert_eq!(changed.status, 422);
    assert_eq!(changed.json()["error"], "vpn_unavailable");
}

#[tokio::test]
async fn switching_the_vpn_off_when_it_is_off_is_fine() {
    let app = TestApp::start().await;

    let answer = app
        .browser()
        .put("/api/vpn", json!({ "enabled": false }))
        .await;

    assert_eq!(answer.status, 200);
    assert_eq!(answer.json()["enabled"], false);
}

#[tokio::test]
async fn a_test_of_qobuz_answers_with_the_state() {
    let app = TestApp::start().await;

    let answer = app.browser().post("/api/vpn/test", json!({})).await;

    assert_eq!(answer.status, 200);
    assert_eq!(answer.json()["phase"], "off");
}

#[tokio::test]
async fn the_change_of_server_by_itself_is_on_until_the_user_switches_it_off() {
    let app = TestApp::start().await;

    let before = app.browser().get("/api/vpn").await.json();
    let off = app
        .browser()
        .put("/api/vpn/auto", json!({ "enabled": false }))
        .await;
    let after = app.browser().get("/api/vpn").await.json();

    assert_eq!(before["auto"]["enabled"], true);
    assert_eq!(before["auto"]["max"], 100);
    assert_eq!(before["auto"]["searching"], false);
    assert_eq!(off.status, 200);
    assert_eq!(off.json()["auto"]["enabled"], false);
    assert_eq!(after["auto"]["enabled"], false);
}
