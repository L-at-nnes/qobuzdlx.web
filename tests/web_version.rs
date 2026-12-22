mod common;

use common::Reply;
use common::app::TestApp;
use serde_json::json;

const LATEST: &str = "/example/project/releases/latest";

fn release(tag: &str) -> serde_json::Value {
    json!({ "tag_name": tag, "html_url": "https://elsewhere.example/ignored", "draft": false })
}

#[tokio::test]
async fn the_version_that_runs_is_told() {
    let app = TestApp::start().await;
    app.releases.on_json(LATEST, release("v9.9.9"));

    let answer = app.browser().get("/api/version").await;

    assert_eq!(answer.status, 200);
    assert_eq!(answer.json()["version"], "1.0.0");
}

#[tokio::test]
async fn a_newer_release_is_named_with_its_page() {
    let app = TestApp::start().await;
    app.releases.on_json(LATEST, release("v9.9.9"));

    let answer = app.browser().get("/api/version").await.json();

    assert_eq!(answer["latest"], "9.9.9");
    assert_eq!(answer["update_check"], true);
    // The address is built from the project, not taken from what the answer says
    assert_eq!(
        answer["release_url"],
        "https://github.com/example/project/releases/tag/v9.9.9"
    );
}

#[tokio::test]
async fn the_release_that_runs_is_not_offered() {
    let app = TestApp::start().await;
    app.releases.on_json(LATEST, release("v1.0.0"));

    let answer = app.browser().get("/api/version").await.json();

    assert_eq!(answer["latest"], json!(null));
    assert_eq!(answer["release_url"], json!(null));
}

#[tokio::test]
async fn github_not_answering_is_not_an_error() {
    let app = TestApp::start().await;
    app.releases.on(LATEST, |_| Reply::status(500));

    let answer = app.browser().get("/api/version").await;

    assert_eq!(answer.status, 200);
    assert_eq!(answer.json()["latest"], json!(null));
}

#[tokio::test]
async fn nothing_is_asked_when_the_check_is_off() {
    let app = TestApp::start().await;
    app.releases.on_json(LATEST, release("v9.9.9"));
    app.state
        .settings
        .update(|settings| settings.advanced.update_check = false)
        .unwrap();

    let answer = app.browser().get("/api/version").await.json();

    assert_eq!(answer["update_check"], false);
    assert_eq!(answer["latest"], json!(null));
    assert_eq!(app.releases.count(LATEST), 0);
}

#[tokio::test]
async fn the_answer_is_kept_instead_of_asking_again_for_every_page() {
    let app = TestApp::start().await;
    app.releases.on_json(LATEST, release("v9.9.9"));

    for _ in 0..3 {
        app.browser().get("/api/version").await;
    }

    assert_eq!(app.releases.count(LATEST), 1);
}

#[tokio::test]
async fn the_version_is_behind_the_password() {
    let app = TestApp::start_with(Some("correct horse battery")).await;

    assert_eq!(app.browser().get("/api/version").await.status, 401);
}
