//! The first line is read under one total deadline, `Limits::hello`
//! (audit 615): a client sending a byte at a time cannot hold a connection,
//! and one sending its whole line at once is served. Real time is the thing
//! under test here, so the bounds are generous.

gx_alloc::install!();

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gx_server::host::Host;
use gx_server::net::{self, Limits, Shared};

type NoGame = gx_view::ce::part::NoProgram;

fn listen(hello: Duration) -> SocketAddr {
    let shared = Shared::new(Host::<NoGame>::default());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let addr = listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
    let limits = Limits {
        hello,
        ..Limits::DEFAULT
    };
    let s = Arc::clone(&shared);
    std::thread::spawn(move || net::serve_with(listener, s, limits));
    addr
}

fn read_all(s: &mut TcpStream) -> String {
    let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
    let mut got = Vec::new();
    let mut b = [0u8; 1024];
    while let Ok(n) = s.read(&mut b) {
        if n == 0 {
            break;
        }
        got.extend_from_slice(b.get(..n).unwrap_or_default());
    }
    String::from_utf8_lossy(&got).into_owned()
}

/// One byte every 300 ms under a 1 s `hello` is closed near 1 s, not held
/// for as long as the bytes keep coming.
#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "the deadline under test is real time"
)]
fn a_byte_at_a_time_is_closed_at_the_deadline() {
    let addr = listen(Duration::from_secs(1));
    let mut c = TcpStream::connect(addr).unwrap_or_else(|e| panic!("{e}"));
    let start = Instant::now();
    let mut sent = 0;
    while start.elapsed() < Duration::from_secs(6) {
        if c.write_all(b"x").is_err() {
            break;
        }
        sent += 1;
        std::thread::sleep(Duration::from_millis(300));
        // The server's refusal arrives once the deadline passes.
        let _ = c.set_nonblocking(true);
        let mut b = [0u8; 1];
        let closed = matches!(c.read(&mut b), Ok(0) | Ok(1));
        let _ = c.set_nonblocking(false);
        if closed {
            break;
        }
    }
    let took = start.elapsed();
    assert!(took < Duration::from_secs(2), "held for {took:?}");
    assert!(sent >= 2, "the client sent {sent} bytes before the close");
    let rest = read_all(&mut c);
    assert!(rest.is_empty() || rest.contains("no hello"), "{rest}");
}

/// A whole line sent at once is read and answered.
#[test]
fn a_whole_line_at_once_is_served() {
    let addr = listen(Duration::from_secs(1));
    let mut c = TcpStream::connect(addr).unwrap_or_else(|e| panic!("{e}"));
    c.write_all(b"{\"t\":\"nonsense\"}\n")
        .unwrap_or_else(|e| panic!("{e}"));
    let got = read_all(&mut c);
    assert!(got.contains("refused"), "{got}");
    assert!(!got.contains("no hello"), "{got}");
}
