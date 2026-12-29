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
        if self.kind == "trigger_order" {
            return self.permutation(choices).map(|ids| (ids, None));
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

impl Pending {
    /// A `trigger_order` answer: `choices` must name every shown index
    /// once (the reference client's permutation, first on the stack
    /// first); the session ids in that order. Each is still checked by
    /// `Session::answer` when it is sent (CR 603.3b).
    fn permutation(&self, choices: &[i64]) -> Result<Vec<u32>, Bad> {
        let mut seen = vec![false; self.ids.len()];
        let mut out = Vec::with_capacity(choices.len());
        for &c in choices {
            let i = usize::try_from(c).ok().filter(|&i| i < self.ids.len());
            let fresh = i.and_then(|i| seen.get_mut(i)).filter(|s| !**s);
            let (Some(i), Some(s)) = (i, fresh) else {
                return Err(Bad::Choice(format!("choice {c} is not a fresh index")));
            };
            *s = true;
            out.extend(self.ids.get(i).copied());
        }
        if out.len() != self.ids.len() {
            return Err(Bad::Choice(format!(
                "a permutation of {} triggers wanted, {} given",
                self.ids.len(),
                out.len()
            )));
        }
        Ok(out)
    }
}

/// What a decision is translated with.
pub struct Cx<'a> {
    /// Names and ids.
    pub names: Names<'a>,
    /// The seat names (`You`, `Seat 1`, ...).
    pub seats: &'a [String],
    /// The answering seat's mana pool (W, U, B, R, G, C), as the session
    /// last sent it.
    pub pool: &'a [i64],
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
fn kind(k: &str, ask: &str, opts: &[Value]) -> &'static str {
    match (k, ask) {
        ("priority", _) => "priority",
        ("mulligan", _) => "mulligan",
        ("declare_attackers", _) => "attackers",
        ("declare_blockers", _) => "blockers",
        ("trigger_order", _) => "trigger_order",
        (_, "mode") => "modes",
        (_, "start") => "starting_player",
        _ if opts.iter().any(|o| o.get("target").is_some()) => "target",
        _ => "choose",
    }
}

/// What a `choose` asks beyond its kind: the session's `ask` (`x`, `mode`,
/// `share`), `pay` for the mana window (CR 601.2g), `yes_no` for the
/// `yes_no` topic, else `""`.
fn ask_of(d: &Value, turn: i64) -> &str {
    if d.get("pay").is_some() {
        return "pay";
    }
    // A non-object choice names what its operand is (#2437).
    if let Some(op @ ("colour" | "player" | "damage" | "type" | "name" | "word")) =
        d.get("operand").and_then(Value::str)
    {
        return op;
    }
    // CR 103.1: the toss winner's choice of who takes the first turn is
    // the one plain `choose` posed before any turn exists.
    if turn <= 0
        && d.get("kind").and_then(Value::str) == Some("choose")
        && d.get("topic").and_then(Value::str) == Some("plain")
        && d.get("ask").is_none()
    {
        return "start";
    }
    // CR 903.9a (a state-based offer) and 903.9b (a replacement): a
    // commander's move to the command zone, asked as yes or no.
    if d.get("offer").and_then(Value::str) == Some("commander") {
        return match d.get("topic").and_then(Value::str) {
            Some("replacement") => "cmdr_repl",
            _ => "cmdr_sba",
        };
    }
    if d.get("ask").and_then(Value::str) == Some("kick")
        && matches!(d.get("multi"), Some(Value::Bool(true)))
    {
        return "kick_multi";
    }
    // A "you may" or a payment's yes or no (CR 608.2d, 118.12): operand
    // 0 is no and 1 is yes (`gx_core::control::choose`).
    if d.get("topic").and_then(Value::str) == Some("yes_no") {
        return "yes_no";
    }
    if let Some(a) = d.get("ask").and_then(Value::str) {
        return a;
    }
    // A pick no `ask` names: the topic says what the engine is resolving
    // (CR 701.19 and 701.22 library picks, 616.1 replacements, 704.3
    // state-based choices), so the prompt need not read "choose one".
    let topic = d.get("topic").and_then(Value::str).unwrap_or("");
    if matches!(topic, "library" | "replacement" | "state_based") {
        topic
    } else {
        ""
    }
}

