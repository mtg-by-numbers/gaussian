//! A scenario run's event trace (`CoreEngine::tracing`, `gx_log::trace`): the frame stack
//! a reader rebuilds from the rows alone equals the store's at every decision, a rollback
//! line cuts the rows it names, every engine move is inside a call that names it, and a
//! traced run is the untraced run (docs/hld/03-events-journal.md "Undo marks"; D17).

gx_alloc::install!();

use gx_core::control::{DecisionKind, FrameKind, Topic};
use gx_log::trace;
use gx_scenario::dsl;
use gx_scenario::ledger::Pin;
use gx_scenario::run::engine::Mutation;
use gx_scenario::run::{self, CoreEngine, Outcome};
use gx_state::event::{Event, EventKind};
use std::path::PathBuf;

/// Four seats from the deal: keeps, then passes through the first turn's steps.
const GAME: &str = "scenario traced-game\ncites 119.5\nsource cr-rule 119.5\nseats 4\nformat brawl\n\
start game\n\ndef \"Fen Oracle\" legendary creature 1/1\n\n[setup]\n\
commander p1 \"Fen Oracle\"\ncommander p2 \"Fen Oracle\"\ncommander p3 \"Fen Oracle\"\n\
commander p4 \"Fen Oracle\"\ncard p1 library \"Filler Card\" x 10\ncard p2 library \"Filler Card\" x 10\n\
card p3 library \"Filler Card\" x 10\ncard p4 library \"Filler Card\" x 10\ntape seating p1\n\
tape shuffle p1 1 2 3 4 5 6 7 8 9 10\ntape shuffle p2 1 2 3 4 5 6 7 8 9 10\n\
tape shuffle p3 1 2 3 4 5 6 7 8 9 10\ntape shuffle p4 1 2 3 4 5 6 7 8 9 10\n\n[actions]\n\
p1 keep\np2 keep\np3 keep\np4 keep\np1 pass\np2 pass\np3 pass\np4 pass\np1 pass\np2 pass\np3 pass\n\
p4 pass\np1 pass\np2 pass\np3 pass\np4 pass\n\n[expect]\nlife p1 30\n";

/// Three seats: the caster concedes while choosing a target, so the cast is rolled back
/// and the seat leaves (CR 104.3a, 601.2, 800.4a).
const CONCEDE: &str = "scenario traced-concession\ncites 119.5\nsource cr-rule 119.5\nseats 3\n\
format duel\n\ndef \"Slow Spark\" sorcery cost {R} target player does \"LOSE_LIFE r0, #3; RET\"\n\n\
[setup]\ncard p1 hand \"Slow Spark\" as @s\ncard p1 library \"Filler Card\" x 5\n\
card p2 library \"Filler Card\" x 5\ncard p3 library \"Filler Card\" x 5\nturn p1 main1\npriority p1\n\
mana p1 {R}\n\n[actions]\np1 cast @s\n\n[expect]\ndecision p1 choose\n\n[actions]\np1 concede\n\n\
[expect]\nlost p1\ndecision p2 priority main1\n";

/// A directory of this test run's own, removed when the test ends, pass or fail.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        Dir(std::env::temp_dir().join(format!("gx-trace-scn-{}-{name}", std::process::id())))
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs `text` traced under a fresh directory; the outcome, the folder the trace went to
/// (the scenario's group, or the engine point of a wrong engine) and the trace's text.
fn traced(name: &str, text: &str, engine: CoreEngine) -> (Outcome, String, String) {
    let sc = dsl::parse(text).unwrap_or_else(|p| panic!("parse: {p:?}"));
    let d = Dir::new(name);
    let mut e = engine.tracing(&d.0);
    let o = run::run(&sc, &Pin::parse("119.5\n"), &mut e);
    drop(e);
    let subs = std::fs::read_dir(&d.0).unwrap_or_else(|e| panic!("no trace directory ({e}): {o:?}"));
    let subs: Vec<_> = subs.flatten().collect();
    assert_eq!(subs.len(), 1, "one run, one folder");
    let sub = subs[0].file_name().to_string_lossy().into_owned();
    let path = d.0.join(&sub).join(format!("{}.ndjson", sc.name));
    let got = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    (o, sub, got)
}

/// The value after `"key":` in a line: a number, or a string without its quotes.
fn field<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let at = line.find(&format!(",\"{key}\":"))? + key.len() + 4;
    let rest = &line[at..];
    let v = &rest[..rest.find([',', '}']).unwrap_or(rest.len())];
    Some(v.trim_matches('"'))
}

