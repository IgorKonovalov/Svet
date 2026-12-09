//! The socket: a listener thread accepting loopback clients, a reader thread per client
//! sending its lines to the frame loop, and one writer thread sending the replies back. The
//! frame loop drains the lines where it reads input ([`Server::serve`]) and hands each to its
//! client's [`Session`]; the threads sleep on their sockets and take no core.

use super::session::{Glance, Host, Session};
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};

/// The lines the writer's channel holds: a full channel drops a stream's line, never a reply.
pub const REPLY_LINES: usize = 64;

/// A client, numbered from 0 in the order it connected.
pub type ClientId = u64;

/// What a client's reader hands the frame loop.
enum Event {
    Open,
    Line(String),
    Closed,
}

/// What the frame loop and the listener hand the writer.
enum Out {
    Open(ClientId, TcpStream),
    Line(ClientId, String),
    Close(ClientId),
}

/// The server the frame loop drains: the clients' sessions, the channels to the threads and
/// a reused reply buffer.
pub struct Server {
    addr: SocketAddr,
    events: Receiver<(ClientId, Event)>,
    out: SyncSender<Out>,
    sessions: Vec<(ClientId, Session)>,
    lines: Vec<String>,
}

impl Server {
    /// Binds `addr` (port 0 takes a free one) and starts the listener and the writer.
    pub fn bind(addr: impl ToSocketAddrs) -> std::io::Result<Self> {
        let listener = TcpListener::bind(addr)?;
        let addr = listener.local_addr()?;
        let (events_tx, events) = channel();
        let (out, out_rx) = sync_channel(REPLY_LINES);
        std::thread::Builder::new()
            .name("inspect write".to_owned())
            .spawn(move || write_loop(&out_rx))?;
        let writer = out.clone();
        std::thread::Builder::new()
            .name("inspect listen".to_owned())
            .spawn(move || listen(&listener, &events_tx, &writer))?;
        Ok(Self {
            addr,
            events,
            out,
            sessions: Vec::new(),
            lines: Vec::new(),
        })
    }

    /// The address bound, with the port port 0 took.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The clients connected and not yet gone, as the frame loop has seen them.
    pub fn clients(&self) -> usize {
        self.sessions.len()
    }

    /// Answers every line the clients sent since the last call, in order, over `host`.
    pub fn serve(&mut self, host: &mut dyn Host) {
        while let Ok((id, event)) = self.events.try_recv() {
            self.take(id, event, host);
        }
    }

    /// Waits for the clients' next event (a connect, a line or a close), then answers it and
    /// every one behind it as [`Server::serve`] does; returns the events taken. The tests'
    /// step: it waits on the channel, never on a clock.
    pub fn serve_next(&mut self, host: &mut dyn Host) -> usize {
        let Ok((id, event)) = self.events.recv() else {
            return 0;
        };
        self.take(id, event, host);
        let mut taken = 1;
        while let Ok((id, event)) = self.events.try_recv() {
            self.take(id, event, host);
            taken += 1;
        }
        taken
    }

    fn take(&mut self, id: ClientId, event: Event, host: &mut dyn Host) {
        match event {
            Event::Open => self.sessions.push((id, Session::default())),
            Event::Line(line) => {
                let Some((_, s)) = self.sessions.iter_mut().find(|(c, _)| *c == id) else {
                    return;
                };
                s.handle(&line, host, &mut self.lines);
                for l in self.lines.drain(..) {
                    // A reply waits for room; the writer gone means the process is ending.
                    let _ = self.out.send(Out::Line(id, l));
                }
            }
            Event::Closed => {
                self.sessions.retain(|(c, _)| *c != id);
                let _ = self.out.send(Out::Close(id));
            }
        }
    }

    /// The watched streams' lines for this frame (`glance` none on a frame with no figures,
    /// `notice` the window's notice and when it was set), dropped for a client while the
    /// writer's channel is full.
    pub fn frame(&mut self, glance: Option<&Glance>, notice: Option<(&str, f64)>) {
        for (id, s) in &mut self.sessions {
            s.frame(glance, notice, &mut self.lines);
            for l in self.lines.drain(..) {
                let _ = self.out.try_send(Out::Line(*id, l));
            }
        }
    }
}

fn listen(listener: &TcpListener, events: &Sender<(ClientId, Event)>, out: &SyncSender<Out>) {
    for (id, stream) in (0..).zip(listener.incoming()) {
        let Ok(stream) = stream else { continue };
        let _ = stream.set_nodelay(true);
        let Ok(write) = stream.try_clone() else {
            continue;
        };
        if out.send(Out::Open(id, write)).is_err() || events.send((id, Event::Open)).is_err() {
            return;
        }
        let events = events.clone();
        let spawned = std::thread::Builder::new()
            .name(format!("inspect read {id}"))
            .spawn(move || read_loop(id, stream, &events));
        if spawned.is_err() {
            let _ = out.send(Out::Close(id));
        }
    }
}

fn read_loop(id: ClientId, stream: TcpStream, events: &Sender<(ClientId, Event)>) {
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { break };
        if events.send((id, Event::Line(line))).is_err() {
            return;
        }
    }
    let _ = events.send((id, Event::Closed));
}

fn write_loop(out: &Receiver<Out>) {
    let mut clients: Vec<(ClientId, TcpStream)> = Vec::new();
    for o in out {
        match o {
            Out::Open(id, s) => clients.push((id, s)),
            Out::Close(id) => clients.retain(|(c, _)| *c != id),
            Out::Line(id, mut line) => {
                line.push('\n');
                if let Some(i) = clients.iter().position(|(c, _)| *c == id)
                    && clients[i].1.write_all(line.as_bytes()).is_err()
                {
                    clients.swap_remove(i);
                }
            }
        }
    }
}
