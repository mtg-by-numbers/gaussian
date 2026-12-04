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
use std::net::{Shutdown, TcpListener, TcpStream};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use gx_policy::registry::Baseline;
use gx_view::ce::part::Program;

use crate::bot::Policy;
use crate::host::{Closed, Host, Key, Native, PANIC_TEXT};
use crate::session::State;
use crate::wire;

/// The host behind a lock, and a signal for every change.
pub struct Shared<P: Program> {
    /// The host.
    pub host: Mutex<Host<P>>,
    /// Notified after every handled line.
    pub changed: Condvar,
    /// Open connections (the soak test reads it back to zero).
    pub conns: Arc<AtomicUsize>,
    /// Running bot threads.
    pub bots: Arc<AtomicUsize>,
}

impl<P: Program> Shared<P> {
    /// Shares `host`.
    pub fn new(host: Host<P>) -> Arc<Self> {
        Arc::new(Self {
            host: Mutex::new(host),
            changed: Condvar::new(),
            conns: Arc::new(AtomicUsize::new(0)),
            bots: Arc::new(AtomicUsize::new(0)),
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

    /// Whether game `k` has ended (or is no longer held).
    pub fn over(&self, k: Key) -> bool {
        self.lock().games.get(&k).is_none_or(|g| {
            g.session
                .as_ref()
                .is_some_and(|s| !matches!(s.state(), State::Posed(_)))
        })
    }
}

/// The server's limits (17, "Failure modes"). Every client is untrusted:
/// each limit bounds what one connection can make the server hold.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// The longest line read, in bytes, before and after `hello`; a longer
    /// line is refused and the connection closed.
    pub line: usize,
    /// How long a connection may take, in all, to send its first line (the
    /// `hello` or `create`).
    pub hello: Duration,
    /// Open connections, joined or not; one more is refused and closed.
    pub connections: usize,
    /// Lines waiting for one seat; a seat past it is dropped (its waiting
    /// lines cleared) and joins again to be resynced.
    pub waiting: usize,
    /// How long one write to a seat may block before the seat is dropped.
    pub write: Duration,
}

impl Limits {
    /// The defaults: 16 KiB lines, 10 s to `hello`, 64 connections, 1024
    /// waiting lines, 30 s per write.
    pub const DEFAULT: Self = Self {
        line: 16 * 1024,
        hello: Duration::from_secs(10),
        connections: 64,
        waiting: 1024,
        write: Duration::from_secs(30),
    };
}

/// Accepts connections on `listener` until the process ends, under
/// [`Limits::DEFAULT`].
pub fn serve<P: Program + Send + 'static>(listener: TcpListener, shared: Arc<Shared<P>>) {
    serve_with(listener, shared, Limits::DEFAULT);
}

/// Accepts connections on `listener` until the process ends, under `limits`.
pub fn serve_with<P: Program + Send + 'static>(
    listener: TcpListener,
    shared: Arc<Shared<P>>,
    limits: Limits,
) {
    let open = Arc::clone(&shared.conns);
    for mut stream in listener.incoming().flatten() {
        if open.fetch_add(1, Ordering::SeqCst) >= limits.connections {
            open.fetch_sub(1, Ordering::SeqCst);
            let _ = writeln!(stream, "{}", wire::refused(None, "server full"));
            let _ = stream.shutdown(Shutdown::Both);
            continue;
        }
        let (s, o) = (Arc::clone(&shared), Arc::clone(&open));
        thread::spawn(move || {
            let _slot = Release {
                count: o,
                shared: Arc::clone(&s),
            };
            connection(stream, &s, limits);
        });
    }
}

/// Gives back one connection or bot slot when its thread ends, unwinding
/// included, and signals the change: a waiter on the counter wakes.
struct Release<P: Program> {
    count: Arc<AtomicUsize>,
    shared: Arc<Shared<P>>,
}

impl<P: Program> Drop for Release<P> {
    fn drop(&mut self) {
        self.count.fetch_sub(1, Ordering::SeqCst);
        // Taking the lock first: a waiter that read the old count holds it
        // until it waits, so the signal cannot fall between the two.
        drop(self.shared.lock());
        self.shared.changed.notify_all();
    }
}

/// Hands `line` to the host. A panic in [`Host::handle`] leaves the game's
/// state in doubt (the session is restored only on an `Err`, never on
/// unwind), so the game is closed, recording the seat and the panic's
/// message ([`Closed::Panicked`]): its place is freed, and every seat's
/// thread ends (a bot at once, a connection's writer after telling its
/// seat). Returns whether the game goes on.
fn handle<P: Program>(g: &mut Host<P>, gi: Key, seat: u8, line: &str) -> bool {
    match catch_unwind(AssertUnwindSafe(|| g.handle(gi, seat, line))) {
        Ok(()) => true,
        Err(e) => {
            let why = Closed::Panicked {
                seat,
                why: panic_why(&*e),
            };
            g.close(gi, why);
            false
        }
    }
}

