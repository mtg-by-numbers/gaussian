//! The server's limits (17, "Failure modes"; audit W5-4, W5-13, W5-16):
//! one connection cannot make the server hold an unbounded line, a thread
//! for ever, more than the connection cap, or an unbounded queue of lines;
//! a seat that leaves keeps no lines; the default seed is not a constant.

gx_alloc::install!();

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use gx_server::host::Host;
use gx_server::net::{self, Limits, Shared};
use gx_server::session::{N, Session};
use gx_server::wire;

fn listen<P: gx_view::ce::part::Program + Send + 'static>(
    host: Host<P>,
    limits: Limits,
) -> (SocketAddr, Arc<Shared<P>>) {
    let shared = Shared::new(host);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let addr = listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
    let s = Arc::clone(&shared);
    std::thread::spawn(move || net::serve_with(listener, s, limits));
    (addr, shared)
}

fn small() -> Limits {
    Limits {
        line: 256,
        hello: Duration::from_millis(300),
        connections: 2,
        waiting: 8,
        write: Duration::from_secs(2),
    }
}

/// Reads until the server closes the connection; `None` when it is still
/// open after five seconds.
fn closed_by_server(s: &mut TcpStream) -> Option<String> {
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let mut got = Vec::new();
    let mut b = [0u8; 4096];
    loop {
        match s.read(&mut b) {
            Ok(0) => return Some(String::from_utf8_lossy(&got).into_owned()),
            Ok(n) => got.extend_from_slice(b.get(..n).unwrap_or_default()),
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => {
                return Some(String::from_utf8_lossy(&got).into_owned());
            }
            Err(_) => return None,
        }
    }
}

type NoGame = gx_view::ce::part::NoProgram;

/// A line longer than the limit before `hello` is refused and closed,
/// not buffered without bound.
#[test]
fn an_overlong_line_before_hello_is_refused() {
    let (addr, _) = listen(Host::<NoGame>::default(), small());
    let mut c = TcpStream::connect(addr).unwrap_or_else(|e| panic!("{e}"));
    let _ = c.write_all(&[b'x'; 4096]);
    let got = closed_by_server(&mut c).unwrap_or_else(|| panic!("the server held the line"));
    assert!(got.contains("line too long"), "{got}");
}

/// A connection that never says `hello` is closed after the hello timeout.
#[test]
fn a_silent_connection_is_closed() {
    let (addr, _) = listen(Host::<NoGame>::default(), small());
    let mut c = TcpStream::connect(addr).unwrap_or_else(|e| panic!("{e}"));
    let got = closed_by_server(&mut c).unwrap_or_else(|| panic!("a silent connection stayed open"));
    assert!(got.contains("no hello"), "{got}");
}

/// Past the connection cap a connection is refused at once.
#[test]
fn connections_past_the_cap_are_refused() {
    let mut limits = small();
    limits.hello = Duration::from_secs(30);
    let (addr, _) = listen(Host::<NoGame>::default(), limits);
    let _a = TcpStream::connect(addr).unwrap_or_else(|e| panic!("{e}"));
    let _b = TcpStream::connect(addr).unwrap_or_else(|e| panic!("{e}"));
    // Connections are counted in accept order: no wait needed.
    let mut c = TcpStream::connect(addr).unwrap_or_else(|e| panic!("{e}"));
    let got = closed_by_server(&mut c).unwrap_or_else(|| panic!("a third connection was held"));
    assert!(got.contains("server full"), "{got}");
}

/// The default seed is drawn per game, not a constant (W5-13).
#[test]
fn the_default_seed_is_drawn() {
    let a = gx_server::real::fresh_seed().unwrap_or_else(|e| panic!("{e}"));
    let b = gx_server::real::fresh_seed().unwrap_or_else(|e| panic!("{e}"));
    assert_ne!(a, b);
}

/// The host once seat `seat` of game 0 has left (every leave notifies).
fn left<P: gx_view::ce::part::Program>(
    shared: &Shared<P>,
    seat: usize,
) -> std::sync::MutexGuard<'_, Host<P>> {
    let mut h = shared.lock();
    while h.games[&0].joined[seat] {
        h = shared.wait(h);
    }
    h
}

