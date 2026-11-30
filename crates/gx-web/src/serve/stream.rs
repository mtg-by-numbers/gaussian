//! `gx-web::serve::stream`: the event stream and the focus of its
//! sessions (`POST /api/subscribe`, `/api/unsubscribe`), split from
//! [`super`] for size. Its rules are in that module's header.

use std::io::Write;
use std::net::TcpStream;

use gx_front::json::Value;
use gx_view::ce::part::Program;

use super::{Shared, Sub, body};
use crate::frames;
use crate::http::{self, Pass, Request};
use crate::table::Table;

/// `POST /api/subscribe` and `/api/unsubscribe`: the focus of one stream.
/// The random session id (given only in the stream's `hello`, which took
/// the seat's token) is the credential: no token is sent. An unknown
/// session, or a table other than the session's own, is 404 `no_session`,
/// without saying which. The overview's table `*` is answered 200 and
/// changes nothing, as before. A stream's first subscribe counts as use of
/// its table.
pub(super) fn subscribe<P: Program>(s: &mut TcpStream, sh: &Shared<P>, req: &Request, on: bool) {
    let v = body(req).unwrap_or(Value::Null);
    let session = v.get("session").and_then(Value::str).unwrap_or("");
    let table = v.get("table").and_then(Value::str).unwrap_or("");
    let mut hub = sh.lock();
    let now = hub.clock;
    let found = hub.by_sub(session).is_some_and(|slot| {
        if table == "*" {
            return true;
        }
        if slot.table.config().id != table {
            return false;
        }
        if let Some(sub) = slot.subs.get_mut(session) {
            if on && !sub.ever {
                slot.seen = now;
            }
            sub.ever |= on;
            sub.focused = on;
        }
        true
    });
    drop(hub);
    sh.changed.notify_all();
    if found {
        http::json(s, 200, "{}");
    } else {
        http::error(s, 404, "no_session", "no such stream session");
    }
}

/// The event stream: `hello`, then once subscribed `match_start`,
/// `snapshot` and every frame after. Only for the seat's token (W6-3): any
/// other request is answered 401 and closed before it holds anything. The
/// gate's place is given back, and the stream counted under the token's own
/// cap instead: past [`Limits::streams`] the oldest stream is closed, so a
/// reloading page never locks its seat out.
pub(super) fn stream<P: Program>(s: &mut TcpStream, sh: &Shared<P>, req: &Request, pass: Pass) {
    let token = req.param("token").or_else(|| req.bearer.clone());
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: keep-alive\r\n\r\n";
    // The session id is 128 random bits: it cannot be guessed.
    let id = match gx_server::table::random_hex() {
        Ok(h) => h,
        Err(e) => return http::error(s, 500, "random", &e),
    };
    let hello = {
        let mut hub = sh.lock();
        let n = hub.next;
        let Some(slot) = hub.by_token(token.as_deref()) else {
            drop(hub);
            return http::error(s, 401, "unauthorized", "this seat's token is required");
        };
        while slot.subs.len() >= sh.limits.streams.max(1) {
            let Some(oldest) = slot
                .subs
                .iter()
                .min_by_key(|(_, s)| s.n)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            slot.subs.remove(&oldest);
        }
        slot.subs.insert(
            id.clone(),
            Sub {
                n,
                ..Sub::default()
            },
        );
        let hello = frames::hello(&slot.table, &id);
        hub.next += 1;
        hello
    };
    drop(pass);
    sh.changed.notify_all();
    let ok = s
        .write_all(head.as_bytes())
        .and_then(|()| s.write_all(hello.as_bytes()));
    if ok.and_then(|()| s.flush()).is_ok() {
        follow(s, sh, &id);
    }
    let mut hub = sh.lock();
    hub.farewell.remove(&id);
    if let Some(slot) = hub.by_sub(&id) {
        slot.subs.remove(&id);
    }
}

/// What one wait of a stream gave.
enum Next {
    /// Frames to write.
    Frames(String),
    /// A keep-alive comment.
    Ping,
    /// The last frame of a stream whose table was freed: written, then the
    /// stream is closed.
    Last(String),
    /// The stream is closed: a newer one took its place, or it waited too
    /// long.
    Close,
}

fn follow<P: Program>(s: &mut TcpStream, sh: &Shared<P>, id: &str) {
    let mut cursor: Option<usize> = None;
    let mut idle = 0u32;
    let mut epoch = sh.lock().by_sub(id).map_or(0, |s| s.epoch);
    loop {
        let next = {
            let mut hub = sh.lock();
            loop {
                let Some(slot) = hub.by_sub(id) else {
                    break hub.farewell.remove(id).map_or(Next::Close, Next::Last);
                };
                if slot.epoch != epoch {
                    epoch = slot.epoch;
                    cursor = None;
                }
                let Some(sub) = slot.subs.get(id).copied() else {
                    break Next::Close;
                };
                let out = pending_frames(&slot.table, sub, &mut cursor);
                if !out.is_empty() {
                    break Next::Frames(out);
                }
                let bound = if sub.focused {
                    sh.limits.idle_pings
                } else {
                    sh.limits.unfocused_pings
                };
                if idle >= bound {
                    break Next::Close;
                }
                let (h, w) = sh
                    .changed
                    .wait_timeout(hub, sh.limits.ping)
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                hub = h;
                if w.timed_out() {
                    break Next::Ping;
                }
            }
        };
        let out = match next {
            Next::Close => return,
            Next::Last(f) => {
                let _ = s.write_all(f.as_bytes()).and_then(|()| s.flush());
                return;
            }
            Next::Ping => {
                idle += 1;
                ": ping\n\n".to_owned()
            }
            Next::Frames(f) => {
                idle = 0;
                f
            }
        };
        if s.write_all(out.as_bytes())
            .and_then(|()| s.flush())
            .is_err()
        {
            return;
        }
    }
}

/// What stream `sub` is owed: the primer once, then frames past `cursor`.
fn pending_frames<P: Program>(t: &Table<P>, sub: Sub, cursor: &mut Option<usize>) -> String {
    if !sub.focused {
        return String::new();
    }
    match cursor {
        None => {
            *cursor = Some(t.frame_count());
            frames::primer(t)
        }
        Some(c) => {
            let out: String = t.frames_from(*c).concat();
            *c = t.frame_count();
            out
        }
    }
}
