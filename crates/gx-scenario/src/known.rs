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
//! `Name#2`. The steps are `cast`, `activate`, `pass`, `resolve` (every seat
//! passes in turn), `choose` and `attack`; an expectation is a `zone` or a
//! `life` or a `pool` fact.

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

/// A seat number as the scenario's `pN`: the case counts from 0, and a case
/// has two seats.
fn seat(v: &Value, k: &str) -> std::result::Result<String, String> {
    match v.get(k).and_then(Value::int) {
        Some(n @ 0..=1) => Ok(format!("p{}", n + 1)),
        _ => Err(format!("`{k}` is not a seat of 0 or 1")),
    }
}

/// The handles of a case's cards: a name, or `Name#2` for the second copy.
struct Handles(BTreeMap<String, String>);

impl Handles {
    fn get(&self, r: &str) -> std::result::Result<String, String> {
        self.0
            .get(r)
            .map(|h| format!("@{h}"))
            .ok_or_else(|| format!("no card `{r}` in the setup"))
    }
    /// A target: a seat (`p0`, `p1`) or a card.
    fn target(&self, r: &str) -> std::result::Result<String, String> {
        match r.strip_prefix('p').and_then(|n| n.parse::<u8>().ok()) {
            Some(n @ 0..=1) => Ok(format!("p{}", n + 1)),
            _ => self.get(r),
        }
    }
}

/// The case as scenario text, or why it cannot be said.
pub fn translate(case: &Value) -> std::result::Result<String, String> {
    let mut t = header(case)?;
    let handles = setup_block(case, &mut t)?;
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
fn header(case: &Value) -> std::result::Result<String, String> {
    let mut t = String::from("scenario known\ncites 100.1\nsource import \"known\"\nseats 2\n");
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

/// The `[setup]` block and the handles of its cards.
fn setup_block(case: &Value, t: &mut String) -> std::result::Result<Handles, String> {
    t.push_str("[setup]\n");
    let mut handles = Handles(BTreeMap::new());
    for p in 0..2 {
        let setup = case.get("setup").and_then(|s| s.get(&format!("p{p}")));
        let empty = Value::Obj(Vec::new());
        let setup = setup.unwrap_or(&empty);
        writeln!(
            t,
            "life p{} {}",
            p + 1,
            setup.get("life").and_then(Value::int).unwrap_or(20)
        )
        .unwrap();
        for z in ["battlefield", "hand", "graveyard", "exile", "library"] {
            for n in list(setup.get(z)) {
                if !name_ok(n) {
                    return Err(format!("card name `{n}` is not well formed"));
                }
                let copy = handles
                    .0
                    .keys()
                    .filter(|k| k.split('#').next() == Some(n))
                    .count()
                    + 1;
                let key = if copy > 1 {
                    format!("{n}#{copy}")
                } else {
                    n.to_string()
                };
                let h = format!("c{}", handles.0.len());
                writeln!(t, "card p{} {z} \"{n}\" as @{h}", p + 1).unwrap();
                handles.0.insert(key, h);
            }
        }
        writeln!(t, "card p{} library \"Filler Card\" x 5", p + 1).unwrap();
        for c in str_of(setup, "mana").chars() {
            if !"WUBRGC".contains(c) {
                return Err(format!("mana `{c}` is not a colour"));
            }
            writeln!(t, "mana p{} {{{c}}}", p + 1).unwrap();
        }
    }
    Ok(handles)
}

fn step_line(step: &Value, h: &Handles, t: &mut String) -> std::result::Result<(), String> {
    let op = str_of(step, "op");
    match op {
        "resolve" => t.push_str("p1 pass\np2 pass\n"),
        "pass" => writeln!(t, "{} pass", seat(step, "seat")?).unwrap(),
        "cast" | "activate" => {
            let mut line = format!(
                "{} {op} {}",
                seat(step, "seat")?,
                h.get(str_of(step, "card"))?
            );
            match list(step.get("targets"))[..] {
                [] => {}
                [one] => write!(line, " target {}", h.target(one)?).unwrap(),
                _ => return Err("more than one target".into()),
            }
            writeln!(t, "{line}").unwrap();
        }
        "attack" => {
            let (s, card, at) = (
                seat(step, "seat")?,
                h.get(str_of(step, "card"))?,
                seat(step, "at")?,
            );
            writeln!(t, "{s} attack {card} {at}").unwrap();
        }
        "choose" => {
            let a = str_of(step, "answer");
            let word = a
                .chars()
                .all(|c| c.is_alphanumeric() || c == '-' || c == ' ')
                && !a.is_empty();
            let a = if word { a.to_string() } else { h.get(a)? };
            writeln!(t, "{} choose {a}", seat(step, "seat")?).unwrap();
        }
        other => return Err(format!("step `{other}` has no scenario word")),
    }
    Ok(())
}

fn expect_line(e: &Value, h: &Handles, t: &mut String) -> std::result::Result<(), String> {
    let n = e.get("is").and_then(Value::int);
    if let Some(card) = e.get("zone").and_then(Value::str) {
        let z = Zone::parse(str_of(e, "is")).ok_or("`is` is not a zone")?;
        writeln!(
            t,
            "zone {} {}",
            h.get(card)?,
            format!("{z:?}").to_lowercase()
        )
        .unwrap();
    } else if e.get("life").is_some() {
        writeln!(
            t,
            "life {} {}",
            seat(e, "life")?,
            n.ok_or("`is` is not a number")?
        )
        .unwrap();
    } else if e.get("pool").is_some() {
        writeln!(
            t,
            "pool {} {}",
            seat(e, "pool")?,
            n.ok_or("`is` is not a number")?
        )
        .unwrap();
    } else {
        return Err("an expectation names no zone, life or pool".into());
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