fn num(line: &str, key: &str) -> u64 {
    field(line, key).map_or(0, |v| v.parse().unwrap_or_else(|_| panic!("{key} in {line}")))
}

/// One frame as a reader knows it: kind byte, stage, offset, size.
type Frame = (u64, u64, u64, u64);

/// A row's change to the frame stack, from its own fields alone (the reader proper is
/// `tools/tla/rows.py`; this one follows pushes, pops and stage writes).
fn fold(stack: &mut Vec<Frame>, l: &str) {
    let stage = |stack: &mut Vec<Frame>, at: u64, pc: u64| {
        if let Some(f) = stack.iter_mut().find(|f| f.2 + 4 == at) {
            f.1 = pc & 0xffff;
        }
    };
    let (b, c) = (num(l, "b"), num(l, "c"));
    match field(l, "k") {
        Some("FramePush") => {
            let at = stack.last().map_or(0, |f| f.2 + f.3);
            stack.push((c & 0xff, b & 0xffff, at, ((c >> 8) & 0xfff) * 8));
        }
        Some("FramePop") => {
            stack.pop().unwrap_or_else(|| panic!("a pop of nothing: {l}"));
        }
        Some("FrameSet") if c >> 16 == 1 => stage(stack, c & 0xffff, b),
        Some("ChoiceMade") => stage(stack, c, b),
        _ => {}
    }
}

/// The store's frame stack on a `dec` line: `[offset, kind, flags, size, stage, below, body]`.
fn store_stack(l: &str) -> Vec<Frame> {
    let at = l.find("\"fs\":[").expect("fs") + 6;
    let end = at + l[at..].find("]]").expect("fs end");
    l[at..end]
        .split("],")
        .map(|f| {
            let p: Vec<&str> = f.trim_matches(['[', ']']).split(',').collect();
            let n = |i: usize| p[i].parse().unwrap();
            let kind = trace::FRAME.iter().position(|k| *k == p[1].trim_matches('"'));
            (kind.expect("a frame kind") as u64, n(4), n(0), n(3))
        })
        .collect()
}

/// Reads a trace as a checker would: rows in order, cut back at each `rb` line, the
/// frame stack rebuilt from them and compared with the store's at each `dec` line. Once
/// the setup is done (`play`), every row is some engine call's.
/// Returns (rows kept, decisions, rollbacks).
fn check(text: &str) -> (usize, usize, usize) {
    // The stack after each kept row.
    let mut after: Vec<Vec<Frame>> = Vec::new();
    let (mut decs, mut rbs) = (0, 0);
    let (mut played, mut called) = (false, false);
    let mut ln = 0;
    for l in text.lines() {
        let mut stack = after.last().cloned().unwrap_or_default();
        if !l.starts_with("{\"t\":\"e\"") && !l.starts_with("{\"t\":\"trace\"") {
            ln += 1;
            assert_eq!(num(l, "ln"), ln, "every line that is no row is numbered: {l}");
        }
        if l.starts_with("{\"t\":\"call\"") || l.starts_with("{\"t\":\"ret\"") {
            assert_ne!(called, l.starts_with("{\"t\":\"call\""), "calls do not nest: {l}");
            called = !called;
        } else if l.starts_with("{\"t\":\"note\",\"o\":\"play\"") {
            played = true;
        } else if l.starts_with("{\"t\":\"e\"") {
            assert!(called || !played, "a row of no call: {l}");
            assert_eq!(num(l, "i") as usize, after.len(), "{l}");
            fold(&mut stack, l);
            after.push(stack);
        } else if l.starts_with("{\"t\":\"rb\"") {
            let to = num(l, "to") as usize;
            assert_eq!(after.len() - to, num(l, "drop") as usize, "{l}");
            after.truncate(to);
            rbs += 1;
        } else if l.starts_with("{\"t\":\"dec\"") {
            assert_eq!(stack, store_stack(l), "the rebuilt stack is the store's: {l}");
            assert_eq!(num(l, "i") as usize, after.len(), "{l}");
            decs += 1;
        } else if l.starts_with("{\"t\":\"end\"") {
            assert_eq!(num(l, "rows") as usize, after.len(), "{l}");
        }
    }
    (after.len(), decs, rbs)
}

