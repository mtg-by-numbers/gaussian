//! `gx-server::net`: the host over TCP, one JSON line per message, and the
//! bot seats the server runs itself.
//!
//! Each connection is two threads: a reader that takes the `hello`, then
//! hands every line to [`Host::handle`], and a writer that sends the seat's
//! waiting lines whenever the host changes. A bot seat is one thread that
//! reads its lines and answers through the same [`Host::handle`], so it
//! plays from the bytes a remote client would get. WebSocket is not
//! offered: the dependency policy (`deny.toml`) allows no crate for it
//! (17, "Transport").
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;

use gx_view::ce::part::Program;

use crate::bot::Policy;
use crate::host::Host;
use crate::session::State;
use crate::wire;

/// The host behind a lock, and a signal for every change.
pub struct Shared<P: Program> {
    /// The host.
    pub host: Mutex<Host<P>>,
    /// Notified after every handled line.
    pub changed: Condvar,
}

impl<P: Program> Shared<P> {
    /// Shares `host`.
    pub fn new(host: Host<P>) -> Arc<Self> {
        Arc::new(Self {
            host: Mutex::new(host),
            changed: Condvar::new(),
        })
    }

    /// The host, locked (a poisoned lock still holds a usable host).
    pub fn lock(&self) -> MutexGuard<'_, Host<P>> {
        self.host
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Waits for the next change (every handled line, join and leave
    /// notifies).
    pub fn wait<'a>(&self, g: MutexGuard<'a, Host<P>>) -> MutexGuard<'a, Host<P>> {
        self.changed
            .wait(g)
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Whether game `gi` has ended.
    pub fn over(&self, gi: usize) -> bool {
        self.lock()
            .games
            .get(gi)
            .is_none_or(|g| !matches!(g.session.state(), State::Posed(_)))
    }
}

/// Accepts connections on `listener` until the process ends.
pub fn serve<P: Program + Send + 'static>(listener: TcpListener, shared: Arc<Shared<P>>) {
    for stream in listener.incoming().flatten() {
        let s = Arc::clone(&shared);
        thread::spawn(move || connection(stream, &s));
    }
}

fn connection<P: Program + Send + 'static>(stream: TcpStream, shared: &Arc<Shared<P>>) {
    // One line is one message: send it now, not after a delayed ack.
    let _ = stream.set_nodelay(true);
    let Ok(read_half) = stream.try_clone() else {
        return;
    };
    let mut lines = BufReader::new(read_half).lines();
    let Some(Ok(first)) = lines.next() else {
        return;
    };
    let joined = shared.lock().hello(&first);
    let (gi, seat) = match joined {
        Ok(x) => x,
        Err(e) => {
            let mut w = stream;
            let _ = writeln!(w, "{}", wire::refused(None, &e));
            return;
        }
    };
    let closed = Arc::new(AtomicBool::new(false));
    let writer = {
        let (s, c) = (Arc::clone(shared), Arc::clone(&closed));
        thread::spawn(move || write_loop(stream, &s, gi, seat, &c))
    };
    shared.changed.notify_all();
    for line in lines {
        let Ok(line) = line else { break };
        if wire::read(&line).is_ok_and(|v| wire::kind(&v) == "bye") {
            break;
        }
        shared.lock().handle(gi, seat, &line);
        shared.changed.notify_all();
    }
    closed.store(true, Ordering::SeqCst);
    shared.lock().leave(gi, seat);
    shared.changed.notify_all();
    let _ = writer.join();
}

fn write_loop<P: Program>(
    mut stream: TcpStream,
    shared: &Shared<P>,
    gi: usize,
    seat: u8,
    closed: &AtomicBool,
) {
    let mut g = shared.lock();
    while !closed.load(Ordering::SeqCst) {
        let out = g.take(gi, seat);
        if out.is_empty() {
            g = shared.wait(g);
            continue;
        }
        drop(g);
        for line in out {
            if writeln!(stream, "{line}").is_err() {
                return;
            }
        }
        let _ = stream.flush();
        g = shared.lock();
    }
}

/// Runs seat `seat` of game `gi` as a bot of `policy` on its own thread,
/// until the game ends.
pub fn spawn_bot<P: Program + Send + 'static>(
    shared: &Arc<Shared<P>>,
    gi: usize,
    seat: u8,
    mut policy: Policy,
) -> thread::JoinHandle<()> {
    shared.lock().join_bot(gi, seat);
    let s = Arc::clone(shared);
    thread::spawn(move || {
        let mut g = s.lock();
        loop {
            let out = g.take(gi, seat);
            if out.is_empty() {
                g = s.wait(g);
                continue;
            }
            let mut done = false;
            for line in out {
                let Ok(v) = wire::read(&line) else { continue };
                match wire::kind(&v) {
                    "decision" => {
                        if let Ok(ask) = wire::read_ask(&v) {
                            let a = policy.choose(&ask);
                            g.handle(gi, seat, &wire::answer(&a));
                        }
                    }
                    "over" => done = true,
                    _ => {}
                }
            }
            s.changed.notify_all();
            if done {
                return;
            }
        }
    })
}
