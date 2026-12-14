//! `gx-scenario::known`: the runner for scenarios with known results that
//! another source already has ([docs/compliance.md](../../../docs/compliance.md),
//! "Known results"; module map in
//! [00-overview](../../../docs/hld/00-overview.md#module-map)).
//!
//! A case is one JSON object, read as data; nothing of the source's own
//! text is kept in this repository. It becomes an ordinary scenario, runs on
//! [`CoreEngine`](crate::run::CoreEngine), and gets one [`Verdict`]: `passed`, `different` (the
//! engine does something else than the case says), `not-compiled` (a card
//! or part is not built yet) or `not-expressible` (this runner cannot say
//! the case as a scenario). A case that is not passed is counted, never
//! guessed.
//!
//! ```text
//! {"id": "c1", "cites": ["119.4"],
//!  "cards":  {"Stand-in Bolt": "<oracle id>"},          // an Oracle face, by id
//!  "defs":   {"Spark": "instant cost {R} target player does \"LOSE_LIFE r0, #3; RET\""},
//!  "setup":  {"p0": {"hand": ["Spark"], "life": 20, "mana": "R"}, "p1": {"life": 20}},
//!  "steps":  [{"op": "cast", "seat": 0, "card": "Spark", "targets": ["p1"]}, {"op": "resolve"}],
//!  "expect": [{"life": 1, "is": 17}, {"zone": "Spark", "is": "graveyard"}]}
//! ```
//!
//! Seats count from 0. A card is named by its name, its second copy by
//! `Name#2`. The words (setup, steps, expectations) are the tables
//! `SEAT_KEYS`, `STEP_KEYS` and `EXPECT_KEYS`; a key none of them knows
//! refuses the case (the expectation words are in `known/expect.rs`). [`regressions`] compares two reports.

mod answers;
mod compare;
mod expect;
mod library;
mod state;
pub use compare::{Regression, regressions, render};

use crate::dsl::{self, Zone};
use crate::ledger::Pin;
use crate::run::{self, Engine, Failure, Outcome};
use gx_front::json::{self, Value};
use std::collections::BTreeMap;
use std::fmt::Write;

/// What one case came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Passed,
    Different,
    NotCompiled,
    NotExpressible,
}

impl Verdict {
    /// The verdict as one word, for the report.
    pub fn word(self) -> &'static str {
        match self {
            Verdict::Passed => "passed",
            Verdict::Different => "different",
            Verdict::NotCompiled => "not-compiled",
            Verdict::NotExpressible => "not-expressible",
        }
    }
}

/// One case's result: its id, the verdict, and the first reason when it is not a pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Result {
    pub id: String,
    pub verdict: Verdict,
    pub note: String,
    /// The case's `state` leaves a seat, a life or a zone out: facts the engine holds that the case does not give, not looked at.
    pub unread: bool,
}

fn str_of<'v>(v: &'v Value, k: &str) -> &'v str {
    v.get(k).and_then(Value::str).unwrap_or("")
}

fn list(v: Option<&Value>) -> Vec<&str> {
    v.and_then(Value::arr)
        .unwrap_or(&[])
        .iter()
        .filter_map(Value::str)
        .collect()
}

type Res<T> = std::result::Result<T, String>;

/// Refuses a key the runner does not know, by name: a dropped key would run
/// the case as another case.
fn only_keys(v: &Value, ok: &[&str], at: &str) -> Res<()> {
    match v
        .obj()
        .unwrap_or(&[])
        .iter()
        .find(|(k, _)| !ok.contains(&k.as_str()))
    {
        Some((k, _)) => Err(format!("unknown key `{k}` in {at}")),
        None => Ok(()),
    }
}