/// The topic after `t`, by a match with no catch-all: a new topic does not compile until
/// it is given its place here, and the walk below then finds the name table one short.
fn next_topic(t: Topic) -> Option<Topic> {
    Some(match t {
        Topic::Plain => Topic::Mana,
        Topic::Mana => Topic::Target,
        Topic::Target => Topic::Announce,
        Topic::Announce => Topic::Hand,
        Topic::Hand => Topic::Permanent,
        Topic::Permanent => Topic::YesNo,
        Topic::YesNo => Topic::Replacement,
        Topic::Replacement => Topic::StateBased,
        Topic::StateBased => Topic::Library,
        Topic::Library => return None,
    })
}

/// Each name table has one name per kind of its enum, in the enum's order.
/// Kills: a table one entry short of its enum (a new kind written as `?`), and two names
/// swapped.
#[test]
fn the_name_tables_are_the_core_names() {
    assert_eq!(trace::FRAME.len(), FrameKind::ALL.len());
    for (k, name) in FrameKind::ALL.iter().zip(trace::FRAME) {
        assert_eq!((format!("{k:?}"), *k as usize), (name.to_owned(), trace::FRAME.iter().position(|n| *n == name).unwrap()));
    }
    assert!(FrameKind::from_u8(trace::FRAME.len() as u8).is_none());
    for (i, name) in trace::DECISION.iter().enumerate() {
        let k = DecisionKind::from_u8(i as u8).expect("a decision kind");
        assert_eq!(&format!("{k:?}"), name);
    }
    assert!(DecisionKind::from_u8(trace::DECISION.len() as u8).is_none());
    let mut topics = vec![Topic::Plain];
    while let Some(t) = next_topic(*topics.last().unwrap()) {
        topics.push(t);
    }
    assert_eq!(topics.len(), trace::TOPIC.len());
    for (i, t) in topics.iter().enumerate() {
        assert_eq!((format!("{t:?}"), *t as usize), (trace::TOPIC[i].to_owned(), i));
    }
}

#[test]
fn a_started_game_rebuilds_to_the_stores_frame_stack_at_every_decision() {
    let (o, group, text) = traced("game", GAME, CoreEngine::new());
    assert_eq!((o, group.len()), (Outcome::Pass, 3), "{group}");
    let head = text.lines().next().unwrap();
    // The id is the scenario's path under the corpus, by its first cite's group.
    assert!(head.starts_with("{\"t\":\"trace\",\"v\":2,\"harness\":\"scenario\",\"id\":\"scen"), "{head}");
    assert!(head.contains("/traced-game.scn\",\"seats\":4"), "{head}");
    let (rows, decs, _) = check(&text);
    assert!(rows > 100 && decs >= 16, "{rows} rows, {decs} decisions");
    // The deal's rows sit before the first action; each answer is an `apply` call.
    let play = text.find(",\"o\":\"play\"}").expect("the play line");
    assert!(text[..play].contains("\"k\":\"FramePush\"") && text[..play].contains("\"o\":\"step\""));
    assert_eq!(text.matches(",\"o\":\"apply\",\"idx\":").count(), 16);
    assert_eq!(text.matches(",\"o\":\"action\",\"d\":").count(), 16);
    for k in ["TurnBegin", "StepBegin", "PriorityTo", "SetDecision", "ChoiceMade", "FramePop"] {
        assert!(text.contains(&format!("\"k\":\"{k}\"")), "no {k} row");
    }
    assert!(text.contains("\"dk\":\"Mulligan\"") && text.contains("\"topic\":\"Plain\""));
}

#[test]
fn a_concession_mid_cast_is_a_rollback_line_then_the_departure() {
    let (o, _, text) = traced("concede", CONCEDE, CoreEngine::new());
    assert_eq!(o, Outcome::Pass);
    let (_, decs, rbs) = check(&text);
    assert!(decs >= 3 && rbs == 1, "{decs} decisions, {rbs} rollbacks");
    assert!(text.ends_with("\"why\":\"pass\"}\n"), "{text}");
    let lines: Vec<&str> = text.lines().collect();
    let at = |what: &str| lines.iter().position(|l| l.contains(what)).unwrap_or_else(|| panic!("{what}"));
    let (open, call, rb, leaves) = (
        at("\"k\":\"MarkOpen\""),
        at("\"o\":\"leave\",\"mask\":1}"),
        at("{\"t\":\"rb\""),
        at("\"k\":\"SeatLeaves\""),
    );
    assert!(open < call && call < rb && rb < leaves, "{text}");
    // The rollback goes back to the mark: the row after it takes the mark's index.
    assert_eq!(num(lines[rb], "to"), num(lines[open], "i"));
    assert_eq!(num(lines[leaves], "i"), num(lines[open], "i"));
    // The departure's row: cause 1 (a concession), the seat mask in `b`.
    assert!(lines[leaves].ends_with("\"k\":\"SeatLeaves\",\"ca\":1,\"b\":1}"), "{}", lines[leaves]);
    assert!(lines[call].starts_with("{\"t\":\"call\",\"ln\":"), "{}", lines[call]);
    // The decision the conceding seat held was at a Cast frame, a target.
    let held = lines[..call].iter().rev().find(|l| l.starts_with("{\"t\":\"dec\"")).unwrap();
    assert!(held.contains("\"dk\":\"Choose\",\"topic\":\"Target\"") && held.contains(",\"Cast\","), "{held}");
}

