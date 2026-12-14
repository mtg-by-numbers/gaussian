//! SpellBench v2 NDJSON stdin/stdout protocol engine and catalog abstraction.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md) (`§4`).

use std::collections::BTreeSet;
use std::io::{self, BufRead, Write};

use gx_bench::real::{Missing, RealBook};
use gx_bench::real_cmdr::link;
use gx_policy::mode::PlayMode;
use gx_view::ce::part::Program;

use crate::json::Out;
use crate::spellbench::{Session, StepError};
use crate::table::DECK_MAX;
use crate::wire::{self, Value};

const MAX_EXPAND: usize = 1024;
const CAPS: &str = r#"{"modes":["spellbench_v2","rl_autopay","manual"],"max_players":2,"redacted":true,"opaque_handles":true,"deterministic":true}"#;
type Err = (&'static str, String);
type Res<T = ()> = Result<T, Err>;

/// Validation outcome for one card name in a [`CardCatalog`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CardStatus {
    Ok,
    Unknown,
    Unsupported(Vec<String>),
}

/// Compiled game program plus dense `1..=names.len()` card-id decks for two seats.
pub struct BuiltGame<P: Program> {
    pub prog: P,
    pub decks: [Vec<u16>; 2],
    pub names: Vec<String>,
}

/// Card lookup and per-game program builder for SpellBench v2 sessions.
pub trait CardCatalog {
    type Prog: Program;
    fn check_card(&self, name: &str) -> CardStatus;
    fn build_game(&self, decks: [&[String]; 2]) -> Result<BuiltGame<Self::Prog>, String>;
}

/// Real-card catalog backed by `gx_bench::real_cmdr::link::Pool`.
pub struct RealCatalog {
    pool: link::Pool,
}
impl RealCatalog {
    /// Loads the pinned oracle-grammar card pool (`GX_ORACLE_DIR` or `.cards/oracle-grammar/`).
    pub fn load() -> Result<Self, String> {
        link::Pool::load()
            .map(|pool| Self { pool })
            .map_err(|e| match e {
                Missing::Absent => {
                    "card release absent: set GX_ORACLE_DIR or .cards/oracle-grammar/".into()
                }
                Missing::Broken(m) => format!("card release broken: {m}"),
            })
    }
}
impl CardCatalog for RealCatalog {
    type Prog = RealBook;
    fn check_card(&self, name: &str) -> CardStatus {
        match self.pool.resolve(name).map(|oid| self.pool.reasons(oid)) {
            None => CardStatus::Unknown,
            Some(rs) if rs.is_empty() => CardStatus::Ok,
            Some(rs) => CardStatus::Unsupported(rs),
        }
    }
    fn build_game(&self, decks: [&[String]; 2]) -> Result<BuiltGame<RealBook>, String> {
        let lists = decks.map(|d| link::List {
            main: d.iter().map(|c| (c.clone(), 1)).collect(),
            commanders: Vec::new(),
        });
        let linked = link::link(&self.pool, &lists).map_err(|r| format_refused(&r))?;
        let mut it = linked.decks.into_iter();
        let (Some(d0), Some(d1)) = (it.next(), it.next()) else {
            return Err("missing decks".into());
        };
        Ok(BuiltGame {
            prog: linked.book,
            decks: [d0, d1],
            names: linked.names,
        })
    }
}