/// The keys each setup seat, step (by op) and expectation (by its first key) may carry.
const SEAT_KEYS: [&str; 11] = [
    "life",
    "battlefield",
    "hand",
    "graveyard",
    "exile",
    "library",
    "mana",
    "tapped",
    "counters",
    "tokens",
    "library_exact",
];
const STEP_KEYS: [(&str, &[&str]); 11] = [
    ("move", &["seat", "card", "to"]),
    (
        "cast",
        &[
            "seat", "card", "as", "targets", "x", "kicks", "modes", "answers",
        ],
    ),
    (
        "activate",
        &["seat", "card", "targets", "ability", "answers"],
    ),
    ("pass", &["seat"]),
    ("resolve", &["all", "answers"]),
    ("choose", &["seat", "answer"]),
    ("attack", &["seat", "card", "at"]),
    ("block", &["seat", "card", "blocks"]),
    ("play", &["seat", "card", "answers"]),
    ("pass-to", &["seat", "active", "step"]),
    ("expect", &["facts"]),
];
const EXPECT_KEYS: [(&str, &[&str]); 27] = [
    ("state", &[]),
    ("count", &["zone", "named", "is"]),
    ("castable", &["as"]),
    ("not-castable", &["as"]),
    (
        "offered",
        &["card", "ability", "as", "at", "blocks", "answer", "seat"],
    ),
    (
        "not-offered",
        &["card", "ability", "as", "at", "blocks", "answer", "seat"],
    ),
    ("attached", &["to"]),
    ("unattached", &[]),
    ("controller", &["is"]),
    ("colours", &["is"]),
    ("subtypes", &["has", "lacks"]),
    ("mana-value", &["is"]),
    ("stack", &[]),
    ("lost", &[]),
    ("won", &[]),
    ("keywords", &["has", "lacks"]),
    ("types", &["has", "lacks"]),
    ("zone", &["is"]),
    ("life", &["is"]),
    ("pool", &["is"]),
    ("power", &["is"]),
    ("toughness", &["is"]),
    ("damage", &["is"]),
    ("pt", &["is"]),
    ("tapped", &[]),
    ("untapped", &[]),
    ("counter", &["kind", "is"]),
];

/// The handles of a case's cards (a name, or `Name#2` for the second copy)
/// and the number of seats.
struct Handles(BTreeMap<String, String>, u8, Vec<String>);

impl Handles {
    fn get(&self, r: &str) -> Res<String> {
        self.0
            .get(r)
            .map(|h| format!("@{h}"))
            .ok_or_else(|| format!("no card `{r}` in the setup"))
    }
    /// The key of the next card named `n`: `n`, or `n#2` for its second copy.
    fn key(&self, n: &str) -> Res<String> {
        if !name_ok(n) {
            return Err(format!("card name `{n}` is not well formed"));
        }
        let copy = self
            .0
            .keys()
            .filter(|k| k.split('#').next() == Some(n))
            .count()
            + 1;
        Ok(if copy > 1 {
            format!("{n}#{copy}")
        } else {
            n.to_string()
        })
    }
    /// A seat as the scenario's `pN`: the case counts from 0.
    fn seat(&self, v: &Value, k: &str) -> Res<String> {
        match v.get(k).and_then(Value::int) {
            Some(n) if (0..i64::from(self.1)).contains(&n) => Ok(format!("p{}", n + 1)),
            _ => Err(format!("`{k}` is not a seat below {}", self.1)),
        }
    }
    /// A target: a seat (`p0`, `p1`...) or a card.
    fn target(&self, r: &str) -> Res<String> {
        match r.strip_prefix('p').and_then(|n| n.parse::<i64>().ok()) {
            Some(n) if (0..i64::from(self.1)).contains(&n) => Ok(format!("p{}", n + 1)),
            _ => self.get(r),
        }
    }
}

/// The case as scenario text, or why it cannot be said.
pub fn translate(case: &Value) -> Res<String> {
    text_of(case, true)
}

/// [`translate`], with or without the case's expectations.
fn text_of(case: &Value, expects: bool) -> Res<String> {
    only_keys(
        case,
        &[
            "id", "cites", "cards", "defs", "seats", "setup", "shuffles", "steps", "expect",
        ],
        "the case",
    )?;
    let n = match case.get("seats") {
        None => 2,
        Some(s) => s
            .int()
            .filter(|n| (2..=8).contains(n))
            .ok_or("`seats` is not 2 to 8")? as u8,
    };
    let mut t = header(case, n)?;
    let handles = setup_block(case, n, &mut t)?;
    library::tape_lines(case, n, &mut t)?;
    t.push_str("turn p1 main1\npriority p1\n[actions]\n");
    let (mut acting, mut active) = ("p1".to_string(), "p1".to_string());
    let mut in_expect = false;
    for step in case.get("steps").and_then(Value::arr).unwrap_or(&[]) {
        if str_of(step, "op") == "expect" {
            expect_step(step, &handles, expects, &mut in_expect, &mut t)?;
            continue;
        }
        if in_expect {
            t.push_str("[actions]\n");
            in_expect = false;
        }
        if str_of(step, "op") == "pass-to" {
            active = handles.seat(step, "active").unwrap_or(active);
        }
        step_line(step, &handles, &active, &mut t)?;
        acting = answers::seat_of(step, &handles).unwrap_or(acting);
        answers::lines(step, &handles, &acting, &mut t)?;
        // A choice answered mid-resolution: the rest of the stack resolves after it.
        if resolves_all(step)? && step.get("answers").is_some() {
            writeln!(t, "{active} pass-to {active} empty").unwrap();
        }
    }
    if !in_expect {
        t.push_str("[expect]\n");
    }
    if !expects {
        // A scenario needs one fact; this one always holds, as no case gives a tape.
        t.push_str("tape-empty\n");
    }
    for e in case.get("expect").and_then(Value::arr).unwrap_or(&[]) {
        if expects {
            expect::line(e, &handles, &mut t)?;
        }
    }
    Ok(t)
}

