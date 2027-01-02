//! `gx-server::wire`: the version 2 message set, one JSON object per line
//! ([17](../../../docs/hld/17-wire-protocol.md)): encoders for the client's
//! messages and for the replay export, and a typed reading of the server's
//! `decision` message that bots and clients share.
//!
//! Reading uses `gx-front::json` (objects in written order, no hashing).
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

pub use gx_front::json::{Value, parse};

use crate::json::Out;
use crate::record::Entry;
use crate::session::{Answer, Setup, VERSION};

/// Parses one line into a JSON value, with the reason as text.
pub fn read(line: &str) -> Result<Value, String> {
    parse(line.as_bytes()).map_err(|e| format!("bad JSON at byte {}: expected {}", e.at, e.what))
}

/// A message's type, `"t"`.
pub fn kind(v: &Value) -> &str {
    v.get("t").and_then(Value::str).unwrap_or("")
}

/// Member `k` as an integer.
pub fn int(v: &Value, k: &str) -> Option<i64> {
    v.get(k).and_then(Value::int)
}

/// Member `k` as an unsigned integer, `0..=u64::MAX`.
pub fn uint(v: &Value, k: &str) -> Option<u64> {
    v.get(k).and_then(Value::uint)
}

/// The mana symbol of one `"pip"` index, in [`gx_prog::spell::Pips`] order
/// (`W, U, B, R, G, C`, `{S}`, generic): a convoke/improvise option's pip
/// (CR 702.51a, 702.126a), so a client's label says what the tap pays.
pub fn pip_text(pip: i64) -> String {
    let lane = |s: &str| format!("{{{s}}}");
    match usize::try_from(pip).ok() {
        Some(0) => lane("W"),
        Some(1) => lane("U"),
        Some(2) => lane("B"),
        Some(3) => lane("R"),
        Some(4) => lane("G"),
        Some(5) => lane("C"),
        Some(gx_prog::spell::GENERIC) => "{1}".to_string(),
        _ => format!("pip {pip}"),
    }
}

/// A seed as a record or `replay` line holds it: unsigned, or (older
/// writers cast the 64 bits to `i64`) a negative integer of the same bits.
fn seed(v: &Value, k: &str) -> Option<u64> {
    uint(v, k).or_else(|| int(v, k).map(|i| i as u64))
}

/// `hello`: a seat joins game `game` with its token.
pub fn hello(game: &str, seat: u8, token: &str) -> String {
    let mut o = Out::new();
    o.obj()
        .str("t", "hello")
        .int("v", VERSION)
        .str("game", game);
    o.int("seat", i64::from(seat)).str("token", token).end_obj();
    o.finish()
}

/// `answer`: option ids for the decision with `tag`.
pub fn answer(a: &Answer) -> String {
    let mut o = Out::new();
    o.obj()
        .str("t", "answer")
        .int("v", VERSION)
        .int("tag", i64::from(a.tag));
    o.ints("ids", a.ids.iter().map(|&i| i64::from(i))).end_obj();
    o.finish()
}

/// A message with only a type: `resync`, `export`, `bye`.
pub fn bare(t: &str) -> String {
    let mut o = Out::new();
    o.obj().str("t", t).int("v", VERSION).end_obj();
    o.finish()
}

/// `refused`: why an answer or request was not taken.
pub fn refused(tag: Option<u32>, reason: &str) -> String {
    let mut o = Out::new();
    o.obj().str("t", "refused").int("v", VERSION);
    if let Some(t) = tag {
        o.int("tag", i64::from(t));
    }
    o.str("reason", reason).end_obj();
    o.finish()
}

/// `welcome`: the seat is in.
pub fn welcome(game: &str, seat: u8, seats: usize) -> String {
    let mut o = Out::new();
    o.obj()
        .str("t", "welcome")
        .int("v", VERSION)
        .str("game", game);
    o.int("seat", i64::from(seat))
        .int("seats", seats as i64)
        .end_obj();
    o.finish()
}

