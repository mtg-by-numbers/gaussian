//! `gx-client::term`: the terminal client: a seat's board in 100 columns,
//! its options numbered, a number read back as the answer (17).
//!
//! The client keeps only what the server sent: the card definitions it was
//! given, the last decision and the last few events. It validates nothing
//! itself beyond reading a number; the server checks every answer.
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use gx_server::session::Answer;
use gx_server::wire::{self, Value};

/// Columns the board fits.
pub const COLUMNS: usize = 100;
/// Events kept for the board's log.
const LOG: usize = 8;

/// One card definition, as sent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Def {
    /// The card's name.
    pub name: String,
    /// Type bits (02-signature order).
    pub types: i64,
    /// Power and toughness.
    pub pt: (i64, i64),
    /// The mana cost, pip-vector order (W, U, B, R, G, C, snow, generic).
    pub cost: Vec<i64>,
}

/// What the client knows.
#[derive(Default, Debug)]
pub struct Client {
    /// This seat.
    pub seat: u8,
    /// Card definitions by id.
    pub defs: BTreeMap<i64, Def>,
    /// The newest event lines, oldest first.
    pub log: Vec<String>,
    /// The decision waiting for an answer.
    pub ask: Option<Value>,
}

/// The creature type bit (02-signature order).
const CREATURE: i64 = 1 << 3;

/// A cost as pips: `{2}{G}{G}`.
pub fn cost_text(c: &[i64]) -> String {
    let mut s = String::new();
    if let Some(&g) = c.get(7).filter(|&&g| g > 0) {
        let _ = write!(s, "{{{g}}}");
    }
    for (i, sym) in ["W", "U", "B", "R", "G", "C", "S"].iter().enumerate() {
        for _ in 0..c.get(i).copied().unwrap_or(0) {
            let _ = write!(s, "{{{sym}}}");
        }
    }
    s
}

/// Fits `s` in `w` columns.
fn fit(s: &str, w: usize) -> String {
    if s.chars().count() <= w {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(w.saturating_sub(1)).collect();
        t.push('~');
        t
    }
}

fn int(v: &Value, k: &str) -> i64 {
    wire::int(v, k).unwrap_or(-1)
}

fn arr<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v.get(k).and_then(Value::arr).unwrap_or(&[])
}

/// Step names of 04's base step list.
pub fn step_name(s: i64) -> &'static str {
    const NAMES: [&str; 12] = [
        "untap",
        "upkeep",
        "draw",
        "main 1",
        "begin combat",
        "attackers",
        "blockers",
        "damage",
        "end combat",
        "main 2",
        "end",
        "cleanup",
    ];
    usize::try_from(s)
        .ok()
        .and_then(|i| NAMES.get(i))
        .copied()
        .unwrap_or("-")
}

impl Client {
    /// A client for seat `seat`.
    pub fn new(seat: u8) -> Self {
        Self {
            seat,
            ..Self::default()
        }
    }

    /// Takes the definitions a message carries.
    pub fn learn(&mut self, v: &Value) {
        for d in arr(v, "defs") {
            let def = Def {
                name: d
                    .get("name")
                    .and_then(Value::str)
                    .unwrap_or("?")
                    .to_string(),
                types: int(d, "types"),
                pt: (int(d, "p"), int(d, "t")),
                cost: arr(d, "cost").iter().filter_map(Value::int).collect(),
            };
            self.defs.insert(int(d, "card"), def);
        }
    }