/// An inline `{"op": "expect", "facts": [...]}` step: closes `[actions]` and opens `[expect]`.
fn expect_step(
    step: &Value,
    h: &Handles,
    expects: bool,
    in_expect: &mut bool,
    t: &mut String,
) -> Res<()> {
    only_keys(step, &["op", "facts"], "an `expect` step")?;
    let facts = step
        .get("facts")
        .and_then(Value::arr)
        .ok_or("`facts` is not a list")?;
    if facts.is_empty() {
        return Err("an `expect` step names no facts".into());
    }
    if expects {
        if !*in_expect {
            t.push_str("[expect]\n");
            *in_expect = true;
        }
        for f in facts {
            expect::line(f, h, t)?;
        }
    }
    Ok(())
}

/// The names a case's `cards` and `defs` give: the cards a count by name may name.
fn defs_of(case: &Value) -> Vec<String> {
    ["cards", "defs"]
        .iter()
        .filter_map(|k| case.get(k).and_then(Value::obj))
        .flatten()
        .map(|(n, _)| n.clone())
        .collect()
}

/// A card name the scenario text can carry.
fn name_ok(n: &str) -> bool {
    run::card_name_ok(n) && !n.contains(['"', '#'])
}

/// The scenario header and its `def` lines.
fn header(case: &Value, seats: u8) -> Res<String> {
    let mut t = format!("scenario known\ncites 100.1\nsource import \"known\"\nseats {seats}\n");
    for (n, id) in case.get("cards").and_then(Value::obj).unwrap_or(&[]) {
        let id = id
            .str()
            .filter(|i| i.chars().all(|c| c.is_ascii_hexdigit() || c == '-'));
        let id = id.ok_or("a card id is not an Oracle id")?;
        if !name_ok(n) {
            return Err(format!("card name `{n}` is not well formed"));
        }
        writeln!(t, "def \"{n}\" oracle {id}").unwrap();
    }
    for (n, tail) in case.get("defs").and_then(Value::obj).unwrap_or(&[]) {
        let tail = tail
            .str()
            .filter(|d| !d.contains('\n'))
            .ok_or("a def is not one line")?;
        if !name_ok(n) {
            return Err(format!("card name `{n}` is not well formed"));
        }
        writeln!(t, "def \"{n}\" {tail}").unwrap();
    }
    Ok(t)
}

/// A seat's `counters`: card key to counter kinds to numbers, as flag text.
fn counter_flags(setup: &Value) -> Res<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    for (card, kinds) in setup.get("counters").and_then(Value::obj).unwrap_or(&[]) {
        let mut flags = String::new();
        for (kind, n) in kinds.obj().unwrap_or(&[]) {
            let word = !kind.is_empty()
                && kind
                    .chars()
                    .all(|c| c.is_alphanumeric() || "+-/".contains(c));
            let n = n.int().filter(|n| *n >= 0).filter(|_| word);
            write!(
                flags,
                " counter {kind} {}",
                n.ok_or("a counter is not a kind and a number")?
            )
            .unwrap();
        }
        out.insert(card.clone(), flags);
    }
    Ok(out)
}

/// A card line's flags: its own, and the tapped and counters of a permanent.
fn bf_flags(
    z: &str,
    extra: &str,
    key: &str,
    tapped: &[&str],
    counters: &BTreeMap<String, String>,
) -> String {
    let bf = z == "battlefield";
    let tap = if bf && tapped.contains(&key) {
        " tapped"
    } else {
        ""
    };
    let ctr = counters.get(key).filter(|_| bf).map_or("", String::as_str);
    format!("{extra}{tap}{ctr}")
}

