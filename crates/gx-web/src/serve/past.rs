//! `gx-web::serve::past`: `view?seq=N` for a past event (#646): the inputs
//! are copied under the hub's lock, the rebuild runs with it let go, one at
//! a time per server.
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md), "Adapter to the reference web client".

use std::net::TcpStream;

use super::Shared;
use crate::http::{self, Request};
use crate::table::{Past, Refused, Table};
use gx_view::ce::part::Program;

pub(super) fn seq_param(raw: &str) -> Result<i64, Refused> {
    raw.parse::<i64>()
        .map_err(|_| (400, "bad_request", "seq is not a number".to_owned()))
}

/// The refusal of a `seq` that names no event: below the first or past the
/// head.
pub(super) fn not_found_seq(n: i64, head: i64) -> Refused {
    (
        409,
        "unsupported",
        format!("seq {n} names no event: the events run from 1 to the current position ({head})"),
    )
}

/// For `view?seq=N` naming a past event, what its rebuild needs (copied
/// under the hub's lock); `None` when the request is no such view.
pub(super) fn seq<P: Program>(
    sh: &Shared<P>,
    t: &Table<P>,
    what: &str,
    req: &Request,
) -> Option<Result<Past<P>, Refused>> {
    let raw = req.param("seq").filter(|_| what == "view")?;
    let n = match seq_param(&raw) {
        Ok(n) => n,
        Err(e) => return Some(Err(e)),
    };
    if t.at_head(n) {
        return None;
    }
    let Some(make) = sh.past.get() else {
        return Some(Err((
            409,
            "unsupported",
            format!(
                "seq {n} is not the current position ({}): this server keeps no history",
                t.head()
            ),
        )));
    };
    Some(make(t, n).ok_or_else(|| not_found_seq(n, t.head())))
}

/// Answers a past view, rebuilt with the hub's lock let go, one rebuild at
/// a time: a second request waits its turn.
pub(super) fn view<P: Program>(s: &mut TcpStream, sh: &Shared<P>, past: Past<P>) {
    let _one = sh
        .rebuild
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match past.view() {
        Ok(b) => http::json(s, 200, &b),
        Err((st, c, m)) => http::error(s, st, c, &m),
    }
}
