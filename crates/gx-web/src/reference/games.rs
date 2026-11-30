//! `gx-web::reference::games`: `POST /api/games` (start a table) and
//! `POST /api/decks/check` (report on a pasted list) in the reference
//! client's shapes.
//!
//! A game here is always four-seat Commander, one person and three bots
//! (CR 903: never fewer seats). The request may name a deck from
//! `GET /api/decks` (`human_deck`) or carry the person's pasted list
//! (`decks: [{"seat": 0, "text": ...}]`); with neither, a playable deck is
//! drawn. The bots play the store's first playable built-in decks other
//! than the person's. Everything else the reference request can ask for
//! is refused by name when it differs from what this server does.
//!
//! Design: [docs/hld/21-web-client.md](../../../../docs/hld/21-web-client.md), "Reference client routes".

use std::net::TcpStream;

use gx_front::json::{self, Value};
use gx_view::ce::part::Program;

use super::text;
use crate::http::{self, Request};
use crate::lobby::{BOTS, Lobby};
use crate::out::W;
use crate::pool::List;
use crate::serve::Shared;
use crate::table::Refused;

/// Seats at every table here (CR 903).
pub const SEATS: i64 = 4;
/// The mulligan allowance every table here has (the table's `mulligans`).
pub const MULLIGANS: i64 = 1;

/// The request, checked to be one this server can answer, or the refusal.
fn checked(req: &Request) -> Result<Value, Refused> {
    req.same_origin().map_err(|(c, m)| (403, c, m.to_owned()))?;
    json::parse(&req.body).map_err(|_| (400, "bad_request", "the request is not JSON".into()))
}

fn bad(m: &str) -> Refused {
    (400, "bad_request", m.to_owned())
}

/// Refuses what the request asks for that this server does not offer.
fn offered(v: &Value, policy: &str) -> Result<(), Refused> {
    let s = |k: &str| v.get(k).and_then(Value::str).unwrap_or("");
    let i = |k: &str| v.get(k).and_then(Value::int);
    if s("format") != "commander" {
        return Err(bad(
            "this server plays Commander only: send \"format\": \"commander\"",
        ));
    }
    if i("seats") != Some(SEATS) {
        return Err(bad(
            "a Commander table here is four seats: send \"seats\": 4",
        ));
    }
    if i("humans").is_some_and(|h| h != 1) {
        return Err(bad("one person per table: the other three seats are bots"));
    }
    if !s("bot_deck").is_empty() {
        return Err(bad("the bots' decks are dealt by the server"));
    }
    if !s("bot_policy").is_empty() && s("bot_policy") != policy {
        return Err(bad(&format!("this server's bots play {policy:?} only")));
    }
    if !matches!(s("paired_bot"), "" | "off") {
        return Err(bad("this server offers no paired bot"));
    }
    if i("mulligans").is_some_and(|m| m != MULLIGANS) {
        return Err(bad(
            "every table here allows one mulligan; it is not chosen per game",
        ));
    }
    Ok(())
}

/// The pasted text of seat 0's entry in `decks`, if any.
fn pasted(v: &Value) -> Result<Option<String>, Refused> {
    let Some(d) = v.get("decks").and_then(Value::arr) else {
        return Ok(None);
    };
    let [e] = d else {
        return Err(bad("send at most one deck, for seat 0"));
    };
    if e.get("seat").and_then(Value::int) != Some(0) || e.get("deck").is_some() {
        return Err(bad("send seat 0's deck as \"text\""));
    }
    if matches!(e.get("substitute"), Some(Value::Bool(true))) {
        return Err(bad("this server does not substitute cards"));
    }
    let t = e.get("text").and_then(Value::str).unwrap_or("").trim();
    Ok((!t.is_empty()).then(|| t.to_owned()))
}

/// Writes a refusal; a refused list carries its report (`deck_refused`).
fn refuse(s: &mut TcpStream, (st, c, m): Refused, report: Option<String>) {
    let Some(r) = report else {
        return http::error(s, st, c, &m);
    };
    let mut w = W::new();
    w.obj()
        .str("code", "deck_refused")
        .str("message", &m)
        .raw("deck", &r);
    w.end_obj();
    http::json(s, 400, &w.finish());
}