/// Reads an `answer` message.
pub fn read_answer(v: &Value) -> Result<Answer, String> {
    let tag = int(v, "tag")
        .and_then(|t| u32::try_from(t).ok())
        .ok_or("answer: no tag")?;
    let ids = v
        .get("ids")
        .and_then(Value::arr)
        .ok_or("answer: no ids")?
        .iter()
        .map(|x| {
            x.int()
                .and_then(|i| u32::try_from(i).ok())
                .ok_or("answer: an id is not a u32")
        })
        .collect::<Result<Vec<u32>, _>>()?;
    Ok(Answer { tag, ids })
}

fn lists(o: &mut Out, k: &str, l: &[Vec<u16>]) {
    o.arr_at(k);
    for d in l {
        o.arr_at_item();
        for &c in d {
            o.item(i64::from(c));
        }
        o.end_arr();
    }
    o.end_arr();
}

/// The setup object, as the `replay` line and the game record write it.
pub fn write_setup(o: &mut Out, s: &Setup) {
    o.obj_at("setup");
    o.uint("seed", s.seed)
        .int("life", i64::from(s.life))
        .int("format", i64::from(s.format));
    if s.mask != 0 {
        o.uint("mask", s.mask);
    }
    o.bool("autopay", s.autopay);
    if s.start_choice {
        o.bool("start_choice", true);
    }
    lists(o, "decks", &s.decks);
    lists(o, "commanders", &s.commanders);
    if let Some(d) = &s.deal {
        o.obj_at("deal")
            .uint("seed", d.seed)
            .int("toss", i64::from(d.toss));
        lists(o, "libraries", &d.libraries);
        o.end_obj();
    }
    o.end_obj();
}

/// The `replay` line: setup plus answers and leaves (17, "Determinism";
/// 18, phase 1). Version [`crate::record::VERSION`]: an entry of
/// `answers` is an option id, or `{"leave":seat}` for a recorded leave.
pub fn replay_line(s: &Setup, entries: &[Entry]) -> String {
    let mut o = Out::new();
    o.obj().str("t", "replay").int("v", crate::record::VERSION);
    write_setup(&mut o, s);
    o.arr_at("answers");
    for e in entries {
        match *e {
            Entry::Answer(id) => {
                o.item(i64::from(id));
            }
            Entry::Leave(seat) => {
                o.obj().int("leave", i64::from(seat)).end_obj();
            }
        }
    }
    o.end_arr();
    o.end_obj();
    o.finish()
}

fn read_lists(v: Option<&Value>) -> Result<Vec<Vec<u16>>, String> {
    let Some(a) = v.and_then(Value::arr) else {
        return Ok(Vec::new());
    };
    a.iter()
        .map(|d| {
            d.arr()
                .ok_or("a deck is not an array")?
                .iter()
                .map(|c| {
                    c.int()
                        .and_then(|i| u16::try_from(i).ok())
                        .ok_or("a card id is not a u16")
                })
                .collect::<Result<Vec<u16>, _>>()
                .map_err(String::from)
        })
        .collect()
}

/// Reads the setup object of a `replay` line or a game record.
pub fn read_setup(s: &Value) -> Result<Setup, String> {
    Ok(Setup {
        decks: read_lists(s.get("decks"))?,
        commanders: read_lists(s.get("commanders"))?,
        life: int(s, "life")
            .and_then(|x| u32::try_from(x).ok())
            .ok_or("replay: life")?,
        format: int(s, "format")
            .and_then(|x| u8::try_from(x).ok())
            .ok_or("replay: format")?,
        seed: seed(s, "seed").ok_or("replay: seed")?,
        mask: match s.get("mask") {
            Some(_) => seed(s, "mask").ok_or("replay: mask")?,
            None => 0,
        },
        autopay: matches!(s.get("autopay"), Some(Value::Bool(true))),
        start_choice: matches!(s.get("start_choice"), Some(Value::Bool(true))),
        deal: match s.get("deal") {
            Some(d) => Some(crate::deal::Deal {
                seed: seed(d, "seed").ok_or("replay: deal seed")?,
                toss: int(d, "toss")
                    .and_then(|x| u8::try_from(x).ok())
                    .ok_or("replay: deal toss")?,
                libraries: read_lists(d.get("libraries"))?,
            }),
            None => None,
        },
    })
}

