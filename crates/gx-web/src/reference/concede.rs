//! `gx-web::reference::concede`: the reference client concedes by
//! answering the pending decision's `concede` option (its quiet concede
//! control arms it, then confirms). Every single-choice decision the
//! human seat is asked carries that option, at the index after the
//! engine's own ([`crate::ask`]); it has no session id, so its answer is
//! taken here: the seat's bearer token, the pending decision's `seq`, and
//! exactly that index, then the session's own concession (CR 104.3a,
//! `Table::concede`) and the bots play on to the end.
//!
//! Design: [docs/hld/21-web-client.md](../../../../docs/hld/21-web-client.md), "Reference client routes".

use std::net::TcpStream;

use gx_front::json::{self, Value};
use gx_view::ce::part::Program;

use crate::http::{self, Request};
use crate::serve::{self, Shared};

/// The pending decision's `seq` and its `concede` option's index.
fn option(pending: &str) -> Option<(i64, i64)> {
    let d = json::parse(pending.as_bytes()).ok()?;
    let seq = d.get("seq").and_then(Value::int)?;
    let o = d
        .get("options")
        .and_then(Value::arr)?
        .iter()
        .find(|o| o.get("kind").and_then(Value::str) == Some("concede"))?;
    Some((seq, o.get("index").and_then(Value::int)?))
}

/// Whether `req` answers table `t`'s pending decision with its `concede`
/// option (any other intent goes to the table's own route).
pub fn asked<P: Program>(sh: &Shared<P>, t: &str, req: &Request) -> bool {
    let Ok(v) = json::parse(&req.body) else {
        return false;
    };
    let choices = v.get("choices").and_then(Value::arr).unwrap_or_default();
    let [c] = choices else {
        return false;
    };
    let mut hub = sh.lock();
    let Some(slot) = hub.by_id(t) else {
        return false;
    };
    let Some((seq, index)) = slot.table.pending().and_then(option) else {
        return false;
    };
    c.int() == Some(index) && v.get("seq").and_then(Value::int) == Some(seq)
}

/// Concedes table `t`'s human seat for a request [`asked`] accepted: 401
/// without the seat's bearer token, the table's refusal if it has one.
pub fn answer<P: Program>(s: &mut TcpStream, sh: &Shared<P>, req: &Request, t: &str) {
    let mut hub = sh.lock();
    let Some(slot) = hub.by_id(t) else {
        drop(hub);
        return http::error(
            s,
            404,
            "gone",
            "no such table: it ended or the server restarted",
        );
    };
    if !slot.table.token_ok(req.bearer.as_deref()) {
        drop(hub);
        return http::error(s, 401, "unauthorized", "this seat's token is required");
    }
    let out = slot.table.concede();
    drop(hub);
    if out.is_ok() {
        serve::bots(sh, t);
    }
    match out {
        Ok(()) => http::json(s, 200, "{}"),
        Err((st, c, m)) => http::error(s, st, c, &m),
    }
}
