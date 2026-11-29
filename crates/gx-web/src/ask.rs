//! `gx-web::ask`: a posed decision as the reference protocol's `Decision`,
//! and the reference client's answer (`Intent`) as option ids.
//!
//! The session lists each decision's options with stable ids (the engine's
//! action codes, 17). The adapter numbers the options it shows (`index`,
//! the reference protocol's choice) and keeps, per index, the session id it
//! stands for. An intent's choices become those ids, and the session checks
//! them as it checks any seat's answer: the adapter never decides legality.
//!
//! - `priority` and `mulligan` keep their names; `declare_attackers` and
//!   `declare_blockers` become `attackers` and `blockers`, whose whole-board
//!   answer is the chosen ids as one session answer (D16), then the listed
//!   `done` id when the session still poses the declaration; every
//!   other kind is `target` when its options name targets, else `choose`, one
//!   pick per decision.
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md), "Adapter to the reference web client".

use gx_front::json::Value;

use crate::board::{Names, Obj};
use crate::out::W;

/// The decision posed to the human seat, as shown.
#[derive(Clone, Debug, Default)]
pub struct Pending {
    /// The reference sequence number (`Decision.seq`): the event that asked.
    pub seq: i64,
    /// The session's tag.
    pub tag: u32,
    /// The answering seat.
    pub seat: u8,
    /// The reference kind.
    pub kind: &'static str,
    /// The prompt.
    pub prompt: String,
    /// Session id per shown option index.
    pub ids: Vec<u32>,
    /// The `done` id of a declaration, when listed.
    pub done: Option<u32>,
    /// The `Decision` text.
    pub json: String,
}

/// Why an intent was not turned into an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Bad {
    /// The intent is for another decision.
    Stale,
    /// A choice is not a shown index, or the count is wrong.
    Choice(String),
}

impl Pending {
    /// The session ids an intent's `choices` stand for, and for a
    /// declaration the `done` id that closes it.
    pub fn answer(&self, seq: i64, choices: &[i64]) -> Result<(Vec<u32>, Option<u32>), Bad> {
        if seq != self.seq {
            return Err(Bad::Stale);
        }
        let multi = matches!(self.kind, "attackers" | "blockers");
        if !multi && choices.len() != 1 {
            return Err(Bad::Choice(format!(
                "one choice wanted, {} given",
                choices.len()
            )));
        }
        let mut out = Vec::with_capacity(choices.len());
        for &c in choices {
            let id = usize::try_from(c)
                .ok()
                .and_then(|i| self.ids.get(i))
                .ok_or_else(|| Bad::Choice(format!("choice {c} is not offered")))?;
            out.push(*id);
        }
        let done = self.done.filter(|_| multi);
        if out.is_empty() && done.is_none() {
            return Err(Bad::Choice("no choice".into()));
        }
        Ok((out, done))
    }
}

/// What a decision is translated with.
pub struct Cx<'a> {
    /// Names and ids.
    pub names: Names<'a>,
    /// The seat names (`You`, `Seat 1`, ...).
    pub seats: &'a [String],
    /// The attacking objects' slots by attacker row, this combat.
    pub attackers: &'a [u16],
}

impl Cx<'_> {
    fn seat(&self, s: i64) -> String {
        usize::try_from(s)
            .ok()
            .and_then(|i| self.seats.get(i))
            .cloned()
            .unwrap_or_else(|| format!("Seat {s}"))
    }

    fn obj_name(&self, o: Option<&Obj>) -> String {
        match o.map(|o| self.names.name(o.card)) {
            Some(n) if !n.is_empty() => n.to_owned(),
            _ => "a card".into(),
        }
    }
}

/// The reference kind of a session decision kind; `target` when any option
/// names a target.
fn kind(k: &str, opts: &[Value]) -> &'static str {
    match k {
        "priority" => "priority",
        "mulligan" => "mulligan",
        "declare_attackers" => "attackers",
        "declare_blockers" => "blockers",
        _ if opts.iter().any(|o| o.get("target").is_some()) => "target",
        _ => "choose",
    }
}

fn prompt(kind: &str, turn: i64) -> String {
    let what = match kind {
        "priority" => "your priority",
        "mulligan" => "keep or mulligan",
        "attackers" => "declare attackers",
        "blockers" => "declare blockers",
        "target" => "choose a target",
        _ => "choose one",
    };
    format!("turn {turn} \u{2014} {what}")
}

