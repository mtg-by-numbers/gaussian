//! `gx-web::reference`: the reference web client's lobby routes, answered
//! in the shapes that client reads, over what the server already holds:
//! the deck store and card data of [`crate::lobby::Lobby`], the lobby
//! tables of [`crate::serve::Shared`], and the release's rules text.
//!
//! | Route | What |
//! |---|---|
//! | `GET /api/capabilities` | `Capabilities`, plus `offer`: the formats, seat counts and mulligan allowance this server plays, and that a pod takes the person's deck |
//! | `GET /api/decks` | `DeckInfo[]`: every deck, `format` `"commander"` (`"constructed"` for one with no commander), `refused` naming why one is not offered, plus the lobby's own summary fields |
//! | `GET /api/bot-policies` | `BotPolicyList`: the one policy this server runs for bot seats |
//! | `GET /api/stats/decks` | `DeckTally`: empty; this server plays no bot-only games to count |
//! | `GET /api/cards/named?exact=` | `OracleCard`: a card's public facts by exact name; 404 for an unknown name |
//! | `POST /api/decks/check` | `DeckReport` on a pasted list ([`games::check`]) |
//! | `POST /api/games` | a four-seat Commander table: `CreateGame` ([`games::create`]) |
//! | `POST /api/feedback` | 404: this server collects no feedback |
//! | `POST /api/tables/<id>/matches/1/intent` | when it answers the decision's `concede` option: the seat concedes ([`concede`]) |
//!
//! Never trusting the client: every list is read, bounded, resolved and
//! checked here; a request for what the server does not offer (another
//! format, seat count, bot policy, paired bot or mulligan allowance) is
//! refused by name, never silently replaced. The tokenless `POST`s need a
//! `Host` that is `localhost`, a loopback or private-network address or a
//! name given with `--host`, a same-host `Origin` if sent, and a JSON body
//! ([`Request::same_origin`]).
//!
//! Design: [docs/hld/21-web-client.md](../../../../docs/hld/21-web-client.md), "Reference client routes".

pub mod concede;
pub mod games;
pub mod text;

use std::net::TcpStream;

use gx_view::ce::part::Program;

use crate::decks::{Deck, Source, Store};
use crate::http::{self, Request};
use crate::lobby::Lobby;
use crate::out::W;
use crate::pool;
use crate::serve::Shared;

/// Answers `parts` (the path under `/api/`) when it is one of this
/// module's routes; `false` leaves the request to the other routes.
pub fn route<P: Program>(s: &mut TcpStream, sh: &Shared<P>, req: &Request, parts: &[&str]) -> bool {
    match (req.method.as_str(), parts) {
        ("POST", ["tables", t, "matches", "1", "intent"]) if concede::asked(sh, t, req) => {
            concede::answer(s, sh, req, t);
        }
        ("GET", ["capabilities"]) => capabilities(s, sh),
        ("GET", ["decks"]) => decks(s, sh),
        ("GET", ["bot-policies"]) => policies(s, sh),
        ("GET", ["stats", "decks"]) => http::json(
            s,
            200,
            r#"{"decks":[],"min_games":0,"matches_counted":0,"pilots":[],"seats":[]}"#,
        ),
        ("GET", ["cards", "named"]) => named(s, sh, req),
        ("POST", ["decks", "check"]) => games::check(s, sh, req),
        ("POST", ["games"]) => games::create(s, sh, req),
        ("POST", ["feedback"]) => http::error(
            s,
            404,
            "not_found",
            "this server collects no feedback; report problems where you got it",
        ),
        _ => return false,
    }
    true
}

/// `GET /api/capabilities`: no draft events, this engine, manual mana when
/// the tables pay by hand (`--no-autopay`), no paired bots, and `offer`,
/// which the client's lobby panel reads to show only what is played here.
fn capabilities<P: Program>(s: &mut TcpStream, sh: &Shared<P>) {
    let manual = !sh.lock().table().config().autopay;
    let mut w = W::new();
    w.obj().bool("events", false).str("engine", "gaussian");
    w.bool("manual_mana", manual)
        .arr_at("paired_bots")
        .end_arr();
    w.obj_at("offer")
        .arr_at("formats")
        .item_str("commander")
        .end_arr();
    w.ints("seats", [games::SEATS])
        .int("mulligans", games::MULLIGANS);
    w.bool("pod_decks", true).end_obj().end_obj();
    http::json(s, 200, &w.finish());
}

/// A card's name: the card data's, else the engine pool's, else its id.
pub fn name_of(l: &Lobby, id: &str) -> String {
    l.db.as_ref()
        .and_then(|d| d.card(id))
        .map(|c| c.name.clone())
        .or_else(|| l.pool.and_then(|p| p.card(id)).map(|c| c.name.clone()))
        .unwrap_or_else(|| id.to_owned())
}