/// A seat's starting mana, one unit a colour letter.
fn mana_lines(mana: &str, p: u8, t: &mut String) -> Res<()> {
    for c in mana.chars() {
        if !"WUBRGC".contains(c) {
            return Err(format!("mana `{c}` is not a colour"));
        }
        writeln!(t, "mana p{} {{{c}}}", p + 1).unwrap();
    }
    Ok(())
}

/// The `[setup]` block and the handles of its cards.
fn setup_block(case: &Value, seats: u8, t: &mut String) -> Res<Handles> {
    t.push_str("[setup]\n");
    let mut handles = Handles(BTreeMap::new(), seats, defs_of(case));
    let empty = Value::Obj(Vec::new());
    let all = case.get("setup").unwrap_or(&empty);
    let known: Vec<String> = (0..seats).map(|p| format!("p{p}")).collect();
    let known: Vec<&str> = known.iter().map(String::as_str).collect();
    only_keys(all, &known, "the setup")?;
    for p in 0..seats {
        let setup = all.get(&format!("p{p}")).unwrap_or(&empty);
        only_keys(setup, &SEAT_KEYS, &format!("the setup of p{p}"))?;
        let (tapped, counters) = (list(setup.get("tapped")), counter_flags(setup)?);
        let mut placed = Vec::new();
        writeln!(
            t,
            "life p{} {}",
            p + 1,
            setup.get("life").and_then(Value::int).unwrap_or(20)
        )
        .unwrap();
        for (field, z, extra) in [
            ("battlefield", "battlefield", ""),
            ("tokens", "battlefield", " token"),
            ("hand", "hand", ""),
            ("graveyard", "graveyard", ""),
            ("exile", "exile", ""),
            ("library", "library", ""),
        ] {
            for n in list(setup.get(field)) {
                let key = handles.key(n)?;
                let flags = bf_flags(z, extra, &key, &tapped, &counters);
                placed.push((key.clone(), z));
                let h = format!("c{}", handles.0.len());
                writeln!(t, "card p{} {z} \"{n}\" as @{h}{flags}", p + 1).unwrap();
                handles.0.insert(key, h);
            }
        }
        let named = tapped
            .iter()
            .copied()
            .chain(counters.keys().map(String::as_str));
        if let Some(n) = named
            .into_iter()
            .find(|n| !placed.iter().any(|(k, z)| k == n && *z == "battlefield"))
        {
            return Err(format!(
                "`{n}` is tapped or has counters but is not on p{p}'s battlefield"
            ));
        }
        if !library::exact(setup)? {
            writeln!(t, "card p{} library \"Filler Card\" x 5", p + 1).unwrap();
        }
        mana_lines(str_of(setup, "mana"), p, t)?;
    }
    Ok(handles)
}

/// The words after a `cast` or `activate`: its `x`, kicks, modes and targets.
fn cast_args(step: &Value, h: &Handles) -> Res<String> {
    let mut out = String::new();
    if let Some(a) = step.get("as") {
        let w = a.str().filter(|w| CAST_AS.contains(w));
        write!(out, " as {}", w.ok_or("`as` is not a way to cast")?).unwrap();
    }
    // A label or any other value is no index: dropping it would run the first ability.
    if let Some(a) = step.get("ability") {
        let n = a.int().filter(|n| *n >= 0);
        write!(out, " ability {}", n.ok_or("`ability` is not an index")?).unwrap();
    }
    if let Some(x) = step.get("x") {
        write!(
            out,
            " x {}",
            x.int().filter(|n| *n >= 0).ok_or("`x` is not a number")?
        )
        .unwrap();
    }
    for (key, word) in [("kicks", "kick"), ("modes", "mode")] {
        for n in step.get(key).and_then(Value::arr).unwrap_or(&[]) {
            write!(
                out,
                " {word} {}",
                n.int()
                    .filter(|n| *n >= 0)
                    .ok_or(format!("`{key}` holds a non-number"))?
            )
            .unwrap();
        }
    }
    for tg in list(step.get("targets")) {
        write!(out, " target {}", h.target(tg)?).unwrap();
    }
    Ok(out)
}