/// A panic payload's message, cut to [`PANIC_TEXT`] characters so the
/// refused line a seat is sent stays inside [`Limits::line`].
fn panic_why(e: &(dyn std::any::Any + Send)) -> String {
    let text = if let Some(s) = e.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = e.downcast_ref::<String>() {
        s.clone()
    } else {
        "a panic with no message".to_string()
    };
    text.chars().take(PANIC_TEXT).collect()
}

/// A seated connection's end, run however its reader ends (a panic in
/// [`Host::handle`] included, W5-16): the writer is told to stop, and the
/// seat leaves, its waiting lines cleared.
struct Seated<'a, P: Program> {
    shared: &'a Shared<P>,
    gi: Key,
    seat: u8,
    closed: Arc<AtomicBool>,
    stream: TcpStream,
}

impl<P: Program> Drop for Seated<'_, P> {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::SeqCst);
        let _ = self.stream.shutdown(Shutdown::Both);
        self.shared.lock().leave(self.gi, self.seat);
        self.shared.changed.notify_all();
    }
}

/// A bot seat's end, run however its thread ends (a panic in
/// [`Host::handle`] included, W5-16): the seat leaves. Leaving twice, or
/// a game no longer held, is harmless.
struct BotSeat<'a, P: Program> {
    shared: &'a Shared<P>,
    gi: Key,
    seat: u8,
}

impl<P: Program> Drop for BotSeat<'_, P> {
    fn drop(&mut self) {
        self.shared.lock().leave(self.gi, self.seat);
        self.shared.changed.notify_all();
    }
}

/// One line read, at most `max` bytes.
enum Line {
    Text(String),
    End,
    TooLong,
}

/// Reads one line of at most `max` bytes (without its `\n` or `\r\n`),
/// never holding more than `max` bytes of it. `more` is asked before each
/// read of the socket: `false` ends the line (a deadline is spent).
fn read_line(r: &mut impl BufRead, max: usize, more: &mut dyn FnMut() -> bool) -> Line {
    let mut buf = Vec::new();
    loop {
        if !more() {
            return Line::End;
        }
        let avail = match r.fill_buf() {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Line::End,
        };
        if avail.is_empty() {
            return Line::End;
        }
        let (part, used, done) = match avail.iter().position(|&b| b == b'\n') {
            Some(i) => (avail.get(..i).unwrap_or_default(), i + 1, true),
            None => (avail, avail.len(), false),
        };
        if buf.len() + part.len() > max {
            return Line::TooLong;
        }
        buf.extend_from_slice(part);
        r.consume(used);
        if done {
            if buf.last() == Some(&b'\r') {
                buf.pop();
            }
            return String::from_utf8(buf).map_or(Line::End, Line::Text);
        }
    }
}

/// The time now, for the deadline of a connection's first line: a socket
/// timeout is real time, so this is the one place the service reads a clock.
#[allow(
    clippy::disallowed_methods,
    reason = "a connection deadline is real time"
)]
fn now() -> Instant {
    Instant::now()
}

fn connection<P: Program + Send + 'static>(
    stream: TcpStream,
    shared: &Arc<Shared<P>>,
    limits: Limits,
) {
    // One line is one message: send it now, not after a delayed ack.
    let _ = stream.set_nodelay(true);
    let _ = stream.set_write_timeout(Some(limits.write));
    let Ok(read_half) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(read_half);
    let refuse = |mut w: &TcpStream, why: &str| {
        let _ = writeln!(w, "{}", wire::refused(None, why));
        let _ = w.shutdown(Shutdown::Both);
    };
    // `limits.hello` is the whole time for the first line: each read waits
    // only for what is left of it, so a byte at a time holds nothing.
    let deadline = now() + limits.hello;
    let mut left = || {
        let rest = deadline.saturating_duration_since(now());
        !rest.is_zero() && stream.set_read_timeout(Some(rest)).is_ok()
    };
    let first = match read_line(&mut reader, limits.line, &mut left) {
        Line::Text(t) => t,
        Line::TooLong => return refuse(&stream, "line too long"),
        Line::End => return refuse(&stream, "no hello"),
    };
    let _ = stream.set_read_timeout(None);
    if wire::read(&first).is_ok_and(|v| wire::kind(&v) == "create") {
        let made = shared.lock().create(&first);
        start_bots(shared);
        return match made {
            Ok(line) => {
                let mut w = &stream;
                let _ = writeln!(w, "{line}");
                let _ = w.shutdown(Shutdown::Both);
            }
            Err(e) => refuse(&stream, &e),
        };
    }
    let joined = shared.lock().hello(&first);
    start_bots(shared);
    let (gi, seat) = match joined {
        Ok(x) => x,
        Err(e) => return refuse(&stream, &e),
    };
    let Ok(shut) = stream.try_clone() else {
        shared.lock().leave(gi, seat);
        return;
    };
    let closed = Arc::new(AtomicBool::new(false));
    let writer = {
        let (s, c) = (Arc::clone(shared), Arc::clone(&closed));
        thread::spawn(move || write_loop(stream, &s, gi, seat, &c))
    };
    let guard = Seated {
        shared,
        gi,
        seat,
        closed,
        stream: shut,
    };
    shared.changed.notify_all();
    // Past `hello` an overlong line, like the end, closes the connection.
    while let Line::Text(line) = read_line(&mut reader, limits.line, &mut || true) {
        if wire::read(&line).is_ok_and(|v| wire::kind(&v) == "bye") {
            break;
        }
        let mut g = shared.lock();
        let live = handle(&mut g, gi, seat, &line);
        let full = g.waiting(gi, seat) > limits.waiting;
        drop(g);
        start_bots(shared);
        shared.changed.notify_all();
        if full || !live {
            break;
        }
    }
    drop(guard);
    let _ = writer.join();
}

