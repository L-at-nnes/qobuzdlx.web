//! An optional VPN, provided by a [`gluetun`](https://github.com/qdm12/gluetun) container that
//! runs next to the application.
//!
//! `gluetun` holds the `WireGuard` key, picks the server, and keeps the firewall shut when the
//! tunnel is down. The application only does two things with it: it sends its requests to Qobuz
//! through the HTTP proxy of `gluetun`, and it talks to its control server to know where the
//! requests come from and to ask for another server. With no `gluetun` around (the default),
//! nothing here does anything: the requests go out directly.

mod gluetun;

pub use gluetun::{
    Auto, Exit, Failure, GluetunConfig, Phase, Status, Test, Timing, Unavailable, Verdict, Vpn,
};