/// Two seats: an `op` makes p2 lose, so the rest of the departure, the game's end and the
/// withdrawal of p1's priority decision follow the op (CR 104.2a, 800.4a).
const LOSS: &str = "scenario traced-loss\ncites 119.5\nsource cr-rule 119.5\nseats 2\nformat duel\n\n\
[setup]\ncard p1 library \"Filler Card\" x 5\ncard p2 library \"Filler Card\" x 5\nturn p1 main1\n\
priority p1\n\n[expect]\ndecision p1 priority main1\n\n[actions]\np1 op LOSE_GAME p2\n\n[expect]\nlost p2\n\
winner p1\n";

/// Four seats: p3 concedes while p1's cast is open, so the engine puts the concession
/// off and writes nothing (CR 104.3a; 13 "A seat leaves").
const WAITS: &str = "scenario traced-wait\ncites 119.5\nsource cr-rule 119.5\nseats 4\nformat commander\n\n\
def \"Bog Snare\" instant cost {B} target creature does \"DESTROY r0; RET\"\n\
def \"Marsh Vole\" creature 2/2\n\n[setup]\ncard p1 hand \"Bog Snare\" as @s\n\
card p2 battlefield \"Marsh Vole\" as @v\ncard p1 library \"Filler Card\" x 5\n\
card p2 library \"Filler Card\" x 5\ncard p3 library \"Filler Card\" x 5\n\
card p4 library \"Filler Card\" x 5\nturn p1 main1\npriority p1\nmana p1 {B}\n\n[actions]\n\
p1 cast @s\n\n[expect]\ndecision p1 choose\n\n[actions]\np3 concede\n\n[expect]\nalive p3\n\
decision p1 choose\n";

/// The call each row of `text` is inside (`-` for none), with the row's kind.
fn rows_by_call(text: &str) -> Vec<(String, String)> {
    let mut call = "-".to_owned();
    let mut out = Vec::new();
    for l in text.lines() {
        if l.starts_with("{\"t\":\"call\"") {
            call = field(l, "o").unwrap().to_owned();
        } else if l.starts_with("{\"t\":\"ret\"") {
            call = "-".to_owned();
        } else if l.starts_with("{\"t\":\"e\"") {
            out.push((call.clone(), field(l, "k").unwrap().to_owned()));
        }
    }
    out
}

/// What the engine does after an `op` is a `settle` call's: the game's end and the
/// withdrawn decision are no `inject` rows.
/// Kills: the `settle` bracket left out (its rows fall back under `inject`).
#[test]
fn the_engines_moves_after_an_op_are_a_settle_call() {
    let (o, _, text) = traced("loss", LOSS, CoreEngine::new());
    assert_eq!(o, Outcome::Pass, "{text}");
    check(&text);
    let rows = rows_by_call(&text);
    let inside = |call: &str, kind: &str| rows.iter().any(|(c, k)| c == call && k == kind);
    assert!(inside("op", "SeatLeaves"), "{text}");
    assert!(inside("settle", "GameOver") && inside("settle", "ChoiceMade"), "{text}");
    for (call, kind) in &rows {
        let engine = ["SeatLeaves", "GameOver", "ChoiceMade", "SetDecision"].contains(&kind.as_str());
        assert!(!(engine && (call == "inject" || call == "-")), "{kind} in {call}: {text}");
    }
    // The bracket closes with its result and the trace says how the run ended.
    let lines: Vec<&str> = text.lines().collect();
    let open = lines.iter().position(|l| l.contains("\"o\":\"settle\"")).expect("the settle call");
    let close = lines[open..].iter().position(|l| l.starts_with("{\"t\":\"ret\"")).expect("its ret");
    assert!(lines[open + close].ends_with("\"o\":\"ok\"}"), "{}", lines[open + close]);
    assert!(text.ends_with("\"why\":\"pass\"}\n"), "{text}");
}