fn prompt(kind: &str, ask: &str, turn: i64) -> String {
    if ask == "start" {
        return "You won the toss. Who goes first?".to_owned();
    }
    let what = match (kind, ask) {
        (_, "cmdr_sba" | "cmdr_repl") => "commander: move to the command zone?",
        (_, "pay") => "pay mana",
        (_, "kick") => "pay kicker?",
        (_, "kick_multi") => "pay multikicker?",
        (_, "x") => "announce X",
        (_, "share") => "divide",
        (_, "library") => "choose from your library",
        (_, "replacement") => "choose which replacement effect applies first",
        (_, "state_based") => "choose how to resolve the state-based action",
        (_, "yes_no") => "yes or no?",
        (_, "colour") => "choose a colour",
        (_, "player") => "choose a player",
        (_, "damage") => "assign damage",
        (_, "type") => "choose a creature type",
        (_, "name") => "choose a card name",
        (_, "word") => "choose a word",
        _ => prompt_of(kind),
    };
    format!("turn {turn} \u{2014} {what}")
}

fn prompt_of(kind: &str) -> &'static str {
    match kind {
        "priority" => "your priority",
        "mulligan" => "keep or mulligan",
        "attackers" => "declare attackers",
        "blockers" => "declare blockers",
        "target" => "choose a target",
        "trigger_order" => "order your triggers",
        "modes" => "choose a mode",
        _ => "choose one",
    }
}

/// Translates the session's `decision` message `d` (the human seat's) into
/// a [`Pending`] asked at event `seq`.
pub fn pending(d: &Value, cx: &Cx<'_>, seq: i64, turn: i64) -> Pending {
    let opts = d.get("options").and_then(Value::arr).unwrap_or_default();
    let sk = d.get("kind").and_then(Value::str).unwrap_or("");
    let ask = ask_of(d, turn);
    let kind = kind(sk, ask, opts);
    let offer = matches!(ask, "cmdr_sba" | "cmdr_repl");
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
        prompt: prompt(kind, ask, turn) + &share_text(cx, d) + &picked_text(cx, d),
        ..Pending::default()
    };
    let mut w = W::new();
    w.obj();
    w.int("seq", seq).int("player", i64::from(seat));
    w.str("kind", kind).str("prompt", &p.prompt);
    // Where the client draws its arrows to the legal targets from.
    if let Some(o) = d.get("source").and_then(Obj::read) {
        w.int("source", cx.names.id(o.slot));
    }
    if offer {
        w.str("topic", "commander");
        let o = d.get("obj").and_then(Obj::read);
        if let Some(o) = &o {
            w.int("obj", cx.names.id(o.slot));
        }
    }
    let kick_cost = if matches!(ask, "kick" | "kick_multi") {
        let pips: Vec<i64> = d
            .get("cost")
            .and_then(Value::arr)
            .unwrap_or_default()
            .iter()
            .filter_map(Value::int)
            .collect();
        crate::board::cost_text(&pips)
    } else {
        String::new()
    };
    // Whom an amount of combat damage goes to.
    let about = (ask == "damage").then(|| d.get("about")).flatten();
    let about = about.and_then(Obj::read);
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
        let at = (p.ids.len(), about.as_ref());
        option(&mut w, cx, o, (act, ask, &kick_cost), at, seat);
        p.ids.push(id);
    }
    // The reference client concedes by answering a `concede` option; it
    // has no session id (`crate::reference::concede` answers it).
    if !matches!(kind, "attackers" | "blockers" | "trigger_order") {
        w.obj().int("index", p.ids.len() as i64);
        w.str("kind", "concede").str("label", "Concede");
        w.int("player", i64::from(seat)).end_obj();
    }
    w.end_arr();
    let (min, max) = match kind {
        "attackers" | "blockers" => (0, p.ids.len()),
        "trigger_order" => (p.ids.len(), p.ids.len()),
        _ => (1, 1),
    };
    w.int("min", min as i64).int("max", max as i64);
    if let Some(pay) = d.get("pay") {
        mana_payment(&mut w, cx, pay);
    }
    w.end_obj();
    p.json = w.finish();
    p
}

/// Writes the reference `ManaPaymentWindow` from the session's `pay`
/// readout (the engine's locked total and what the pool leaves owed, in
/// pip order W, U, B, R, G, C, snow, generic) and the seat's pool.
fn mana_payment(w: &mut W, cx: &Cx<'_>, pay: &Value) {
    let pips = |k: &str| -> Vec<i64> {
        pay.get(k)
            .and_then(Value::arr)
            .unwrap_or_default()
            .iter()
            .filter_map(Value::int)
            .collect()
    };
    let cost = |w: &mut W, k: &str| {
        let p = pips(k);
        w.obj_at(k);
        w.int("generic", p.get(7).copied().unwrap_or(0));
        w.ints("mana", (0..6).map(|i| p.get(i).copied().unwrap_or(0)));
        w.end_obj();
    };
    w.obj_at("mana_payment");
    let card = pay.get("obj").and_then(Obj::read);
    w.int("card", card.map_or(0, |o| cx.names.id(o.slot)));
    cost(w, "cost");
    cost(w, "owed");
    w.ints("pool", (0..6).map(|i| cx.pool.get(i).copied().unwrap_or(0)));
    w.end_obj();
}