    /// An object's label: its card's name (with power and toughness for a
    /// creature) and its status, or `?` when its identity is hidden.
    pub fn label(&self, o: &Value) -> String {
        let Some(card) = wire::int(o, "card") else {
            return "?".into();
        };
        let mut s = match self.defs.get(&card) {
            Some(d) if d.types & CREATURE != 0 => format!("{} {}/{}", d.name, d.pt.0, d.pt.1),
            Some(d) => d.name.clone(),
            None => format!("card {card}"),
        };
        let st = int(o, "st").max(0);
        let flags: Vec<&str> = [
            (1, "T"),
            (4, "down"),
            (64, "sick"),
            (256, "atk"),
            (512, "blk"),
        ]
        .iter()
        .filter(|(b, _)| st & b != 0)
        .map(|&(_, n)| n)
        .collect();
        if !flags.is_empty() {
            let _ = write!(s, " ({})", flags.join(","));
        }
        if int(o, "dmg") > 0 {
            let _ = write!(s, " [{} dmg]", int(o, "dmg"));
        }
        s
    }

    /// One event as a short line, `None` for the ones the board shows anyway.
    pub fn event_line(&self, e: &Value) -> Option<String> {
        let k = e.get("k").and_then(Value::str)?;
        let seat = int(e, "seat");
        let obj = e.get("obj").map(|o| self.label(o)).unwrap_or_default();
        Some(match k {
            "turn" => format!("-- turn of seat {seat}"),
            "cast" => format!("seat {seat} casts {obj}"),
            "resolve" => format!("{obj} resolves"),
            "move" => {
                let to = e
                    .get("to")
                    .and_then(|t| t.get("z"))
                    .and_then(Value::str)
                    .unwrap_or("?");
                if matches!(to, "library" | "hand") {
                    return None;
                }
                format!("{obj} -> {to}")
            }
            "attack" => format!("{obj} attacks"),
            "block" => format!("{obj} blocks"),
            "damage" => format!("{obj} deals {} damage", int(e, "n")),
            "lose_life" => format!("seat {seat} loses {} life", int(e, "n")),
            "gain_life" => format!("seat {seat} gains {} life", int(e, "n")),
            "seat_leaves" => format!("seats {:#06b} leave the game", int(e, "seats")),
            "game_over" => format!("game over: winners {:#06b}", int(e, "seats")),
            _ => return None,
        })
    }

    /// Takes an `update`'s events into the log.
    pub fn take_update(&mut self, v: &Value) {
        self.learn(v);
        let lines: Vec<String> = arr(v, "events")
            .iter()
            .filter_map(|e| self.event_line(e))
            .collect();
        self.log.extend(lines);
        let n = self.log.len();
        if n > LOG {
            self.log.drain(..n - LOG);
        }
    }

    /// The board of a `view`, in lines of at most [`COLUMNS`] columns.
    pub fn board(&self, view: &Value) -> Vec<String> {
        let mut out = vec![fit(
            &format!(
                "== turn {}  {}  active seat {}  priority seat {}  (you are seat {}) ==",
                int(view, "turn"),
                step_name(int(view, "step")),
                int(view, "active"),
                int(view, "priority"),
                self.seat
            ),
            COLUMNS,
        )];
        for s in arr(view, "seats") {
            let me = if int(s, "seat") == i64::from(self.seat) {
                "*"
            } else {
                " "
            };
            out.push(fit(
                &format!(
                    "{me}seat {}  life {:>3}  hand {:>2}  library {:>3}  graveyard {:>2}",
                    int(s, "seat"),
                    int(s, "life"),
                    int(s, "hand"),
                    int(s, "library"),
                    int(s, "graveyard")
                ),
                COLUMNS,
            ));
        }
        for z in arr(view, "zones") {
            out.extend(self.zone_lines(z));
        }
        if !self.log.is_empty() {
            out.push("-- recent".into());
            out.extend(self.log.iter().map(|l| fit(&format!("  {l}"), COLUMNS)));
        }
        out
    }

