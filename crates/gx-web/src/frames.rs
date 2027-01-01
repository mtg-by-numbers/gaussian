//! `gx-web::frames`: the reference protocol's stream frames and lobby
//! records, written from a [`Table`].
//!
//! A frame is `{"v":1,"t":..,"id":..,"table":..,"match":1,"seq":..,"body":..}`
//! sent as one Server-Sent Event whose event name is `t`. The table keeps
//! its `event`, `decision` and `match_end` frames in order; `hello`,
//! `match_start` and `snapshot` are written per connection.
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md), "Adapter to the reference web client".

use gx_front::json::Value;
use gx_server::view;
use gx_view::ce::part::Program;

use crate::ask::Pending;
use crate::board::{Names, Obj};
use crate::out::W;
use crate::table::Table;

/// The one match a table plays.
pub const MATCH: i64 = 1;

/// A whole frame as one Server-Sent Event, its `id` the frame index + 1.
pub fn sse(t: &str, id: usize, table: &str, seq: i64, body: &str) -> String {
    let mut w = W::new();
    w.obj();
    w.int("v", 1).str("t", t).int("id", id as i64);
    if !table.is_empty() {
        w.str("table", table).int("match", MATCH);
    }
    w.int("seq", seq).raw("body", body);
    w.end_obj();
    format!("event: {t}\nid: {id}\ndata: {}\n\n", w.finish())
}

fn next<P: Program>(t: &Table<P>, kind: &str, seq: i64, body: &str) -> String {
    sse(kind, t.frame_count() + 1, &t.config().id, seq, body)
}

/// The frame of the newest event.
pub fn event<P: Program>(t: &Table<P>) -> String {
    let body = t.events_since(t.head());
    let body = body
        .strip_prefix('[')
        .and_then(|b| b.strip_suffix(']'))
        .unwrap_or("{}");
    next(t, "event", t.head(), body)
}

/// The `decision` frame (`DecisionBody`) when a decision is posed to the
/// human seat.
pub fn decision<P: Program>(t: &Table<P>) -> Option<String> {
    let d = gx_front::json::parse(t.pending()?.as_bytes()).ok()?;
    let mut w = W::new();
    w.obj();
    w.int("player", d.get("player").and_then(Value::int).unwrap_or(0));
    w.str("kind", d.get("kind").and_then(Value::str).unwrap_or(""));
    w.str("prompt", d.get("prompt").and_then(Value::str).unwrap_or(""));
    w.end_obj();
    Some(next(t, "decision", t.head(), &w.finish()))
}

/// The `match_end` frame (`MatchEnd`).
pub fn match_end<P: Program>(t: &Table<P>) -> String {
    let winners = t.winners();
    let result = match (t.halted(), winners.count_ones()) {
        (Some(_), _) => "aborted",
        (None, 0) => "draw",
        _ => "win",
    };
    let mut w = W::new();
    w.obj();
    w.str("result", result);
    let winner = (winners.count_ones() == 1).then(|| i64::from(winners.trailing_zeros()));
    w.opt("winner", winner);
    w.str("head", &t.head().to_string());
    // Beyond `MatchEnd`: every winner, each losing seat's cause (17,
    // "Commander at the table"), and the seed, revealed only now.
    w.ints(
        "winners",
        (0..8).filter(|s| winners & (1 << s) != 0).map(i64::from),
    );
    w.arr_at("losses");
    for (s, c) in t.end().lost.iter().enumerate() {
        if let Some(c) = c {
            w.obj();
            w.int("seat", s as i64).str("cause", c.name());
            w.end_obj();
        }
    }
    w.end_arr();
    w.int("seed", public_seed(t));
    w.end_obj();
    next(t, "match_end", t.head(), &w.finish())
}

/// The last frame of a table freed before its game ended: a `match_end`
/// that is `aborted`, with the `reason` (`inactivity`) and a readable
/// `message`.
pub fn closed<P: Program>(t: &Table<P>, why: &str) -> String {
    let mut w = W::new();
    w.obj();
    w.str("result", "aborted").opt("winner", None);
    w.str("head", &t.head().to_string());
    w.str("reason", why);
    w.str("message", &format!("this table was closed for {why}"));
    w.end_obj();
    next(t, "match_end", t.head(), &w.finish())
}