fn write_loop<P: Program>(
    mut stream: TcpStream,
    shared: &Shared<P>,
    gi: Key,
    seat: u8,
    closed: &AtomicBool,
) {
    let mut g = shared.lock();
    while !closed.load(Ordering::SeqCst) {
        if !g.has(gi) {
            // The game was let go under this seat (reaped, or a handler
            // panicked): tell it why, and end the connection. A seat of a
            // finished game is only refused once its lines are delivered
            // (`Host::reap`), so this is not a line it still needs.
            let why = g.why_closed(gi);
            drop(g);
            let _ = writeln!(
                stream,
                "{}",
                wire::refused(None, &format!("game closed: {why}"))
            );
            let _ = stream.shutdown(Shutdown::Both);
            return;
        }
        let out = g.take(gi, seat);
        if out.is_empty() {
            g = shared.wait(g);
            continue;
        }
        drop(g);
        for line in out {
            if writeln!(stream, "{line}").is_err() {
                // A dead or blocked writer drops the seat: the reader sees
                // the closed socket and leaves.
                let _ = stream.shutdown(Shutdown::Both);
                return;
            }
        }
        let _ = stream.flush();
        g = shared.lock();
    }
}

/// Starts every bot seat the host has queued (a table that started, a
/// game resumed).
pub fn start_bots<P: Program + Send + 'static>(shared: &Arc<Shared<P>>) {
    let bots = shared.lock().take_bots();
    for (k, seat, p) in bots {
        spawn_bot(shared, k, seat, p);
    }
}

/// Runs seat `seat` of game `gi` as a bot of `policy` on its own thread,
/// until the game ends or is no longer held; the seat then leaves.
pub fn spawn_bot<P: Program + Send + 'static>(
    shared: &Arc<Shared<P>>,
    gi: Key,
    seat: u8,
    mut policy: Policy,
) -> thread::JoinHandle<()> {
    shared.lock().join_bot(gi, seat);
    let s = Arc::clone(shared);
    s.bots.fetch_add(1, Ordering::SeqCst);
    let count = Release {
        count: Arc::clone(&s.bots),
        shared: Arc::clone(&s),
    };
    thread::spawn(move || {
        let _count = count;
        // Declared before the lock, so dropped after it: a panic in
        // `Host::handle` still frees the seat (W5-16).
        let _seat = BotSeat {
            shared: &s,
            gi,
            seat,
        };
        let mut g = s.lock();
        if let Policy::Native(b) = &mut policy {
            native_loop(&s, g, gi, seat, b);
            return;
        }
        loop {
            if !g.has(gi) {
                return;
            }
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
                            if !handle(&mut g, gi, seat, &wire::answer(&a)) {
                                s.changed.notify_all();
                                return;
                            }
                        }
                    }
                    "over" => done = true,
                    _ => {}
                }
            }
            if done {
                g.leave(gi, seat);
                s.changed.notify_all();
                return;
            }
            s.changed.notify_all();
        }
    })
}

/// A native bot seat's loop: no wire line is read or written; each wakeup
/// the host steps the seat's `gx_policy` baseline over the session's own
/// store ([`Host::native_step`]). A panic in the policy closes the game,
/// as one in [`Host::handle`] does.
fn native_loop<P: Program>(
    s: &Arc<Shared<P>>,
    mut g: MutexGuard<'_, Host<P>>,
    gi: Key,
    seat: u8,
    b: &mut Baseline,
) {
    loop {
        let step = catch_unwind(AssertUnwindSafe(|| g.native_step(gi, seat, b)));
        match step {
            Ok(Native::Answered) => s.changed.notify_all(),
            Ok(Native::Wait) => g = s.wait(g),
            Ok(Native::Done) => {
                g.leave(gi, seat);
                s.changed.notify_all();
                return;
            }
            Err(e) => {
                let why = Closed::Panicked {
                    seat,
                    why: panic_why(&*e),
                };
                g.close(gi, why);
                s.changed.notify_all();
                return;
            }
        }
    }
}