/// One entry of a `replay` line's `answers`: an id, or `{"leave":seat}`.
pub fn read_entry(x: &Value) -> Result<Entry, String> {
    if let Some(i) = x.int() {
        return u32::try_from(i)
            .map(Entry::Answer)
            .map_err(|_| "replay: an answer is not a u32".into());
    }
    int(x, "leave")
        .and_then(|s| u8::try_from(s).ok())
        .filter(|&s| usize::from(s) < crate::session::N)
        .map(Entry::Leave)
        .ok_or_else(|| "replay: an entry is neither an id nor a leave".into())
}

/// Reads a `replay` line back into its setup and entries. Version 1 lines
/// (answers only) are read too.
pub fn parse_replay(line: &str) -> Result<(Setup, Vec<Entry>), String> {
    let v = read(line)?;
    let ver = int(&v, "v");
    if kind(&v) != "replay" || !(ver == Some(1) || ver == Some(crate::record::VERSION)) {
        return Err("not a version 1 or 2 replay".into());
    }
    let setup = read_setup(v.get("setup").ok_or("replay: no setup")?)?;
    let entries = v
        .get("answers")
        .and_then(Value::arr)
        .ok_or("replay: no answers")?
        .iter()
        .map(read_entry)
        .collect::<Result<Vec<Entry>, _>>()?;
    Ok((setup, entries))
}

/// One option of a `decision`, as a bot or client reads it.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Opt {
    /// The stable option id.
    pub id: u32,
    /// The action name (`pass`, `play_land`, `cast`, `mana`, `choose`, ...).
    pub act: String,
    /// A `choose` option's operand.
    pub n: Option<i64>,
    /// The owner of the object a `choose` option names (a target, or a hand or permanent choice); absent when it names none.
    pub own: Option<i64>,
    /// The target seat, when the target is a seat.
    pub target_seat: Option<i64>,
    /// The source object's card id, when visible.
    pub card: Option<i64>,
}

/// A `decision` message, as a bot or client reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    /// Its tag, echoed in the answer.
    pub tag: u32,
    /// Whose decision.
    pub seat: u8,
    /// The kind name.
    pub kind: String,
    /// Whether several ids may be sent (a declaration).
    pub multi: bool,
    /// Objects on the stack.
    pub stack: i64,
    /// The active seat.
    pub active: i64,
    /// The step id (04's base step list).
    pub step: i64,
    /// The turn number.
    pub turn: i64,
    /// The options, in listed order.
    pub options: Vec<Opt>,
    /// The whole message.
    pub raw: Value,
}

fn opt(v: &Value) -> Opt {
    let target = v.get("target");
    Opt {
        id: int(v, "id")
            .and_then(|i| u32::try_from(i).ok())
            .unwrap_or(u32::MAX),
        act: v.get("act").and_then(Value::str).unwrap_or("").to_string(),
        n: int(v, "n"),
        own: int(v, "own"),
        target_seat: target.and_then(|t| int(t, "seat")),
        card: v.get("src").and_then(|s| int(s, "card")),
    }
}

/// Reads a `decision` message.
pub fn read_ask(v: &Value) -> Result<Ask, String> {
    if kind(v) != "decision" {
        return Err("not a decision".into());
    }
    let view = v.get("view").ok_or("decision: no view")?;
    let options = v
        .get("options")
        .and_then(Value::arr)
        .ok_or("decision: no options")?;
    Ok(Ask {
        tag: int(v, "tag")
            .and_then(|t| u32::try_from(t).ok())
            .ok_or("decision: no tag")?,
        seat: int(v, "seat")
            .and_then(|t| u8::try_from(t).ok())
            .ok_or("decision: no seat")?,
        kind: v.get("kind").and_then(Value::str).unwrap_or("").to_string(),
        multi: matches!(v.get("multi"), Some(Value::Bool(true))),
        stack: int(v, "stack").unwrap_or(0),
        active: int(view, "active").unwrap_or(-1),
        step: int(view, "step").unwrap_or(-1),
        turn: int(view, "turn").unwrap_or(0),
        options: options.iter().map(opt).collect(),
        raw: v.clone(),
    })
}
