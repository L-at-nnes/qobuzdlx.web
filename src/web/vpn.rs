//! The VPN: its servers, its state, and the actions of the settings page.
//!
//! Nothing here returns a key: a server is shown by its name, its endpoint and its address.

use axum::extract::{Path, State};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use super::error::{ApiError, ApiResult};
use super::state::AppState;
use crate::vpn::{ProfileError, Status, Summary};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/vpn", get(overview).put(switch))
        .route("/vpn/servers", post(add_server))
        .route("/vpn/servers/{id}", delete(remove_server))
        .route("/vpn/server", put(choose_server))
        .route("/vpn/change", post(change_server))
        .route("/vpn/test", post(test_qobuz))
}

/// What the page needs to draw itself.
#[derive(Serialize)]
struct Overview {
    status: Status,
    servers: Vec<Summary>,
    /// The server the VPN uses, or would use.
    selected: Option<String>,
}

fn overview_of(state: &AppState) -> Overview {
    Overview {
        status: state.vpn.status(),
        servers: state.vpn.profiles().list(),
        selected: state.vpn.profiles().active_id(),
    }
}

fn problem(error: &ProfileError) -> ApiError {
    match error {
        ProfileError::Unknown => ApiError::not_found("unknown_vpn_server", error.to_string()),
        ProfileError::Storage(_) => ApiError::internal(error.to_string()),
        ProfileError::TooMany => ApiError::unprocessable("too_many_vpn_servers", error.to_string()),
        ProfileError::Empty
        | ProfileError::TooLong
        | ProfileError::Invalid(_)
        | ProfileError::NoEndpoint => {
            ApiError::unprocessable("invalid_vpn_config", error.to_string())
        }
    }
}

async fn overview(State(state): State<AppState>) -> Json<Overview> {
    Json(overview_of(&state))
}

#[derive(Deserialize)]
struct Switch {
    enabled: bool,
}

/// Switches the VPN on, which connects, or off. The answer comes when the connection has either
/// worked or failed.
async fn switch(
    State(state): State<AppState>,
    Json(switch): Json<Switch>,
) -> ApiResult<Json<Overview>> {
    if switch.enabled {
        if state.vpn.profiles().list().is_empty() {
            return Err(ApiError::unprocessable(
                "no_vpn_server",
                "add a WireGuard server before switching the VPN on",
            ));
        }
        state.vpn.enable().await.map_err(|error| problem(&error))?;
    } else {
        state.vpn.disable().await.map_err(|error| problem(&error))?;
    }
    Ok(Json(overview_of(&state)))
}

#[derive(Deserialize)]
struct NewServer {
    #[serde(default)]
    name: Option<String>,
    /// The text of a `wg-quick` configuration.
    config: String,
}

async fn add_server(
    State(state): State<AppState>,
    Json(server): Json<NewServer>,
) -> ApiResult<Json<Overview>> {
    state
        .vpn
        .profiles()
        .add(server.name.as_deref(), &server.config)
        .map_err(|error| problem(&error))?;
    Ok(Json(overview_of(&state)))
}

async fn remove_server(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Overview>> {
    let profiles = state.vpn.profiles();
    let was_selected = profiles.active_id().as_deref() == Some(id.as_str());
    let was_enabled = profiles.enabled();
    profiles.remove(&id).map_err(|error| problem(&error))?;
    if was_enabled && !profiles.enabled() {
        // The last server went, and the VPN with it
        state.vpn.disable().await.map_err(|error| problem(&error))?;
    } else if was_enabled && was_selected {
        // Another server takes its place
        state.vpn.connect().await;
    }
    Ok(Json(overview_of(&state)))
}

#[derive(Deserialize)]
struct Choice {
    id: String,
}

async fn choose_server(
    State(state): State<AppState>,
    Json(choice): Json<Choice>,
) -> ApiResult<Json<Overview>> {
    state
        .vpn
        .choose(&choice.id)
        .await
        .map_err(|error| problem(&error))?;
    Ok(Json(overview_of(&state)))
}

/// Disconnects and connects again, to the next server when there is one.
async fn change_server(State(state): State<AppState>) -> ApiResult<Json<Overview>> {
    if state.vpn.profiles().list().is_empty() {
        return Err(ApiError::unprocessable(
            "no_vpn_server",
            "add a WireGuard server first",
        ));
    }
    state.vpn.change().await.map_err(|error| problem(&error))?;
    Ok(Json(overview_of(&state)))
}

/// Asks Qobuz through the route in use and says what it answered.
async fn test_qobuz(State(state): State<AppState>) -> Json<Overview> {
    state.vpn.test_qobuz().await;
    Json(overview_of(&state))
}
