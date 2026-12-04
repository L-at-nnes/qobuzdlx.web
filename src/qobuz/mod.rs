//! Client of the Qobuz API.

mod auth;
mod catalogue;
mod client;
mod credentials;
mod error;
mod models;
mod pagination;
pub mod profile;
mod reach;
mod session;
mod sessions;
mod signing;
mod vault;

pub use auth::SessionCheck;
pub use catalogue::FavoriteKind;
pub use client::{Client, ClientConfig, Result, RetryPolicy, retry_after_of};
pub use error::Error;
pub use models::*;
pub use reach::Reach;
pub use session::{Account, AppCredentials, Session, SessionEvent};
pub use sessions::{Restored, Sessions, SignInError};
pub use signing::sign_file_url;