/// `POST /api/decks/check`: `{"format", "text", "substitute"}`; answers
/// the `DeckReport`. Nothing is saved.
pub fn check<P: Program>(s: &mut TcpStream, sh: &Shared<P>, req: &Request) {
    let out = checked(req).and_then(|v| {
        if v.get("deck").is_some() {
            return Err(bad("send the list as \"text\""));
        }
        if !matches!(
            v.get("format").and_then(Value::str),
            None | Some("commander")
        ) {
            return Err(bad("this server checks Commander decks only"));
        }
        if matches!(v.get("substitute"), Some(Value::Bool(true))) {
            return Err(bad("this server does not substitute cards"));
        }
        let t = v.get("text").and_then(Value::str).unwrap_or("").trim();
        if t.is_empty() {
            return Err(bad("send the list as \"text\""));
        }
        let l = sh
            .lobby()
            .ok_or((404, "not_found", "this server has no lobby".to_owned()))?;
        let r = text::read(&l, t).map_err(|e| bad(&e))?;
        let c = text::check(&l, &r);
        Ok(text::report(&l, &r, c.as_ref()))
    });
    match out {
        Ok(b) => http::json(s, 200, &b),
        Err(e) => refuse(s, e, None),
    }
}

/// A draw in `0..n` from the system's random source.
fn draw(n: usize) -> Result<usize, Refused> {
    let h = gx_server::table::random_hex().map_err(|e| (500, "random", e))?;
    let x = u64::from_str_radix(h.get(..12).unwrap_or("0"), 16).unwrap_or(0);
    Ok(usize::try_from(x).unwrap_or(0) % n.max(1))
}

/// The person's list and the id it is known by in the store (`""` for a
/// pasted list), or the refusal with the report on a refused paste.
fn person(l: &Lobby, v: &Value) -> Result<(List, String), (Refused, Option<String>)> {
    let st = l.store.as_ref().ok_or((
        (503, "no_cards", "the card release is absent".to_owned()),
        None,
    ))?;
    if let Some(t) = pasted(v).map_err(|e| (e, None))? {
        let r = text::read(l, &t).map_err(|e| (bad(&e), None))?;
        let c = text::check(l, &r);
        if !text::playable(&r, c.as_ref()) {
            let m = "this deck cannot be played here: see the report".to_owned();
            return Err((
                (400, "deck_refused", m),
                Some(text::report(l, &r, c.as_ref())),
            ));
        }
        return Ok((r.list, String::new()));
    }
    let want = v.get("human_deck").and_then(Value::str).unwrap_or("");
    let d = if want.is_empty() {
        let ok: Vec<_> = st.all().iter().filter(|d| d.check.playable()).collect();
        ok.get(draw(ok.len()).map_err(|e| (e, None))?).copied()
    } else {
        st.get(want)
    };
    let Some(d) = d else {
        return Err((
            (
                400,
                "unknown_deck",
                format!("no deck {:?}", crate::http::cut(want)),
            ),
            None,
        ));
    };
    match super::refusal(l, d) {
        Some(why) => Err(((400, "unplayable", why), None)),
        None => Ok((d.list.clone(), d.id.clone())),
    }
}

/// The four lists of a new table: the person's, then the bots'; and the
/// store id of the person's deck (`""` for a pasted list).
fn lists<P: Program>(
    sh: &Shared<P>,
    v: &Value,
) -> Result<(Vec<List>, String), (Refused, Option<String>)> {
    let policy = sh.lock().table().config().policy.clone();
    offered(v, &policy).map_err(|e| (e, None))?;
    let l = sh.lobby().ok_or((
        (503, "no_lobby", "this server starts no tables".to_owned()),
        None,
    ))?;
    let (mine, id) = person(&l, v)?;
    let mut out = vec![mine];
    if let Some(st) = &l.store {
        let bots = st.opponents(&id, usize::from(BOTS));
        out.extend(bots.iter().map(|d| d.list.clone()));
    }
    if out.len() < 4 {
        let m = "fewer than three bot decks are playable".to_owned();
        return Err(((503, "no_cards", m), None));
    }
    Ok((out, id))
}

/// `POST /api/games`: a new four-seat Commander table; answers the
/// reference `CreateGame` (the seed is kept back until the game is over).
pub fn create<P: Program>(s: &mut TcpStream, sh: &Shared<P>, req: &Request) {
    let v = match checked(req) {
        Ok(v) => v,
        Err(e) => return refuse(s, e, None),
    };
    let started = lists(sh, &v).and_then(|(l, deck)| {
        let t = sh.start(&l).map_err(|e| (e, None))?;
        // The deck was used now: the store gives it up last.
        let now = sh.lock().clock();
        if let Some(st) = sh.lobby().as_mut().and_then(|l| l.store.as_mut()) {
            st.touch(&deck, now);
        }
        Ok(t)
    });
    match started {
        Ok((_, id, token)) => {
            let join = format!("/t/{id}?seat=0&token={token}");
            let mut w = W::new();
            w.obj().str("table", &id).int("match", 1).int("seat", 0);
            w.str("token", &token).str("join", &join);
            w.end_obj();
            http::json(s, 200, &w.finish());
        }
        Err((e, report)) => refuse(s, e, report),
    }
}
