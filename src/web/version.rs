//! The version that runs, and whether a newer one has been released.

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use serde::Serialize;

use super::state::AppState;

pub fn routes() -> Router<AppState> {
    Router::new().route("/version", get(read))
}

#[derive(Serialize)]
struct Version {
    /// The version that runs: `1.4.5`.
    version: &'static str,
    /// Whether the settings let the application ask GitHub about newer versions.
    update_check: bool,
    /// The latest release, when it is newer than the one that runs.
    latest: Option<String>,
    /// Where that release is described, and its image named.
    release_url: Option<String>,
}

async fn read(State(state): State<AppState>) -> Json<Version> {
    let update_check = state.settings.get().advanced.update_check;
    let newer = if update_check {
        state.updates.newer_than(state.version).await
    } else {
        None
    };
    Json(Version {
        version: state.version,
        update_check,
        latest: newer.as_ref().map(|release| release.version.clone()),
        release_url: newer.map(|release| release.url),
    })
}
