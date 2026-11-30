//! `gx-web::http`: a small HTTP/1.1 server half: one request per
//! connection, read under fixed limits, answered and closed (an event
//! stream stays open).
//!
//! Limits (the server audit's list): a request or header line of at most
//! [`Limits::line`] bytes, at most [`Limits::headers`] headers, a body of at
//! most [`Limits::body`] bytes, a read timeout on the socket for each read,
//! at most [`Limits::reads`] reads for the whole request (so a request that
//! trickles in is closed after `reads` times the timeout at most: one bound
//! for the whole request, counted, with no clock read), and a cap on
//! connections being read or answered ([`Gate`]). A request over a limit is
//! answered 400, 408, 413 or 431 and closed; nothing reaches a session.
//! Event streams hold no place in the gate: `serve` admits them by the
//! seat's token under their own caps ([`Limits::streams`] and the ping
//! counts).
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md), "Adapter to the reference web client".

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

/// The most characters of a client's string an error text echoes.
pub const ECHO: usize = 80;

/// `s` cut to [`ECHO`] characters: the one cut for every error text that
/// repeats something the client sent.
pub fn cut(s: &str) -> String {
    s.chars().take(ECHO).collect()
}

/// The caps a request is read under.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Bytes in the request line or one header line.
    pub line: usize,
    /// Header lines.
    pub headers: usize,
    /// Body bytes.
    pub body: usize,
    /// The socket read timeout for each read while the request arrives
    /// (and the write timeout of every response).
    pub head_timeout: Duration,
    /// Socket reads one request may take, head and body together.
    pub reads: usize,
    /// Connections being read or answered at once (event streams apart).
    pub connections: usize,
    /// Event streams open at once per seat token; a new one closes the
    /// seat's oldest.
    pub streams: usize,
    /// How long an idle stream waits before a keep-alive comment.
    pub ping: Duration,
    /// Keep-alive comments in a row, with no frame between, after which a
    /// stream is closed (the client opens a new one).
    pub idle_pings: u32,
    /// Keep-alive comments a stream may wait for its subscribe before it is
    /// closed.
    pub unfocused_pings: u32,
    /// Names besides addresses that a state-changing request's `Host` may
    /// carry (the operator's `--host`), set once at start and read by
    /// every request without a copy.
    pub hosts: &'static [String],
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            line: 8 * 1024,
            headers: 64,
            body: 64 * 1024,
            head_timeout: Duration::from_secs(5),
            reads: 16,
            connections: 64,
            streams: 4,
            ping: Duration::from_secs(15),
            idle_pings: 240,
            unfocused_pings: 4,
            hosts: &[],
        }
    }
}

/// One request.
#[derive(Clone, Debug, Default)]
pub struct Request {
    /// `GET`, `POST`, ...
    pub method: String,
    /// The path, without the query.
    pub path: String,
    /// The query string, without `?`.
    pub query: String,
    /// The `Authorization: Bearer` token, if any.
    pub bearer: Option<String>,
    /// The `Host` header, if any.
    pub host: Option<String>,
    /// The `Origin` header, if any.
    pub origin: Option<String>,
    /// The `Content-Type` header, if any.
    pub content_type: Option<String>,
    /// The body.
    pub body: Vec<u8>,
    /// The names the operator allowed for `Host` ([`Limits::hosts`]).
    pub hosts: &'static [String],
}

impl Request {
    /// Query parameter `k`, percent-decoded.
    pub fn param(&self, k: &str) -> Option<String> {
        self.query.split('&').find_map(|kv| {
            let (a, b) = kv.split_once('=').unwrap_or((kv, ""));
            (a == k).then(|| decode(b))
        })
    }
}

/// The name or address in a `Host` header value, without its port.
fn host_name(host: &str) -> &str {
    match host.strip_prefix('[') {
        Some(rest) => rest.split(']').next().unwrap_or(""),
        None => host.rsplit_once(':').map_or(host, |(h, _)| h),
    }
}