/// Line-oriented NDJSON server managing one active SpellBench v2 [`Session`].
pub struct Server<C: CardCatalog> {
    catalog: C,
    session: Option<Session<C::Prog>>,
    names: Vec<String>,
}
impl<C: CardCatalog> Server<C> {
    /// Creates a new protocol server over `catalog` with no active game session.
    pub fn new(catalog: C) -> Self {
        Self {
            catalog,
            session: None,
            names: Vec::new(),
        }
    }
    /// Active session, if `reset` has succeeded.
    pub fn session(&self) -> Option<&Session<C::Prog>> {
        self.session.as_ref()
    }
    /// Reads NDJSON requests line by line from `r`, writing one JSON line per request to `w`.
    pub fn serve_lines<R: BufRead, W: Write>(&mut self, mut r: R, mut w: W) -> io::Result<()> {
        let mut line = String::new();
        while r.read_line(&mut line)? != 0 {
            let t = line.trim();
            if !t.is_empty() {
                let mut out = Out::new();
                self.handle_line(t, &mut out);
                w.write_all(out.as_str().as_bytes())?;
                w.write_all(b"\n")?;
                w.flush()?;
            }
            line.clear();
        }
        Ok(())
    }
    /// Handles one NDJSON request line and writes one JSON response object to `out`.
    pub fn handle_line(&mut self, line: &str, out: &mut Out) {
        let val = match wire::read(line) {
            Ok(v) if v.obj().is_some() => v,
            Ok(_) => return write_err(out, None, "invalid_request", "request must be an object"),
            Err(e) => return write_err(out, None, "invalid_request", &e),
        };
        let id = val.get("id");
        let Some(cmd) = str_at(&val, "cmd").or_else(|| str_at(&val, "type")) else {
            return write_err(out, id, "invalid_request", "missing cmd field");
        };
        let res = match cmd {
            "hello" => cmd_hello(out, id),
            "validate_deck" => self.cmd_validate_deck(&val, out, id),
            "reset" => self.cmd_reset(&val, out, id),
            "step" => self.cmd_step(&val, out, id),
            "concede" => self.cmd_concede(&val, out, id),
            other => Err(("unknown_command", format!("unknown command: {other}"))),
        };
        if let Err((code, msg)) = res {
            write_err(out, id, code, &msg);
        }
    }
    fn cmd_validate_deck(&self, val: &Value, out: &mut Out, id: Option<&Value>) -> Res {
        let deck_v = val
            .get("deck")
            .or_else(|| val.get("cards"))
            .ok_or_else(|| bad("missing deck"))?;
        let min_c = match val.get("min_cards") {
            None | Some(Value::Null) => 1,
            Some(v) => v.uint().ok_or_else(|| bad("min_cards must be uint"))?,
        };
        let cards = parse_deck(deck_v)?;
        let (mut seen, mut unk, mut errs) = (BTreeSet::new(), Vec::new(), Vec::new());
        for name in cards.iter().filter(|n| seen.insert(n.as_str())) {
            match self.catalog.check_card(name) {
                CardStatus::Ok => {}
                CardStatus::Unknown => {
                    unk.push(name.clone());
                    errs.push(format!("unknown card: {name}"));
                }
                CardStatus::Unsupported(rs) => {
                    errs.push(format!("unsupported:{name}: {}", rs.join(",")))
                }
            }
        }
        let total = cards.len() as u64;
        if total < min_c {
            errs.push(format!("deck has {total} cards, minimum is {min_c}"));
        }
        if cards.len() > DECK_MAX {
            errs.push(format!("deck has {total} cards, maximum is {DECK_MAX}"));
        }
        out.obj().bool("ok", true);
        write_id(out, id);
        out.bool("valid", unk.is_empty() && errs.is_empty())
            .uint("total_cards", total);
        write_arr(out, "unknown", &unk);
        write_arr(out, "errors", &errs);
        out.end_obj();
        Ok(())
    }
    fn cmd_reset(&mut self, val: &Value, out: &mut Out, id: Option<&Value>) -> Res {
        let (v0, v1) = extract_decks(val)?;
        let (d0, d1) = (parse_deck(v0)?, parse_deck(v1)?);
        if d0.is_empty() || d1.is_empty() || d0.len() > DECK_MAX || d1.len() > DECK_MAX {
            return Err((
                "invalid_deck",
                format!("each deck must have 1..={DECK_MAX} cards"),
            ));
        }
        let (seed, mode) = (parse_seed(val)?, parse_mode(val)?);
        let built = self
            .catalog
            .build_game([&d0, &d1])
            .map_err(|e| ("invalid_deck", e))?;
        let [ids0, ids1] = built.decks;
        let sess = Session::new(built.prog, [&ids0, &ids1], seed, mode).map_err(step_err)?;
        (self.session, self.names) = (Some(sess), built.names);
        self.write_frame_ok(out, id)
    }
    fn cmd_step(&mut self, val: &Value, out: &mut Out, id: Option<&Value>) -> Res {
        let act = val
            .get("action")
            .or_else(|| val.get("action_id"))
            .and_then(Value::uint)
            .and_then(|u| usize::try_from(u).ok())
            .ok_or_else(|| bad("missing or invalid action"))?;
        let sess = self.session.as_mut().ok_or_else(no_sess)?;
        sess.step(act).map_err(step_err)?;
        self.write_frame_ok(out, id)
    }
    fn cmd_concede(&mut self, val: &Value, out: &mut Out, id: Option<&Value>) -> Res {
        let seat = parse_seat(val)?;
        let _ = self.session.as_mut().ok_or_else(no_sess)?.concede(seat);
        self.write_frame_ok(out, id)
    }
    fn write_frame_ok(&mut self, out: &mut Out, id: Option<&Value>) -> Res {
        let sess = self.session.as_mut().ok_or_else(no_sess)?;
        let names = &self.names;
        let mut frame = Out::new();
        let nm = |c: u16| {
            usize::from(c)
                .checked_sub(1)
                .and_then(|i| names.get(i))
                .map_or("unknown", String::as_str)
        };
        sess.write_frame_json(&mut frame, nm);
        out.obj().bool("ok", true);
        write_id(out, id);
        out.raw("frame", frame.as_str()).end_obj();
        Ok(())
    }
}