/// Translates the session's `decision` message `d` (the human seat's) into
/// a [`Pending`] asked at event `seq`.
pub fn pending(d: &Value, cx: &Cx<'_>, seq: i64, turn: i64) -> Pending {
    let opts = d.get("options").and_then(Value::arr).unwrap_or_default();
    let sk = d.get("kind").and_then(Value::str).unwrap_or("");
    let kind = kind(sk, opts);
    let seat = d
        .get("answerer")
        .and_then(Value::int)
        .and_then(|s| u8::try_from(s).ok())
        .unwrap_or(0);
    let declaration = matches!(kind, "attackers" | "blockers");
    let mut p = Pending {
        seq,
        tag: d
            .get("tag")
            .and_then(Value::int)
            .and_then(|t| u32::try_from(t).ok())
            .unwrap_or(0),
        seat,
        kind,
        prompt: prompt(kind, turn),
        ..Pending::default()
    };
    let mut w = W::new();
    w.obj();
    w.int("seq", seq).int("player", i64::from(seat));
    w.str("kind", kind).str("prompt", &p.prompt);
    w.arr_at("options");
    for o in opts {
        let Some(id) = o
            .get("id")
            .and_then(Value::int)
            .and_then(|i| u32::try_from(i).ok())
        else {
            continue;
        };
        let act = o.get("act").and_then(Value::str).unwrap_or("");
        if declaration && act == "done" {
            p.done = Some(id);
            continue;
        }
        option(&mut w, cx, o, act, p.ids.len(), seat);
        p.ids.push(id);
    }
    w.end_arr();
    let (min, max) = if declaration {
        (0, p.ids.len())
    } else {
        (1, 1)
    };
    w.int("min", min as i64).int("max", max as i64);
    w.end_obj();
    p.json = w.finish();
    p
}

/// Writes one reference `Option` (index `index`) for session option `o`.
fn option(w: &mut W, cx: &Cx<'_>, o: &Value, act: &str, index: usize, seat: u8) {
    let src = o.get("src").and_then(Obj::read);
    let name = cx.obj_name(src.as_ref());
    w.obj();
    w.int("index", index as i64);
    let (kind, label) = match act {
        "pass" => ("pass", "Pass priority".to_owned()),
        "keep" => ("keep", "keep".to_owned()),
        "mulligan" => ("mulligan", "mulligan".to_owned()),
        "play_land" => ("play_land", format!("Play {name}")),
        "cast" => ("cast", format!("Cast {name}")),
        "activate" => ("ability", format!("Activate {name}")),
        "mana" => ("mana", format!("Tap {name} for mana")),
        "attack" => ("attacker", attack_label(cx, o, &name)),
        "block" => ("block", block_label(cx, o, &name)),
        "order" => ("order", format!("Put trigger {} first", int(o, "n"))),
        "done" => ("done", "Done".to_owned()),
        "choose" => choose_label(cx, o),
        other => ("choose", other.to_owned()),
    };
    w.str("kind", kind).str("label", &label);
    let mut player = i64::from(seat);
    if let Some(s) = &src {
        w.int("obj", cx.names.id(s.slot));
    }
    match act {
        "attack" | "choose" => {
            if let Some(t) = o.get("target") {
                player = target(w, cx, t, act == "choose").unwrap_or(player);
            }
        }
        "block" => {
            if let Some(a) = attacker(cx, o) {
                w.int("attacker", cx.names.id(a));
            }
        }
        "activate" | "mana" => {
            w.int("ability", int(o, "ability"));
        }
        _ => {}
    }
    w.int("player", player);
    w.end_obj();
}

fn int(o: &Value, k: &str) -> i64 {
    o.get(k).and_then(Value::int).unwrap_or(0)
}

/// Returns the seat a target names; for a `choose` target object, writes
/// its id as `obj` (the reference protocol's target object).
fn target(w: &mut W, cx: &Cx<'_>, t: &Value, write_obj: bool) -> Option<i64> {
    if let Some(s) = t.get("seat").and_then(Value::int) {
        return Some(s);
    }
    let obj = Obj::read(t)?;
    if write_obj {
        w.int("obj", cx.names.id(obj.slot));
    }
    Some(i64::from(obj.ctl))
}

fn attacker(cx: &Cx<'_>, o: &Value) -> Option<u16> {
    let row = usize::try_from(int(o, "attacker_row")).ok()?;
    cx.attackers.get(row).copied()
}

fn attack_label(cx: &Cx<'_>, o: &Value, name: &str) -> String {
    let t = o.get("target");
    match t.and_then(|t| t.get("seat")).and_then(Value::int) {
        Some(s) => format!("{name} attacks {}", cx.seat(s)),
        None => format!(
            "{name} attacks {}",
            cx.obj_name(t.and_then(Obj::read).as_ref())
        ),
    }
}

fn block_label(cx: &Cx<'_>, o: &Value, name: &str) -> String {
    match attacker(cx, o) {
        Some(_) => format!("{name} blocks attacker {}", int(o, "attacker_row") + 1),
        None => format!("{name} blocks"),
    }
}

fn choose_label(cx: &Cx<'_>, o: &Value) -> (&'static str, String) {
    match o.get("target") {
        Some(t) => match t.get("seat").and_then(Value::int) {
            Some(s) => ("player", cx.seat(s)),
            None => ("obj", cx.obj_name(Obj::read(t).as_ref())),
        },
        None => ("choose", format!("Choose {}", int(o, "n"))),
    }
}