    /// A zone's lines: its name, then its objects wrapped in [`COLUMNS`];
    /// the battlefield one row per controller.
    fn zone_lines(&self, z: &Value) -> Vec<String> {
        let name = z.get("z").and_then(Value::str).unwrap_or("?");
        let objs = arr(z, "objs");
        let title = match wire::int(z, "zs") {
            Some(_) if name == "hand" => "-- your hand".to_string(),
            Some(s) => format!("-- {name} of seat {s}"),
            None => format!("-- {name}"),
        };
        let mut out = vec![title];
        let mut rows: BTreeMap<i64, Vec<String>> = BTreeMap::new();
        for o in objs {
            let key = if name == "battlefield" {
                int(o, "ctl")
            } else {
                -1
            };
            rows.entry(key).or_default().push(self.label(o));
        }
        for (ctl, items) in rows {
            let head = if ctl >= 0 {
                format!("  seat {ctl}: ")
            } else {
                "  ".into()
            };
            out.extend(wrap(&head, &items));
        }
        out
    }

    /// The options of a `decision`, numbered from 1.
    pub fn options(&self, ask: &Value) -> Vec<String> {
        let mut out = vec![format!(
            "-- {} for seat {}{}",
            ask.get("kind").and_then(Value::str).unwrap_or("?"),
            int(ask, "seat"),
            if matches!(ask.get("multi"), Some(Value::Bool(true))) {
                " (several numbers allowed)"
            } else {
                ""
            }
        )];
        for (i, o) in arr(ask, "options").iter().enumerate() {
            out.push(fit(
                &format!("  {:>2}) {}", i + 1, self.option_text(o)),
                COLUMNS,
            ));
        }
        out
    }

    /// One option in words: its action, source, target and cost.
    pub fn option_text(&self, o: &Value) -> String {
        let act = o.get("act").and_then(Value::str).unwrap_or("?");
        let mut s = match act {
            "done" => "done (finish)".to_string(),
            "play_land" => match int(o, "permit") {
                1.. => format!("play land (permission {})", int(o, "permit") + 1),
                _ => "play land".to_string(),
            },
            "turn_face_up" => "turn face up".to_string(),
            "suspend" => "suspend".to_string(),
            "foretell" => "foretell".to_string(),
            "plot" => "plot".to_string(),
            a => a.to_string(),
        };
        if let Some(src) = o.get("src") {
            let _ = write!(s, " {}", self.label(src));
        }
        if let Some(c) = o.get("cost").and_then(Value::arr) {
            let c: Vec<i64> = c.iter().filter_map(Value::int).collect();
            let _ = write!(s, " {}", cost_text(&c));
        }
        match o.get("target") {
            Some(t) if wire::int(t, "seat").is_some() => {
                let _ = write!(s, " -> seat {}", int(t, "seat"));
            }
            Some(t) => {
                let _ = write!(s, " -> {}", self.label(t));
            }
            None if act == "choose" => match o.get("pip").and_then(Value::int) {
                // A convoke/improvise tap-pay option (CR 702.51a, 702.126a):
                // the wire sends its pip and no `"n"`.
                Some(pip) => {
                    let _ = write!(s, " for {}", wire::pip_text(pip));
                }
                None => {
                    let _ = write!(s, " #{}", int(o, "n"));
                }
            },
            None => {}
        }
        s
    }

    /// Reads the person's input for the waiting decision: numbers from 1,
    /// one unless the decision is a declaration. `Err` holds what to say.
    pub fn read_answer(&self, input: &str) -> Result<Answer, String> {
        let ask = self.ask.as_ref().ok_or("no decision is waiting")?;
        let opts = arr(ask, "options");
        let multi = matches!(ask.get("multi"), Some(Value::Bool(true)));
        let mut ids = Vec::new();
        for tok in input
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|t| !t.is_empty())
        {
            let n: usize = tok
                .parse()
                .map_err(|_| format!("{tok:?} is not a number"))?;
            let o = n
                .checked_sub(1)
                .and_then(|i| opts.get(i))
                .ok_or(format!("{n} is not an option"))?;
            ids.push(
                wire::int(o, "id")
                    .and_then(|i| u32::try_from(i).ok())
                    .ok_or("an option has no id")?,
            );
        }
        if ids.is_empty() {
            return Err("type an option number".into());
        }
        if ids.len() > 1 && !multi {
            return Err("only one number for this decision".into());
        }
        let tag = wire::int(ask, "tag")
            .and_then(|t| u32::try_from(t).ok())
            .ok_or("the decision has no tag")?;
        Ok(Answer { tag, ids })
    }
}

