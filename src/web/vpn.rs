//! The VPN: where it stands, and the actions of the settings page.
//!
//! The VPN is a `gluetun` container beside the application. These routes only relay what it says
//! and what the user asks of it.

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;

use super::error::{ApiError, ApiResult};
use super::state::AppState;
use crate::vpn::{Status, Unavailable};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/vpn", get(status).put(switch))
        .route("/vpn/change", post(change))
        .route("/vpn/test", post(test_qobuz))
}

fn unavailable(_: Unavailable) -> ApiError {
    ApiError::unprocessable(
        "vpn_unavailable",
        "no gluetun answers: start the VPN container first (see the README)",
    )
}

/// Asks `gluetun` and says what it answered.
async fn status(State(state): State<AppState>) -> Json<Status> {
    state.vpn.refresh().await;
    Json(state.vpn.status())
}

#[derive(Deserialize)]
struct Switch {
    enabled: bool,
}

/// Switches the VPN on or off for the requests of the application.
async fn switch(
    State(state): State<AppState>,
    Json(switch): Json<Switch>,
) -> ApiResult<Json<Status>> {
    state
        .vpn
        .set_enabled(switch.enabled)
        .await
        .map(Json)
        .map_err(unavailable)
}

/// Asks `gluetun` for another server. The answer comes at once, saying it is connecting.
async fn change(State(state): State<AppState>) -> ApiResult<Json<Status>> {
    state.vpn.change().await.map(Json).map_err(unavailable)
}

/// Asks Qobuz through the route in use and says what it answered.
async fn test_qobuz(State(state): State<AppState>) -> Json<Status> {
    state.vpn.test_qobuz().await;
    Json(state.vpn.status())
}