fn str_at<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::str)
}
fn bad(msg: impl Into<String>) -> Err {
    ("invalid_request", msg.into())
}
fn no_sess() -> Err {
    ("no_session", "no active session; call reset first".into())
}
fn step_err(err: StepError) -> Err {
    match err {
        StepError::InvalidAction(a) => ("invalid_action", format!("action {a} is out of range")),
        StepError::GameOver => ("game_over", "game is already over".into()),
        other => ("engine_error", format!("engine error: {other:?}")),
    }
}
fn cmd_hello(out: &mut Out, id: Option<&Value>) -> Res {
    out.obj().bool("ok", true);
    write_id(out, id);
    out.str("protocol", "spellbench/2")
        .uint("protocol_version", 2);
    out.str("engine", "gaussian")
        .raw("capabilities", CAPS)
        .end_obj();
    Ok(())
}
fn write_id(out: &mut Out, id: Option<&Value>) {
    match id {
        Some(Value::Str(s)) => _ = out.str("id", s),
        Some(Value::Int(i)) => _ = out.int("id", *i),
        Some(Value::Uint(u)) => _ = out.uint("id", *u),
        _ => {}
    }
}
fn write_arr(out: &mut Out, key: &str, items: &[String]) {
    out.arr_at(key);
    items.iter().for_each(|s| _ = out.item_str(s));
    out.end_arr();
}
fn write_err(out: &mut Out, id: Option<&Value>, code: &str, msg: &str) {
    out.obj().bool("ok", false);
    write_id(out, id);
    out.str("error", code).str("message", msg).end_obj();
}
fn extract_decks(val: &Value) -> Res<(&Value, &Value)> {
    if let Some(a) = val.get("decks").and_then(Value::arr) {
        if let (Some(d0), Some(d1)) = (a.first(), a.get(1))
            && a.len() == 2
        {
            return Ok((d0, d1));
        }
        return Err(bad("decks must be an array of length 2"));
    }
    val.get("deck0")
        .zip(val.get("deck1"))
        .or_else(|| val.get("p0").zip(val.get("p1")))
        .ok_or_else(|| bad("missing decks"))
}
fn parse_deck(v: &Value) -> Res<Vec<String>> {
    let mut cards = Vec::new();
    for item in v.arr().ok_or_else(|| bad("deck must be an array"))? {
        let (name, count) = if let Some(s) = item.str() {
            (s, 1u64)
        } else if item.obj().is_some() {
            let s = str_at(item, "name").ok_or_else(|| bad("deck entry missing name"))?;
            let n = match item.get("count") {
                None | Some(Value::Null) => 1u64,
                Some(c) => c.uint().ok_or_else(|| bad("deck count must be uint"))?,
            };
            (s, n)
        } else {
            return Err(bad("deck entry must be string or {name, count}"));
        };
        let n = usize::try_from(count).map_err(|_| bad("deck count too large"))?;
        if n == 0 || cards.len().saturating_add(n) > MAX_EXPAND {
            return Err(bad("deck entry count out of range"));
        }
        cards.extend(core::iter::repeat_n(name.to_owned(), n));
    }
    Ok(cards)
}
fn parse_seed(val: &Value) -> Res<u64> {
    match val.get("seed") {
        None | Some(Value::Null) => Ok(0),
        Some(v) => v
            .uint()
            .or_else(|| v.int().map(|i| i as u64))
            .ok_or_else(|| bad("bad seed")),
    }
}
fn parse_mode(val: &Value) -> Res<PlayMode> {
    match val.get("mode") {
        None | Some(Value::Null) => Ok(PlayMode::SPELLBENCH_V2),
        Some(v) => match v.str() {
            Some("spellbench_v2") => Ok(PlayMode::SPELLBENCH_V2),
            Some("rl_autopay") => Ok(PlayMode::RL_AUTOPAY),
            Some("manual") => Ok(PlayMode::MANUAL),
            _ => Err(bad("unknown mode")),
        },
    }
}
fn parse_seat(val: &Value) -> Res<u8> {
    match val.get("player").or_else(|| val.get("seat")) {
        Some(Value::Str(s)) if s == "p0" => Ok(0),
        Some(Value::Str(s)) if s == "p1" => Ok(1),
        Some(v) if v.uint() == Some(0) => Ok(0),
        Some(v) if v.uint() == Some(1) => Ok(1),
        _ => Err(bad("player must be p0, p1, 0, or 1")),
    }
}
fn format_refused(r: &link::Refused) -> String {
    let items: Vec<String> = if !r.cards.is_empty() {
        r.cards
            .iter()
            .map(|(c, rs)| format!("{c}: {}", rs.join(",")))
            .collect()
    } else {
        r.by_reason
            .iter()
            .map(|(k, n)| format!("{k}={n}"))
            .collect()
    };
    format!("deck refused ({})", items.join("; "))
}