/// Whether `a` is a loopback or private-network address: IPv4 10/8,
/// 172.16/12, 192.168/16, 169.254/16 and 127/8; IPv6 `::1`, unique-local
/// (fc00::/7) and link-local (fe80::/10). An address literal cannot be a
/// name another site controls, so DNS rebinding cannot reach through it.
fn private_address(a: std::net::IpAddr) -> bool {
    match a {
        std::net::IpAddr::V4(v) => v.is_loopback() || v.is_private() || v.is_link_local(),
        std::net::IpAddr::V6(v) => {
            let top = v.segments()[0];
            v.is_loopback() || top & 0xfe00 == 0xfc00 || top & 0xffc0 == 0xfe80
        }
    }
}

impl Request {
    /// Whether `host` is one this service answers to.
    fn host_allowed(&self, host: &str) -> bool {
        let name = host_name(host);
        name.eq_ignore_ascii_case("localhost")
            || name.parse::<std::net::IpAddr>().is_ok_and(private_address)
            || self.hosts.iter().any(|h| h.eq_ignore_ascii_case(name))
    }

    /// Checks a state-changing request (`POST`, `DELETE` on the lobby's
    /// routes, which take no token): the `Host` is `localhost`, a loopback
    /// or private-network address, or a name the operator listed, an
    /// `Origin` if sent has the request's own host, and the body is
    /// declared JSON (a page on another site cannot send that without a
    /// preflight the server never answers). `Err` is the 403's code and
    /// text.
    pub fn same_origin(&self) -> Result<(), (&'static str, &'static str)> {
        let host = self.host.as_deref().unwrap_or("");
        if !self.host_allowed(host) {
            return Err((
                "bad_host",
                "this service answers on loopback, private-network addresses and the names given with --host",
            ));
        }
        if let Some(o) = &self.origin {
            let own = o.split_once("://").map(|(_, a)| a.trim_end_matches('/'));
            if !own.is_some_and(|a| a.eq_ignore_ascii_case(host)) {
                return Err(("bad_origin", "a request from another origin is refused"));
            }
        }
        let json = self.content_type.as_deref().is_some_and(|c| {
            c.split(';')
                .next()
                .is_some_and(|m| m.trim().eq_ignore_ascii_case("application/json"))
        });
        if !json {
            return Err(("bad_content_type", "send the body as application/json"));
        }
        Ok(())
    }
}

/// Why a request was not read: the status to answer with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bad(pub u16);

/// Percent-decoding (`+` is a space).
pub fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while let Some(&c) = b.get(i) {
        let hex = |j: usize| {
            b.get(j)
                .and_then(|&h| char::from(h).to_digit(16))
                .map(|d| d as u8)
        };
        match (c, hex(i + 1), hex(i + 2)) {
            (b'%', Some(h), Some(l)) => {
                out.push(h * 16 + l);
                i += 3;
            }
            (b'+', _, _) => {
                out.push(b' ');
                i += 1;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Reads one line of at most `max` bytes, without its line end.
fn line(r: &mut impl BufRead, max: usize) -> Result<String, Bad> {
    let mut buf = Vec::new();
    let n = r
        .take(max as u64 + 1)
        .read_until(b'\n', &mut buf)
        .map_err(|_| Bad(408))?;
    if n == 0 {
        return Err(Bad(400));
    }
    if buf.last() != Some(&b'\n') {
        return Err(Bad(431));
    }
    while matches!(buf.last(), Some(b'\n' | b'\r')) {
        buf.pop();
    }
    String::from_utf8(buf).map_err(|_| Bad(400))
}

/// A socket read side that refuses past a count of reads: the whole
/// request's bound with no clock (each read waits at most the socket's
/// read timeout).
struct Counted<'a> {
    s: &'a TcpStream,
    left: usize,
    gate: &'a Gate,
}

impl Read for Counted<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.gate.reads.fetch_add(1, Ordering::AcqRel);
        self.left = self
            .left
            .checked_sub(1)
            .ok_or(std::io::ErrorKind::TimedOut)?;
        let mut s = self.s;
        s.read(buf)
    }
}