/// Whether a `resolve` step runs until the stack is empty (`"all": true`).
fn resolves_all(step: &Value) -> Res<bool> {
    match step.get("all") {
        None => Ok(false),
        Some(Value::Bool(b)) if str_of(step, "op") == "resolve" => Ok(*b),
        Some(_) => Err("`all` is not true or false on a `resolve` step".into()),
    }
}

/// The permissions a `cast` may name in `as`: the engine's own words for them.
pub(super) const CAST_AS: [&str; 6] = ["free", "flashback", "yard", "turn", "impulse", "top"];

fn step_line(step: &Value, h: &Handles, active: &str, t: &mut String) -> Res<()> {
    let op = str_of(step, "op");
    let Some((_, keys)) = STEP_KEYS.iter().find(|(o, _)| *o == op) else {
        return Err(format!("step `{op}` has no scenario word"));
    };
    let mut ok = vec!["op"];
    ok.extend_from_slice(keys);
    only_keys(step, &ok, &format!("a `{op}` step"))?;
    let card = |k: &str| h.get(str_of(step, k));
    match op {
        "resolve" if resolves_all(step)? => writeln!(t, "{active} pass-to {active} empty").unwrap(),
        "resolve" => (1..=h.1).for_each(|s| writeln!(t, "p{s} pass").unwrap()),
        "pass" => writeln!(t, "{} pass", h.seat(step, "seat")?).unwrap(),
        "play" => writeln!(t, "{} play {}", h.seat(step, "seat")?, card("card")?).unwrap(),
        "cast" | "activate" => writeln!(
            t,
            "{} {op} {}{}",
            h.seat(step, "seat")?,
            card("card")?,
            cast_args(step, h)?
        )
        .unwrap(),
        "attack" => writeln!(
            t,
            "{} attack {} {}",
            h.seat(step, "seat")?,
            card("card")?,
            h.seat(step, "at")?
        )
        .unwrap(),
        "block" => writeln!(
            t,
            "{} block {} {}",
            h.seat(step, "seat")?,
            card("card")?,
            card("blocks")?
        )
        .unwrap(),
        "move" => {
            let to = Zone::parse(str_of(step, "to")).ok_or("`to` is not a zone")?;
            if !matches!(
                to,
                Zone::Graveyard | Zone::Exile | Zone::Hand | Zone::Battlefield
            ) {
                return Err(format!("a move to {to:?} is not a word of this runner"));
            }
            let to = format!("{to:?}").to_lowercase();
            writeln!(
                t,
                "{} op MOVE {} {to}",
                h.seat(step, "seat")?,
                card("card")?
            )
            .unwrap();
        }
        "pass-to" => {
            let to = str_of(step, "step");
            if !dsl::STEPS.contains(&to) {
                return Err(format!("`{to}` is not a step"));
            }
            writeln!(
                t,
                "{} pass-to {} {to}",
                h.seat(step, "seat")?,
                h.seat(step, "active")?
            )
            .unwrap();
        }
        _ => {
            let a = str_of(step, "answer");
            writeln!(
                t,
                "{} choose {}",
                h.seat(step, "seat")?,
                answers::what(h, a)?
            )
            .unwrap();
        }
    }
    Ok(())
}

/// Runs one case on a fresh engine.
pub fn run_case(case: &Value) -> Result {
    let id = str_of(case, "id").to_string();
    let (verdict, note) = verdict_of(case);
    // Only a case that ran leaves facts unread.
    let ran = matches!(verdict, Verdict::Passed | Verdict::Different);
    let unread = ran && state::unread(case);
    Result {
        id,
        verdict,
        note,
        unread,
    }
}

