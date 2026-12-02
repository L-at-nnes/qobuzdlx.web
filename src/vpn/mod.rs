//! An optional VPN, a `WireGuard` tunnel run inside the application.
//!
//! No network interface is created and nothing needs administrator rights: the tunnel speaks
//! `WireGuard` to the server over UDP, and the requests to Qobuz go through a SOCKS5 proxy that
//! listens on this machine only. Nothing else on the machine uses the tunnel.

mod profiles;
mod tunnel;

pub use profiles::{ProfileError, Profiles, Summary};
pub use tunnel::{Exit, Failure, Phase, ServerInfo, Status, Test, Verdict, Vpn};