/// The `EventBody` of the `decision_ask` event that asks `p`.
pub fn ask_body(seq: i64, p: &Pending) -> String {
    let mut w = W::new();
    w.obj().obj_at("event");
    w.int("seq", seq)
        .str("kind", "decision_ask")
        .int("player", i64::from(p.seat));
    w.str("text", &p.prompt);
    w.end_obj();
    w.str("line", &format!("You are asked: {}", p.prompt));
    w.end_obj();
    w.finish()
}

/// The reference kind of a session event kind; `None` for kinds the
/// transcript leaves out (priority passes, pool bookkeeping, chance draws).
fn ref_kind(k: &str) -> Option<&'static str> {
    Some(match k {
        "move" => "zone_change",
        "draw" => "draw",
        "turn" => "turn",
        "step" => "step",
        "cast" => "cast",
        "ability" => "ability",
        "resolve" => "resolve",
        "tap" => "tap",
        "untap" => "untap",
        "damage" => "damage",
        "gain_life" => "life_gain",
        "lose_life" => "life_loss",
        "attack" => "attack",
        "block" => "block",
        "seat_leaves" => "player_lost",
        "game_over" => "game_over",
        "shuffle" => "shuffle",
        "add_counters" => "counter_add",
        "remove_counters" => "counter_remove",
        "attach" => "attach",
        "control" => "control_change",
        "reveal" => "reveal",
        "chose" => "chosen",
        _ => return None,
    })
}

fn who<P: Program>(t: &Table<P>, s: i64) -> String {
    usize::try_from(s)
        .ok()
        .and_then(|i| t.seat_names().get(i))
        .cloned()
        .unwrap_or_else(|| "the game".into())
}

fn what(n: &Names<'_>, o: Option<&Obj>) -> String {
    match o.map(|o| n.name(o.card)) {
        Some(x) if !x.is_empty() => x.to_owned(),
        _ => "a card".into(),
    }
}

/// The transcript line of an event.
fn line<P: Program>(t: &Table<P>, k: &str, e: &Value, o: Option<&Obj>, seat: i64) -> String {
    let n = t.lookup();
    let int = |key: &str| e.get(key).and_then(Value::int).unwrap_or(0);
    let s = who(t, seat);
    let x = what(&n, o);
    let to = e
        .get("to")
        .and_then(|z| z.get("z"))
        .and_then(Value::str)
        .unwrap_or("");
    match k {
        "move" => format!("{x} moves to {to}"),
        "draw" => format!("{s} draws a card"),
        "turn" => format!("Turn {}: {s}", t.turn().max(1)),
        "step" => format!("Step: {}", crate::board::step_phase(int("n")).0),
        "cast" => format!("{s} casts {x}"),
        "ability" => format!("An ability of {x} goes on the stack"),
        "resolve" => format!("{x} resolves"),
        "tap" | "untap" => format!("{x}: {k}"),
        "damage" => format!("{x} is dealt {} damage", int("n")),
        "chose" => format!("{s} chose {}", int("n")),
        "gain_life" => format!("{s} gains {} life", int("n")),
        "lose_life" => format!("{s} loses {} life", int("n")),
        "attack" => format!("{x} attacks"),
        "block" => format!("{x} blocks"),
        "seat_leaves" | "game_over" => format!("Seats leave: {}", int("seats")),
        _ => format!("{s}: {k}"),
    }
}

/// A session event as a reference `EventBody`, numbered `head + 1`.
pub fn event_body<P: Program>(t: &Table<P>, e: &Value, o: Option<&Obj>) -> Option<String> {
    let k = e.get("k").and_then(Value::str).unwrap_or("");
    let kind = ref_kind(k)?;
    let to = e.get("to").and_then(|z| z.get("z")).and_then(Value::str);
    if k == "move" && to == Some("library") {
        return None;
    }
    let seat = e
        .get("seat")
        .and_then(Value::int)
        .or(o.map(|o| i64::from(o.ctl)))
        .unwrap_or(-1);
    let mut w = W::new();
    w.obj().obj_at("event");
    w.int("seq", t.head() + 1)
        .str("kind", kind)
        .int("player", seat);
    if let Some(o) = o {
        w.int("obj", t.lookup().id(o.slot));
    }
    if let Some(z) = to {
        w.str("to", z);
    }
    if let Some(n) = e.get("n").and_then(Value::int) {
        w.int("amount", n);
    }
    w.end_obj();
    w.str("line", &line(t, k, e, o, seat));
    w.end_obj();
    Some(w.finish())
}