fn verdict_of(case: &Value) -> (Verdict, String) {
    let not_said = |m: String| (Verdict::NotExpressible, m);
    let text = match translate(case) {
        Ok(t) => t,
        Err(m) => return not_said(m),
    };
    let sc = match dsl::parse(&text) {
        Ok(sc) => sc,
        Err(p) => return not_said(p.to_string()),
    };
    // The case's own cites are free text for the report; the scenario checks need a pin of one id.
    let mut engine = library::engine(case);
    let (outcome, why) = run::run_traced(&sc, &Pin::parse("100.1\n"), &mut engine);
    let first = |ps: &[dsl::Problem]| ps.first().map(ToString::to_string).unwrap_or_default();
    let lines = |ps: &[dsl::Problem]| {
        ps.iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    };
    match (outcome, why) {
        (Outcome::Pass, _) => (Verdict::Passed, String::new()),
        (Outcome::Fail(ps), Some(Failure::Setup)) if first(&ps).contains("oracle") => {
            (Verdict::NotCompiled, first(&ps))
        }
        (Outcome::Fail(ps), Some(Failure::Setup)) => not_said(first(&ps)),
        // A choice the case leaves open says nothing about the engine.
        (Outcome::Fail(ps), _) => match ps.first().and_then(|p| {
            answers::unanswered(&p.msg).or_else(|| {
                answers::unanswered_seat(p, &sc.steps, engine.open_decision().as_deref())
            })
        }) {
            Some(m) => not_said(m),
            // Each difference is a line of its own in the note, unless the
            // steps alone end on a choice the case leaves open: the facts
            // that follow it were read at the wrong point.
            None => match left_open(case).or_else(|| library::unshuffled(case, &sc, &ps[0].msg)) {
                Some(m) => not_said(m),
                None => (Verdict::Different, lines(&ps)),
            },
        },
        (Outcome::NotImpl(ps), _) => (Verdict::NotCompiled, first(&ps)),
        (Outcome::Invalid(ps), _) => not_said(first(&ps)),
        (Outcome::Dry, _) => not_said("the engine observed nothing".into()),
    }
}

/// The open choice the case's steps end on, when the case leaves it unanswered; its expectations are not read.
fn left_open(case: &Value) -> Option<String> {
    let sc = dsl::parse(&text_of(case, false).ok()?).ok()?;
    let (outcome, _) = run::run_traced(&sc, &Pin::parse("100.1\n"), &mut library::engine(case));
    match outcome {
        Outcome::Fail(ps) => answers::unanswered(&ps.first()?.msg),
        _ => None,
    }
}

/// Runs the cases of a JSON-lines text, in order, `threads` at a time.
pub fn run_lines(src: &str, threads: usize) -> Vec<Result> {
    let lines: Vec<&str> = src.lines().filter(|l| !l.trim().is_empty()).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done = std::sync::Mutex::new(Vec::with_capacity(lines.len()));
    std::thread::scope(|sc| {
        for _ in 0..threads.max(1) {
            // A deep rules run needs a stack bigger than a thread's default.
            std::thread::Builder::new()
                .stack_size(64 << 20)
                .spawn_scoped(sc, || {
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(line) = lines.get(i) else { break };
                        let r = match json::parse(line.as_bytes()) {
                            Ok(case) => run_case(&case),
                            Err(_) => Result {
                                id: format!("line {}", i + 1),
                                verdict: Verdict::NotExpressible,
                                note: "not JSON".into(),
                                unread: false,
                            },
                        };
                        done.lock().unwrap().push((i, r));
                    }
                })
                .expect("a thread");
        }
    });
    let mut done = done.into_inner().unwrap();
    done.sort_by_key(|d| d.0);
    done.into_iter().map(|d| d.1).collect()
}

/// The report: one JSON line per case, then the one-line summary
/// (`X of Y supported passed, Z unsupported`; supported is every case
/// that ran, unsupported is `not-compiled` plus `not-expressible`).
pub fn report(results: &[Result]) -> String {
    let mut out = String::new();
    for r in results {
        let unread = if r.unread { ",\"unread\":true" } else { "" };
        writeln!(
            out,
            "{{\"id\":{},\"verdict\":\"{}\",\"note\":{}{unread}}}",
            quote(&r.id),
            r.verdict.word(),
            quote(&r.note)
        )
        .unwrap();
    }
    let n = |v| results.iter().filter(|r| r.verdict == v).count();
    let (pass, diff) = (n(Verdict::Passed), n(Verdict::Different));
    let unsupported = n(Verdict::NotCompiled) + n(Verdict::NotExpressible);
    writeln!(out, "{pass} of {} supported passed, {unsupported} unsupported ({diff} different, {} not compiled, {} not expressible)", pass + diff, n(Verdict::NotCompiled), n(Verdict::NotExpressible)).unwrap();
    let unread = results.iter().filter(|r| r.unread).count();
    if unread > 0 {
        let end = out.trim_end().len();
        out.truncate(end);
        writeln!(
            out,
            ", {unread} with facts the case does not give (not looked at)"
        )
        .unwrap();
    }
    out
}

fn quote(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c if c.is_control() => o.push(' '),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}