/// Writes one reference `Option` (index `index`) for session option `o`
/// of action `act`, in a decision that asks `ask`.
fn option(
    w: &mut W,
    cx: &Cx<'_>,
    o: &Value,
    (act, ask, kick_cost): (&str, &str, &str),
    (index, about): (usize, Option<&Obj>),
    seat: u8,
) {
    let read = o.get("src").and_then(Obj::read);
    let src = read.as_ref().or(about);
    let name = cx.obj_name(src);
    w.obj();
    w.int("index", index as i64);
    let (kind, mut label) = label_of(cx, o, (act, ask, kick_cost), &name);
    if about.is_some() {
        label = format!("{label} to {name}");
    }
    w.str("kind", kind).str("label", &label);
    if act == "cast" && from_command(o) {
        w.str("zone", "command");
    }
    let mut player = i64::from(seat);
    if let Some(s) = src {
        w.int("obj", cx.names.id(s.slot));
    }
    match act {
        "choose" if matches!(ask, "x" | "share" | "kick_multi") => {
            w.int("amount", int(o, "n"));
        }
        "choose" if ask == "start" => {
            player = int(o, "n");
        }
        "attack" | "choose" => {
            if let Some(t) = o.get("target") {
                player = target(w, cx, t, act == "choose").unwrap_or(player);
            }
        }
        "block" => {
            if let Some(a) = attacker(o) {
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

/// An option's reference kind and label.
fn label_of(
    cx: &Cx<'_>,
    o: &Value,
    (act, ask, kick_cost): (&str, &str, &str),
    name: &str,
) -> (&'static str, String) {
    match act {
        "pass" => ("pass", "Pass priority".to_owned()),
        "keep" => ("keep", "keep".to_owned()),
        "mulligan" => ("mulligan", "mulligan".to_owned()),
        "play_land" => ("play_land", format!("Play {name}")),
        "turn_face_up" => ("turn_face_up", format!("Turn {name} face up")),
        "suspend" => ("suspend", format!("Suspend {name}")),
        "foretell" => ("foretell", format!("Foretell {name}")),
        "plot" => ("plot", format!("Plot {name}")),
        "end_effect" => ("end_effect", format!("Pay to end the effect on {name}")),
        "cast" if from_command(o) => ("cast", command_label(o, name)),
        "cast" => ("cast", format!("Cast {name}")),
        "activate" => ("ability", format!("Activate {name}")),
        "mana" => ("mana", format!("Tap {name} for mana")),
        "attack" => ("attacker", attack_label(cx, o, name)),
        "block" => ("block", block_label(o, name)),
        "order" => ("trigger", format!("{name}: triggered ability")),
        "done" if ask == "pay" => ("done", "Pay".to_owned()),
        "done" => ("done", "Done".to_owned()),
        "choose" if let Some(l) = ask_label(cx, o, ask, kick_cost) => l,
        "choose" if ask == "pay" => (
            "convoke",
            format!(
                "Tap {name} to pay {}",
                gx_server::wire::pip_text(int(o, "pip"))
            ),
        ),
        "choose" => choose_label(cx, o),
        other => ("choose", other.to_owned()),
    }
}

/// Whether `ask` is a non-object operand kind (#2437).
fn operand_ask(ask: &str) -> bool {
    matches!(
        ask,
        "colour" | "player" | "damage" | "type" | "name" | "word"
    )
}

/// The label of option `n` of a non-object choice `ask` (#2437).
fn operand_label(cx: &Cx<'_>, ask: &str, n: i64) -> (&'static str, String) {
    match ask {
        "colour" => ("colour", colour(n)),
        "player" => ("player", cx.seat(n)),
        "damage" => ("damage", format!("{n} damage")),
        "type" => ("choose", format!("Type {n}")),
        "name" => ("choose", format!("Name {}", n + 1)),
        _ => ("choose", format!("Word {}", n + 1)),
    }
}

/// A colour operand, WUBRG (CR 105.1).
fn colour(n: i64) -> String {
    match n {
        0 => "White",
        1 => "Blue",
        2 => "Black",
        3 => "Red",
        4 => "Green",
        _ => "No colour",
    }
    .to_owned()
}

/// Whom an amount of combat damage is asked for (CR 510.1c), its place in the division, and who was given how much
/// before it, as a prompt suffix: a division that starts anew says 1 again. Empty for any other question.
fn share_text(cx: &Cx<'_>, d: &Value) -> String {
    let Some(given) = d.get("given").and_then(Value::arr) else {
        return String::new();
    };
    let to = |v: &Value, k: &str| cx.obj_name(v.get(k).and_then(Obj::read).as_ref());
    let place = given.len() as i64 + 1;
    let mut s = format!(
        " to {} ({place} of {}",
        to(d, "about"),
        place + int(d, "later")
    );
    for g in given {
        s += &format!("; {} to {}", int(g, "n"), to(g, "obj"));
    }
    s + ")"
}

/// What the earlier seats of an APNAP round chose or voted for (CR 101.4b), as a prompt suffix: empty when the
/// decision carries neither `"votes"` nor a `"picked"` with something in it.
fn picked_text(cx: &Cx<'_>, d: &Value) -> String {
    // A vote for a word: a number for each option, in their order (CR 701.38b).
    if let Some(votes) = d.get("votes").and_then(Value::arr) {
        let all: Vec<String> = (votes.iter().filter_map(Value::int))
            .map(|n| n.to_string())
            .collect();
        return format!(" (votes so far, option by option: {})", all.join(", "));
    }
    let names: Vec<String> = d
        .get("picked")
        .and_then(Value::arr)
        .unwrap_or_default()
        .iter()
        .map(|p| {
            let name = cx.obj_name(Obj::read(p).as_ref());
            match p.get("votes").and_then(Value::int) {
                Some(1) => name + ", 1 vote",
                Some(n) => format!("{name}, {n} votes"),
                None => name,
            }
        })
        .collect();
    if names.is_empty() {
        String::new()
    } else {
        format!(" (chosen so far: {})", names.join(", "))
    }
}

/// The label of a `choose` option whose `ask` names what it answers, if it
/// does (`pay` and the object choices are labelled by the caller).
fn ask_label(cx: &Cx<'_>, o: &Value, ask: &str, kick_cost: &str) -> Option<(&'static str, String)> {
    let n = int(o, "n");
    Some(match ask {
        "kick" => kick_label(kick_cost, n, false),
        "kick_multi" => kick_label(kick_cost, n, true),
        "x" => ("x", format!("X = {n}")),
        "mode" => ("mode", format!("Mode {}", n + 1)),
        "share" => ("choose", format!("{n}")),
        "start" => ("player", cx.seat(n)),
        "cmdr_sba" | "cmdr_repl" => yes_no(ask, n),
        "yes_no" if n == 1 => ("yes", "Yes".to_owned()),
        "yes_no" => ("no", "No".to_owned()),
        a if operand_ask(a) => operand_label(cx, a, n),
        _ => return None,
    })
}

fn kick_label(cost: &str, n: i64, multi: bool) -> (&'static str, String) {
    if n == 0 {
        ("choose", "Do not pay".to_owned())
    } else if multi {
        ("choose", format!("Pay kicker {cost} x {n}"))
    } else {
        ("choose", format!("Pay kicker {cost}"))
    }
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

/// The number of the attacker a block option names.
fn attacker(o: &Value) -> Option<u16> {
    o.get("attacker").and_then(Obj::read).map(|a| a.slot)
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

fn block_label(o: &Value, name: &str) -> String {
    match attacker(o) {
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
        // A hand, permanent, legend or library choice names its object
        // (`"src"`); a card the seat may not know reads as `a card`.
        None => match o.get("src").and_then(Obj::read) {
            Some(s) => ("obj", cx.obj_name(Some(&s))),
            None => ("choose", format!("Choose {}", int(o, "n"))),
        },
    }
}

/// Whether a `cast` option begins in the command zone (CR 903.8).
fn from_command(o: &Value) -> bool {
    o.get("from").and_then(Value::str) == Some("command")
}

/// A command-zone cast's label: the cost as listed, the commander tax
/// already in its generic part (CR 903.8), and the tax.
fn command_label(o: &Value, name: &str) -> String {
    let cost: Vec<i64> = o
        .get("cost")
        .and_then(Value::arr)
        .unwrap_or_default()
        .iter()
        .filter_map(Value::int)
        .collect();
    let text = crate::board::cost_text(&cost);
    match int(o, "tax") {
        0 => format!("Cast {name} from the command zone for {text}"),
        t => format!("Cast {name} from the command zone for {text} (tax {{{t}}})"),
    }
}

/// A commander offer's option as yes or no: the state-based offer lists
/// stay (0) and go (1) (CR 903.9a); the replacement lists apply, then
/// decline with the top operand bit set (CR 903.9b, 614.1).
fn yes_no(ask: &str, n: i64) -> (&'static str, String) {
    let yes = match ask {
        "cmdr_repl" => n & 0x8000 == 0,
        _ => n == 1,
    };
    if yes {
        ("yes", "Yes: to the command zone".to_owned())
    } else {
        ("no", "No: it stays".to_owned())
    }
}
