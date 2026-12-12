//! Where a panel's line goes and its reply comes from (ADR-0115, part 4): a protocol
//! [`Session`] over a [`Host`], in process, with no socket. In the window the host is the
//! fly-through's run (`crate::app`); in the tests it is a [`flythrough::inspect::Sink`].

use flythrough::inspect::{Host, Session};

/// Answers one protocol line.
pub trait Link {
    /// The reply lines to `line` (tab-separated fields, no line break), in order.
    fn send(&mut self, line: &str) -> Vec<String>;
}

/// A session over `host`: the panels' link to a host they own.
pub struct Over<H> {
    pub session: Session,
    pub host: H,
}

impl<H: Host> Over<H> {
    pub fn new(host: H) -> Self {
        Self {
            session: Session::default(),
            host,
        }
    }
}

impl<H: Host> Link for Over<H> {
    fn send(&mut self, line: &str) -> Vec<String> {
        let mut out = Vec::new();
        self.session.handle(line, &mut self.host, &mut out);
        out
    }
}