/// A card's colour identity as a subset of `WUBRG`, in that order.
pub fn identity_of(l: &Lobby, id: &str) -> String {
    if let Some(c) = l.db.as_ref().and_then(|d| d.card(id)) {
        return c.identity.replace(',', "");
    }
    let bits = l
        .pool
        .and_then(|p| p.card(id))
        .map_or(0, |c| gx_compile::layout::identity_of(&[&c.card]));
    "WUBRG"
        .chars()
        .enumerate()
        .filter(|(i, _)| bits & (1 << i) != 0)
        .map(|(_, c)| c)
        .collect()
}

/// Why deck `d` is not offered, in words; `None` when it is playable.
pub fn refusal(l: &Lobby, d: &Deck) -> Option<String> {
    if d.check.playable() {
        return None;
    }
    let u = &d.check.unsupported;
    if u.is_empty() {
        let why = d.check.illegal.as_deref().unwrap_or("not a legal deck");
        return Some(format!("not a legal Commander deck: {why}"));
    }
    let shown: Vec<String> = u.iter().take(3).map(|(id, _, _)| name_of(l, id)).collect();
    Some(format!(
        "{} cards the engine cannot play yet: {}",
        d.check.unsupported_cards(),
        shown.join(", ")
    ))
}

/// One deck as the reference `DeckInfo`, with the lobby's summary fields.
fn deck_info(w: &mut W, l: &Lobby, d: &Deck) {
    w.obj();
    let cmdr = d.list.commanders.first();
    // A deck without a commander (the bench's 20-life decks) is not offered
    // as a Commander deck.
    let format = if cmdr.is_some() {
        "commander"
    } else {
        "constructed"
    };
    w.str("id", &d.id)
        .str("name", &d.name)
        .str("format", format);
    if let Some(c) = cmdr {
        w.str("commander", &name_of(l, c));
        w.str("identity", &identity_of(l, c));
    }
    if let Some(r) = refusal(l, d) {
        w.str("refused", &r);
    }
    let source = match d.source {
        Source::BuiltIn => "built-in",
        Source::Saved => "saved",
    };
    w.str("source", source).int("cards", d.list.len() as i64);
    w.bool("playable", d.check.playable());
    w.int("unsupported", i64::from(d.check.unsupported_cards()));
    if let Some(p) = &d.check.illegal {
        w.str("problem", p);
    }
    w.end_obj();
}

fn decks<P: Program>(s: &mut TcpStream, sh: &Shared<P>) {
    let mut w = W::new();
    w.arr();
    if let Some(l) = sh.lobby() {
        for d in l.store.as_ref().map_or(&[][..], Store::all) {
            deck_info(&mut w, &l, d);
        }
    }
    w.end_arr();
    http::json(s, 200, &w.finish());
}

/// The bot policy every bot seat of every table here plays (`--bots`):
/// the only one offered, so it is the default.
fn policies<P: Program>(s: &mut TcpStream, sh: &Shared<P>) {
    let policy = sh.lock().table().config().policy.clone();
    let mut w = W::new();
    w.obj().str("default", &policy).arr_at("policies").obj();
    w.str("name", &policy).str("label", &policy);
    w.str(
        "description",
        "The policy this server runs for every bot seat; it is set when the server starts.",
    );
    w.str("tier", "production").bool("search", false);
    w.arr_at("formats").item_str("commander").end_arr();
    w.end_obj().end_arr().end_obj();
    http::json(s, 200, &w.finish());
}

/// `GET /api/cards/named?exact=`: the reference `OracleCard` (name, mana
/// cost, type line, rules text) of a card the card data or the engine's
/// pool names exactly; 404 for any other name (the client keeps it as a
/// known miss).
fn named<P: Program>(s: &mut TcpStream, sh: &Shared<P>, req: &Request) {
    let name = req.param("exact").unwrap_or_default();
    let Some(l) = sh.lobby() else {
        return http::error(s, 404, "not_found", "no card data on this server");
    };
    let id =
        l.db.as_ref()
            .and_then(|d| d.oracle_of(&name))
            .or_else(|| l.pool.and_then(|p| p.oracle_of(&name)))
            .map(str::to_owned);
    let Some(id) = id else {
        return http::error(s, 404, "unknown_card", "no card of that name");
    };
    let mut w = W::new();
    w.obj().str("name", &name_of(&l, &id));
    if let Some(c) = l.db.as_ref().and_then(|d| d.card(&id)) {
        w.str("mana_cost", &c.mana_cost)
            .str("type_line", &c.type_line);
    }
    if let Some(t) = pool::rules_text().get(&id) {
        w.str("oracle_text", t);
    }
    w.end_obj();
    http::json(s, 200, &w.finish());
}
