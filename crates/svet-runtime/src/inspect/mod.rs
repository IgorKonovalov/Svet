//! Game-agnostic `svet-inspect` line protocol (ADR-0093, ADR-0115, ADR-0107): tab-separated
//! commands (`hello`, `tree`, `scene`, `files`, `open`, `get`, `flip`, `step`, `set`, `act`,
//! `pause`, `play`, `watch`, `unwatch`, `rows`) answered over any [`Host`] through a
//! thread-free [`Session`] (for in-process editors) or a loopback TCP [`Server`] (for agents).
//!
//! Nothing here names a game or testbed entry, group or page: a host supplies its own tree,
//! pages, and editor [`Roles`].

pub mod server;
pub mod session;

pub use server::{ClientId, REPLY_LINES, Server};
pub use session::{
    CONTOUR_DEFAULT_SIZE, CONTOUR_DEFAULT_STEP, ElevationGrid, Glance, Hello, Hold, Host, REPLIES,
    Roles, STREAMS, Session, VERBS, VERSION, err, field,
};

use std::net::SocketAddr;

/// The default port `--inspect` opens when given no explicit address.
pub const DEFAULT_PORT: u16 = 8586;

/// The default loopback address, `127.0.0.1:8586`.
pub fn default_addr() -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], DEFAULT_PORT))
}

/// Parses `text` as a loopback `IP:PORT` socket address; refuses non-loopback addresses.
pub fn parse_addr(text: &str) -> Result<SocketAddr, String> {
    let addr: SocketAddr = text
        .parse()
        .map_err(|e| format!("\"{text}\" is no IP:PORT ({e})"))?;
    if !addr.ip().is_loopback() {
        return Err(format!(
            "{addr} is not loopback; the inspector listens on 127.0.0.1 only"
        ));
    }
    Ok(addr)
}