/// Items after `head`, wrapped in [`COLUMNS`] columns, separated by `, `.
fn wrap(head: &str, items: &[String]) -> Vec<String> {
    let pad = " ".repeat(head.chars().count());
    let mut out = Vec::new();
    let mut line = head.to_string();
    let mut fresh = true;
    for it in items {
        let it = fit(it, COLUMNS - pad.len());
        let add = if fresh { it.clone() } else { format!(", {it}") };
        if !fresh && line.chars().count() + add.chars().count() > COLUMNS {
            out.push(line);
            line = format!("{pad}{it}");
        } else {
            line.push_str(&add);
        }
        fresh = false;
    }
    out.push(line);
    out
}

/// Seat kinds a `create` may name (17, "Client messages").
pub const SEAT_KINDS: [&str; 3] = ["human", "fixed", "random"];

/// The `create` line for a table of format row `format` with `seats`
/// (comma-separated kinds, one per seat). The kinds are read here only to
/// say a typo early; the server checks the line again.
pub fn create_line(format: u8, seats: &str, autopay: bool) -> Result<String, String> {
    let kinds: Vec<&str> = seats.split(',').map(str::trim).collect();
    if let Some(k) = kinds.iter().find(|k| !SEAT_KINDS.contains(k)) {
        return Err(format!("seat kind {k:?}: one of {SEAT_KINDS:?}"));
    }
    let mut o = gx_server::json::Out::new();
    o.obj()
        .str("t", "create")
        .int("v", gx_server::session::VERSION)
        .int("format", i64::from(format))
        .bool("autopay", autopay)
        .arr_at("seats");
    for k in kinds {
        o.item_str(k);
    }
    o.end_arr().end_obj();
    Ok(o.finish())
}

/// The `deck` line from a deck list: one card per line as `N name` or
/// `name` (one copy), `commander: name` for a commander; blank lines and
/// lines starting `#` are skipped. Names go as written: the server maps
/// them to the program's cards and checks the deck.
pub fn deck_line(text: &str) -> Result<String, String> {
    let mut main: Vec<(&str, u32)> = Vec::new();
    let mut commanders: Vec<&str> = Vec::new();
    for (k, l) in text.lines().enumerate() {
        let l = l.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        if let Some(c) = l.strip_prefix("commander:") {
            commanders.push(c.trim());
            continue;
        }
        let (n, name) = match l.split_once(' ') {
            Some((n, rest)) if n.parse::<u32>().is_ok() => (n.parse().unwrap_or(1), rest.trim()),
            _ => (1, l),
        };
        if n == 0 || name.is_empty() {
            return Err(format!("deck line {}: {l:?}", k + 1));
        }
        main.push((name, n));
    }
    let mut o = gx_server::json::Out::new();
    o.obj()
        .str("t", "deck")
        .int("v", gx_server::session::VERSION)
        .arr_at("main");
    for (name, n) in main {
        o.arr_at_item().item_str(name).item(i64::from(n)).end_arr();
    }
    o.end_arr().arr_at("commanders");
    for c in commanders {
        o.item_str(c);
    }
    o.end_arr().end_obj();
    Ok(o.finish())
}

/// The waiting table (`table`) in a line: format and each seat's kind and
/// whether its deck is in.
pub fn table_text(v: &Value) -> String {
    let seats: Vec<String> = arr(v, "seats")
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let kind = s.get("kind").and_then(Value::str).unwrap_or("?");
            let deck = s.get("deck") == Some(&Value::Bool(true));
            format!("{i}: {kind}{}", if deck { " (deck in)" } else { "" })
        })
        .collect();
    fit(
        &format!("table, format {}: {}", int(v, "format"), seats.join(", ")),
        COLUMNS,
    )
}