/// A concession the engine puts off is a `leave` call with no row and the result
/// `blocked`, as a random game's trace writes it.
/// Kills: `blocked` written as `ok` (a reader then takes the seat for gone).
#[test]
fn a_concession_put_off_is_a_blocked_leave() {
    let (o, _, text) = traced("wait", WAITS, CoreEngine::new());
    assert_eq!(o, Outcome::Pass, "{text}");
    check(&text);
    let lines: Vec<&str> = text.lines().collect();
    let call = lines.iter().position(|l| l.contains("\"o\":\"leave\",\"mask\":4}")).expect("the leave call");
    assert!(lines[call + 1].starts_with("{\"t\":\"ret\"") && lines[call + 1].ends_with("\"o\":\"blocked\"}"), "{text}");
    assert!(!text.contains("\"k\":\"SeatLeaves\""), "{text}");
}

/// A scenario the engine refuses to set up: more passes than seats.
const REFUSED: &str = "scenario traced-refusal\ncites 119.5\nsource cr-rule 119.5\nseats 2\nformat duel\n\n\
[setup]\ncard p1 library \"Filler Card\" x 5\nturn p1 main1\npriority p1 passed 7\n\n[actions]\np1 pass\n\n[expect]\nlife p1 20\n";

/// A run whose setup is refused says so on its last line.
/// Kills: the ending left empty (the recorder dropped before the runner spoke).
#[test]
fn a_refused_setup_ends_setup() {
    let (o, _, text) = traced("refused", REFUSED, CoreEngine::new());
    assert!(matches!(o, Outcome::Fail(_)), "{o:?}");
    assert!(text.contains("\"k\":\"ZoneMove\"") && !text.contains("\"o\":\"play\""), "{text}");
    assert!(text.ends_with(",\"why\":\"setup\"}\n"), "{text}");
}

/// Everything an engine shows of its run: the count and the last row of every event kind,
/// the store's frame bytes and its seat header.
fn shown(e: &mut CoreEngine) -> Shown {
    let kinds = (0..=u8::MAX).filter_map(EventKind::from_u8);
    let events = kinds.map(|k| (e.events(k), e.last(k))).collect();
    let (frames, header) = e
        .inspect(|r, _| (r.frames.to_vec(), r.header.seat_fields.to_vec()))
        .expect("a game");
    (events, frames, header)
}

/// What [`shown`] gives: per event kind its count and last row, the frame bytes, the seat header.
type Shown = (Vec<(u32, Option<Event>)>, Vec<u8>, Vec<u8>);

/// A traced run is the untraced run: the same outcome, the same count and last row of
/// every event kind, the same frame bytes and seat header at the end. The traced engine
/// takes staged payloads and the untraced one does not, and both roll a cast back.
/// Kills: a hook that changes what the log keeps when a trace is on (a row counted
/// twice, a rollback that cuts one row more).
#[test]
fn a_traced_run_is_the_untraced_run() {
    for (name, text) in [("same-game", GAME), ("same-concede", CONCEDE), ("same-loss", LOSS)] {
        let sc = dsl::parse(text).expect("parses");
        let pin = Pin::parse("119.5\n");
        let mut plain = CoreEngine::new();
        let a = run::run(&sc, &pin, &mut plain);
        let d = Dir::new(name);
        let mut traced = CoreEngine::new().tracing(&d.0);
        let b = run::run(&sc, &pin, &mut traced);
        assert_eq!((a, shown(&mut plain)), (b, shown(&mut traced)), "{name}");
    }
}

#[test]
fn a_wrong_engine_writes_under_its_point() {
    let (m, _) = Mutation::all()
        .find(|(m, _)| m.engine_point().is_some())
        .expect("a wrong engine with an engine point");
    let point = m.engine_point().unwrap();
    let (o, sub, text) = traced("point", CONCEDE, CoreEngine::mutant(m));
    assert_eq!(sub, point);
    // The last line says how the run ended, on either engine.
    let how = if o == Outcome::Pass { "pass" } else { "fail" };
    assert!(text.lines().last().unwrap().contains(&format!("\"why\":\"{how}")), "{text}");
    let head = text.lines().next().unwrap();
    assert!(head.ends_with(&format!("\"point\":\"{point}\"}}")), "{head}");
}