fn hosted(limits: Limits) -> Option<(SocketAddr, Arc<Shared<gx_bench::real::RealBook>>)> {
    let (book, names, setup) = gx_server::real::bench_game(gx_server::real::SEED, false)
        .unwrap_or_else(|e| panic!("{e}"))?;
    let session = Session::new(book, names, setup).unwrap_or_else(|e| panic!("{e}"));
    let mut host = Host::default();
    host.add(
        "g1",
        session,
        core::array::from_fn(|i| format!("token-{i}")),
    );
    Some(listen(host, limits))
}

/// Whether seat `seat` of game 0 is joined.
fn is_joined<P: gx_view::ce::part::Program>(shared: &Shared<P>, seat: usize) -> bool {
    shared.lock().games.get(&0).is_some_and(|g| g.joined[seat])
}

/// The time now, for a test deadline: a socket loop's bound is real time.
#[allow(clippy::disallowed_methods, reason = "a test deadline is real time")]
fn now() -> std::time::Instant {
    std::time::Instant::now()
}

/// A seat that sends `resync` and never reads is dropped once its waiting
/// lines pass the limit, and the lines are freed with it. The write timeout is
/// pushed far past the test deadline so only the waiting limit can drop the
/// seat; the client sends until the seat leaves (bounded by real time rather
/// than a write count, since loopback buffers can absorb many short writes
/// while the server is busy).
#[test]
fn a_seat_that_never_reads_is_dropped() {
    let mut limits = small();
    limits.line = 16 * 1024;
    limits.write = Duration::from_secs(3600);
    let Some((addr, shared)) = hosted(limits) else {
        println!("limits: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let mut c = TcpStream::connect(addr).unwrap_or_else(|e| panic!("{e}"));
    c.set_write_timeout(Some(Duration::from_millis(200)))
        .unwrap_or_else(|e| panic!("{e}"));
    let _ = writeln!(c, "{}", wire::hello("g1", 1, "token-1"));
    {
        let mut h = shared.lock();
        while !h.games.get(&0).is_some_and(|g| g.joined[1]) {
            h = shared.wait(h);
        }
    }
    let resync = format!("{}\n", wire::bare("resync"));
    let deadline = now() + Duration::from_secs(20);
    let mut sent = 0usize;
    while is_joined(&shared, 1) {
        assert!(
            now() < deadline,
            "the seat was not dropped within 20 s after {sent} resyncs"
        );
        match c.write_all(resync.as_bytes()) {
            Ok(()) => sent += 1,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(_) => break,
        }
    }
    assert!(sent > 0, "no resync was sent");
    println!("limits: the seat was dropped after {sent} resyncs");
    let h = left(&shared, 1);
    assert_eq!(h.waiting(0, 1), 0, "lines kept for a dropped seat");
    drop(h);
    let _ = closed_by_server(&mut c).unwrap_or_else(|| panic!("the connection stayed open"));
}

/// A seat that leaves keeps no lines, and can join again (resynced).
#[test]
fn leaving_frees_the_seats_lines() {
    let Some((addr, shared)) = hosted(small()) else {
        println!("limits: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let mut c = TcpStream::connect(addr).unwrap_or_else(|e| panic!("{e}"));
    let _ = writeln!(c, "{}", wire::hello("g1", 2, "token-2"));
    let mut r = BufReader::new(c.try_clone().unwrap_or_else(|e| panic!("{e}")));
    let mut first = String::new();
    let _ = r.read_line(&mut first);
    assert!(first.contains("welcome"), "{first}");
    drop(r);
    drop(c);
    {
        let mut h = left(&shared, 2);
        assert!(!h.games[&0].joined[2]);
        h.handle(0, 2, &wire::bare("resync"));
        h.leave(0, 2);
        assert_eq!(h.waiting(0, 2), 0);
    }
    let mut again = TcpStream::connect(addr).unwrap_or_else(|e| panic!("{e}"));
    let _ = writeln!(again, "{}", wire::hello("g1", 2, "token-2"));
    let mut r = BufReader::new(again);
    let mut line = String::new();
    let _ = r.read_line(&mut line);
    assert!(line.contains("welcome"), "{line}");
    let _ = N;
}