/// Reads one request from `s` under `lim`.
pub fn read(s: &TcpStream, lim: &Limits, gate: &Gate) -> Result<Request, Bad> {
    let _ = s.set_read_timeout(Some(lim.head_timeout));
    let mut r = BufReader::new(Counted {
        s,
        left: lim.reads,
        gate,
    });
    let first = line(&mut r, lim.line)?;
    let mut parts = first.split(' ');
    let (Some(method), Some(target), Some(ver)) = (parts.next(), parts.next(), parts.next()) else {
        return Err(Bad(400));
    };
    if !ver.starts_with("HTTP/1.") {
        return Err(Bad(400));
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut req = Request {
        method: method.into(),
        path: path.into(),
        query: query.into(),
        hosts: lim.hosts,
        ..Request::default()
    };
    let mut length = 0usize;
    for n in 0.. {
        let h = line(&mut r, lim.line)?;
        if h.is_empty() {
            break;
        }
        if n >= lim.headers {
            return Err(Bad(431));
        }
        let Some((k, v)) = h.split_once(':') else {
            return Err(Bad(400));
        };
        let v = v.trim();
        if k.eq_ignore_ascii_case("content-length") {
            length = v.parse().map_err(|_| Bad(400))?;
        } else if k.eq_ignore_ascii_case("authorization") {
            req.bearer = v.strip_prefix("Bearer ").map(str::to_owned);
        } else if k.eq_ignore_ascii_case("host") {
            req.host = Some(v.to_owned());
        } else if k.eq_ignore_ascii_case("origin") {
            req.origin = Some(v.to_owned());
        } else if k.eq_ignore_ascii_case("content-type") {
            req.content_type = Some(v.to_owned());
        } else if k.eq_ignore_ascii_case("transfer-encoding") {
            return Err(Bad(400));
        }
    }
    if length > lim.body {
        return Err(Bad(413));
    }
    req.body = vec![0; length];
    r.read_exact(&mut req.body).map_err(|e| match e.kind() {
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => Bad(408),
        _ => Bad(400),
    })?;
    Ok(req)
}

/// The reason phrase of a status.
pub fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        413 => "Content Too Large",
        431 => "Request Header Fields Too Large",
        503 => "Service Unavailable",
        _ => "Status",
    }
}

/// Writes a whole response and closes the connection's write half.
pub fn respond(s: &mut TcpStream, status: u16, kind: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        reason(status),
        body.len()
    );
    let _ = s.write_all(head.as_bytes());
    let _ = s.write_all(body);
    let _ = s.flush();
    let _ = s.shutdown(std::net::Shutdown::Write);
}

/// A JSON response.
pub fn json(s: &mut TcpStream, status: u16, body: &str) {
    respond(s, status, "application/json", body.as_bytes());
}

/// The reference protocol's error body (`ErrorBody`: `code`, `message`).
pub fn error(s: &mut TcpStream, status: u16, code: &str, message: &str) {
    let mut w = crate::out::W::new();
    w.obj().str("code", code).str("message", message).end_obj();
    json(s, status, &w.finish());
}

/// The open-connection count, and its cap.
#[derive(Debug)]
pub struct Gate {
    open: AtomicUsize,
    /// Socket reads begun by requests, refused ones too: a test's way to
    /// wait until the server has taken what was sent.
    reads: AtomicUsize,
    cap: usize,
}

/// One admitted connection; dropping it frees the place.
#[derive(Debug)]
pub struct Pass(Arc<Gate>);

impl Gate {
    /// A gate admitting `cap` connections at once.
    pub fn new(cap: usize) -> Arc<Self> {
        Arc::new(Self {
            open: AtomicUsize::new(0),
            reads: AtomicUsize::new(0),
            cap,
        })
    }

    /// A place, or `None` when `cap` connections are open.
    pub fn admit(self: &Arc<Self>) -> Option<Pass> {
        let n = self.open.fetch_add(1, Ordering::AcqRel);
        if n >= self.cap {
            self.open.fetch_sub(1, Ordering::AcqRel);
            return None;
        }
        Some(Pass(Arc::clone(self)))
    }

    /// Connections open now.
    pub fn open(&self) -> usize {
        self.open.load(Ordering::Acquire)
    }

    /// Socket reads begun so far by requests being read.
    pub fn reads(&self) -> usize {
        self.reads.load(Ordering::Acquire)
    }
}

impl Drop for Pass {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, Ordering::AcqRel);
    }
}