/// The reference `SeatInfo` list: no seat of a watching table is a person.
pub fn seat_infos<P: Program>(t: &Table<P>) -> String {
    let mut w = W::new();
    w.arr();
    for (s, name) in t.seat_names().iter().enumerate() {
        w.obj();
        w.str("name", name)
            .str(
                "deck",
                if t.commander() {
                    "commander deck"
                } else {
                    "bench deck"
                },
            )
            .str("colour", "");
        w.bool(
            "human",
            !t.config().watches() && s == usize::from(t.config().human),
        );
        w.end_obj();
    }
    w.end_arr();
    w.finish()
}

/// The viewpoint's reference name when it is no seat: `public` ([`view::PUBLIC`]),
/// `omniscient` ([`view::ALL`]), else `seat` (a person's table).
fn spectator<P: Program>(t: &Table<P>) -> &'static str {
    match t.config().human {
        view::PUBLIC => "public",
        view::ALL => "omniscient",
        _ => "seat",
    }
}

/// The reference `TableInfo`.
pub fn table_info<P: Program>(t: &Table<P>) -> String {
    let c = t.config();
    let mut w = W::new();
    w.obj();
    w.str("id", &c.id).str("name", "gaussian four-seat table");
    w.int("seats", 4).str("spectator", spectator(t));
    w.str("state", if t.over() { "idle" } else { "live" });
    w.int("match", MATCH).bool("perpetual", false);
    let format = if t.commander() {
        "commander"
    } else {
        "constructed"
    };
    w.str("format", format).str("bot_policy", &c.policy);
    w.arr_at("seat_names");
    for n in t.seat_names() {
        w.item_str(n);
    }
    w.end_arr();
    w.int("mulligans", 1).bool("auto_mana", c.autopay);
    w.str("engine", "gaussian");
    w.end_obj();
    w.finish()
}

/// The reference `MatchInfo` list (one match).
pub fn match_infos<P: Program>(t: &Table<P>) -> String {
    let c = t.config();
    let winners = t.winners();
    let mut w = W::new();
    w.arr().obj();
    w.str("table", &c.id)
        .int("match", MATCH)
        .int("seed", public_seed(t));
    w.raw("seats", &seat_infos(t));
    w.str("state", if t.over() { "finished" } else { "live" });
    let winner = (winners.count_ones() == 1).then(|| i64::from(winners.trailing_zeros()));
    w.opt("winner", winner);
    w.int("events", t.head()).int("turns", t.turn());
    w.str("bot_policy", &c.policy);
    w.end_obj().end_arr();
    w.finish()
}

/// The seed as the client may see it: 0 while the game runs, since the
/// seed orders every library (17, "Export": the setup is sent only after the
/// game is over).
fn public_seed<P: Program>(t: &Table<P>) -> i64 {
    if t.over() { t.config().seed as i64 } else { 0 }
}

/// The `hello` frame for stream session `session`.
pub fn hello<P: Program>(t: &Table<P>, session: &str) -> String {
    let mut w = W::new();
    w.obj().str("session", session).arr_at("tables");
    w.item_raw(&table_info(t));
    w.end_arr().end_obj();
    sse("hello", 0, "", 0, &w.finish())
}

/// `match_start` then `snapshot`: what a newly focused stream is sent.
pub fn primer<P: Program>(t: &Table<P>) -> String {
    let c = t.config();
    let seats = seat_infos(t);
    let mut w = W::new();
    w.obj().raw("seats", &seats).int("seed", public_seed(t));
    w.str("spectator", spectator(t))
        .str("bot_policy", &c.policy)
        .end_obj();
    let start = sse("match_start", 0, &c.id, 0, &w.finish());
    let mut s = W::new();
    s.obj().raw("view", &t.view());
    s.ints("turn_starts", t.turn_starts().iter().copied());
    s.int("head", t.head()).raw("seats", &seats).end_obj();
    let snap = sse("snapshot", 0, &c.id, t.head(), &s.finish());
    start + &snap
}
