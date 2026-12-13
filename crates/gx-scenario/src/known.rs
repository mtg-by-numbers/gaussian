//! `gx-scenario::known`: the runner for scenarios with known results that
//! another source already has ([docs/compliance.md](../../../docs/compliance.md),
//! "Known results"; module map in
//! [00-overview](../../../docs/hld/00-overview.md#module-map)).
//!
//! A case is one JSON object, read as data; nothing of the source's own
//! text is kept in this repository. It becomes an ordinary scenario, runs on
//! [`CoreEngine`], and gets one [`Verdict`]: `passed`, `different` (the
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
//! refuses the case. [`regressions`] compares two reports.

mod compare;
pub use compare::{Regression, regressions, render};

use crate::dsl::{self, Zone};
use crate::ledger::Pin;
use crate::run::{self, CoreEngine, Failure, Outcome};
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
const SEAT_KEYS: [&str; 10] = [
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
];
const STEP_KEYS: [(&str, &[&str]); 9] = [
    ("cast", &["seat", "card", "targets", "x", "kicks", "modes"]),
    ("activate", &["seat", "card", "targets", "ability"]),
    ("pass", &["seat"]),
    ("resolve", &[]),
    ("choose", &["seat", "answer"]),
    ("attack", &["seat", "card", "at"]),
    ("block", &["seat", "card", "blocks"]),
    ("play", &["seat", "card"]),
    ("pass-to", &["seat", "active", "step"]),
];
const EXPECT_KEYS: [(&str, &[&str]); 11] = [
    ("count", &["zone", "is"]),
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
struct Handles(BTreeMap<String, String>, u8);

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
    only_keys(
        case,
        &[
            "id", "cites", "cards", "defs", "seats", "setup", "steps", "expect",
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
    t.push_str("turn p1 main1\npriority p1\n[actions]\n");
    for step in case.get("steps").and_then(Value::arr).unwrap_or(&[]) {
        step_line(step, &handles, &mut t)?;
    }
    t.push_str("[expect]\n");
    for e in case.get("expect").and_then(Value::arr).unwrap_or(&[]) {
        expect_line(e, &handles, &mut t)?;
    }
    Ok(t)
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
    let mut handles = Handles(BTreeMap::new(), seats);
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
        writeln!(t, "card p{} library \"Filler Card\" x 5", p + 1).unwrap();
        mana_lines(str_of(setup, "mana"), p, t)?;
    }
    Ok(handles)
}

/// The words after a `cast` or `activate`: its `x`, kicks, modes and targets.
fn cast_args(step: &Value, h: &Handles) -> Res<String> {
    let mut out = String::new();
    if let Some(n) = step.get("ability").and_then(Value::int) {
        write!(out, " {n}").unwrap();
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

fn step_line(step: &Value, h: &Handles, t: &mut String) -> Res<()> {
    let op = str_of(step, "op");
    let Some((_, keys)) = STEP_KEYS.iter().find(|(o, _)| *o == op) else {
        return Err(format!("step `{op}` has no scenario word"));
    };
    let mut ok = vec!["op"];
    ok.extend_from_slice(keys);
    only_keys(step, &ok, &format!("a `{op}` step"))?;
    let card = |k: &str| h.get(str_of(step, k));
    match op {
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
            let word = a
                .chars()
                .all(|c| c.is_alphanumeric() || c == '-' || c == ' ')
                && !a.is_empty();
            let a = if word { a.to_string() } else { h.get(a)? };
            writeln!(t, "{} choose {a}", h.seat(step, "seat")?).unwrap();
        }
    }
    Ok(())
}

fn expect_line(e: &Value, h: &Handles, t: &mut String) -> Res<()> {
    let Some((key, extra)) = EXPECT_KEYS.iter().find(|(k, _)| e.get(k).is_some()) else {
        let first = e.obj().and_then(|o| o.first());
        return Err(
            first.map_or("an expectation names no fact".into(), |(k, _)| {
                format!("unknown key `{k}` in an expectation")
            }),
        );
    };
    let mut ok = vec![*key];
    ok.extend_from_slice(extra);
    only_keys(e, &ok, &format!("a `{key}` expectation"))?;
    let n = || {
        e.get("is")
            .and_then(Value::int)
            .ok_or("`is` is not a number")
    };
    let name = || h.get(str_of(e, key));
    match *key {
        "zone" => {
            let z = Zone::parse(str_of(e, "is")).ok_or("`is` is not a zone")?;
            writeln!(t, "zone {} {}", name()?, format!("{z:?}").to_lowercase()).unwrap();
        }
        "count" => {
            let z = Zone::parse(str_of(e, "zone")).ok_or("`zone` is not a zone")?;
            let z = format!("{z:?}").to_lowercase();
            writeln!(t, "count {} {z} {}", h.seat(e, "count")?, n()?).unwrap();
        }
        "life" | "pool" => writeln!(t, "{key} {} {}", h.seat(e, key)?, n()?).unwrap(),
        "power" | "toughness" | "damage" => writeln!(t, "{key} {} {}", name()?, n()?).unwrap(),
        "pt" => {
            let pt = e.get("is").and_then(Value::arr).unwrap_or(&[]);
            let [p, q] = [0, 1].map(|i| pt.get(i).and_then(Value::int));
            let (Some(p), Some(q), 2) = (p, q, pt.len()) else {
                return Err("`is` is not a power and a toughness".into());
            };
            writeln!(t, "power {0} {p}\ntoughness {0} {q}", name()?).unwrap();
        }
        "counter" => {
            let kind = str_of(e, "kind");
            if kind.is_empty()
                || !kind
                    .chars()
                    .all(|c| c.is_alphanumeric() || "+-/".contains(c))
            {
                return Err("`kind` is not a counter kind".into());
            }
            writeln!(t, "counter {} {kind} {}", name()?, n()?).unwrap();
        }
        _ => writeln!(t, "{key} {}", name()?).unwrap(),
    }
    Ok(())
}

/// Runs one case on a fresh engine.
pub fn run_case(case: &Value) -> Result {
    let id = str_of(case, "id").to_string();
    let (verdict, note) = verdict_of(case);
    Result { id, verdict, note }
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
    let mut engine = CoreEngine::new();
    let (outcome, why) = run::run_traced(&sc, &Pin::parse("100.1\n"), &mut engine);
    let first = |ps: &[dsl::Problem]| ps.first().map(ToString::to_string).unwrap_or_default();
    match (outcome, why) {
        (Outcome::Pass, _) => (Verdict::Passed, String::new()),
        (Outcome::Fail(ps), Some(Failure::Setup)) if first(&ps).contains("oracle") => {
            (Verdict::NotCompiled, first(&ps))
        }
        (Outcome::Fail(ps), Some(Failure::Setup)) => not_said(first(&ps)),
        (Outcome::Fail(ps), _) => (Verdict::Different, first(&ps)),
        (Outcome::NotImpl(ps), _) => (Verdict::NotCompiled, first(&ps)),
        (Outcome::Invalid(ps), _) => not_said(first(&ps)),
        (Outcome::Dry, _) => not_said("the engine observed nothing".into()),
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
        writeln!(
            out,
            "{{\"id\":{},\"verdict\":\"{}\",\"note\":{}}}",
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
    out
}

fn quote(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if c.is_control() => o.push(' '),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}
