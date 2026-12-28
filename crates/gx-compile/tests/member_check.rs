//! Which members of a compiled card's tree the program does not depend on (#7692): a member that
//! a reader looked at and then threw away passes the field ledger (`gx_front::fields`), which
//! counts it as read. Here each member is changed, the card is lowered and compiled again, and a
//! change that leaves the program as it was, with no refusal, is printed.
//!
//! One line a member: `@ <oracle id> <class> <face> <path> <value>`. A member that the program
//! still follows when it is changed is not descended below a member it ignores. The classes:
//! `inert`, no change of it moves the program; `drop`, the program is the same without it, and
//! another value moves it or is refused (the value may be the default, or one reader knows only
//! other values); `swap`, it has to be there, but with another value in its place the program is
//! the same (a reader asked for it and did not ask which). Members that lowering consumes with a reason are left out.
//!
//! Not printed, only counted, unless `GX_MEMBER_ALL` is set: what says nothing wherever it stands
//! ([`harmless`]). The last lines count what was printed by class and path.
//!
//! A tool, not a check: it does nothing unless `GX_MEMBER_IDS` names a file of Oracle ids, one a
//! line, or `all` for every card that compiles; `GX_MEMBER_EVERY=n` takes one card in `n`,
//! `GX_MEMBER_SKIP=<file>` leaves out the ids of that file (with `all` and an older `census.ids`:
//! the cards that compile since), `GX_MEMBER_THREADS` sets the threads (default 8).
//!
//! `GX_MEMBER_OLD=<file>` is the check of one batch: with `all`, and the ids that compiled before
//! the batch (the first word of each line), it prints only the findings of the cards added since
//! whose shape ([`Found`]) no older card shows. A shape that many cards have was read before and says
//! nothing; a new one is read by hand, and a word thrown away is one of these. No list of harmless
//! paths is kept for it. What it cannot see:
//! - a card that compiled before and got worse: `abcards.py` plays its cases on both heads and
//!   `symcmp.py` compares its two programs;
//! - a word thrown away in the same place and way as a harmless one of an older card;
//! - a word the card's data does not hold: no change of the tree can show it.
//!
//! ```sh
//! GX_MEMBER_IDS=$PWD/.spike/ids cargo test -p gx-compile --test tests member_check -- --nocapture
//! ```

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::census::Schema;
use gx_front::json::Value;
use gx_front::lower::faces::judge_card;
use gx_front::ogram::FaceRec;
use gx_front::{fields, lower, ogram};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The environment variable that names the ids, or `all`.
const IDS: &str = "GX_MEMBER_IDS";
/// The environment variable that names the ids that compiled before the batch.
const OLD: &str = "GX_MEMBER_OLD";
/// Other values tried for one member.
const SWAPS: usize = 12;
/// Values kept per member path to swap in.
const KEPT: usize = 12;

/// A step into a tree.
#[derive(Clone, Copy)]
pub(crate) enum Step {
    Member(usize),
    Item(usize),
}

/// Members that say nothing to the program wherever they stand, by the end of their path, each
/// with why.
const HARMLESS: [(&str, &str); 6] = [
    (
        ".contributes_to_color_identity",
        "a fact of deck building, not of the game (CR 903.4)",
    ),
    ("schema_version", "the number of the data's own format"),
    (
        ".reminder",
        "a mark of reminder text, which has no rules meaning (CR 207.2)",
    ),
    (
        ".label",
        "an ability word, which has no rules meaning (CR 207.2c)",
    ),
    (
        ".result",
        "the number that names a result: it says nothing where no one reads it",
    ),
    (
        "tokens[].words",
        "where the token's characteristics were read from; the token holds them",
    ),
];

/// Values that are what their member means when it is not written, by the end of the path and the
/// start of the value, each with why.
const DEFAULTS: [(&str, &str, &str); 6] = [
    (".Mana[]", "{Generic:0,", "{0} is no mana (CR 107.4b)"),
    (
        "targets[].count",
        "{Exactly:{args:1,",
        "one target unless a number is said (CR 115.1)",
    ),
    (
        "targets[].players",
        "{kind:\"All\"",
        "any player may be targeted (CR 115.1)",
    ),
    (
        ".preventable",
        "true",
        "damage can be prevented unless said (CR 615.12)",
    ),
    (
        ".regeneration",
        "true",
        "a destroyed permanent can be regenerated unless said (CR 701.19c)",
    ),
    (".order", "\"DestinationDefault\"", "no order is said"),
];

/// Whether nothing is said by `v` at `path`: the card's own name (CR 201.1: a name test reads the
/// table of names), a path of [`HARMLESS`], a value of [`DEFAULTS`], Fuse on one half of a split
/// card (CR 702.102a: the other half's gives the card the same), a rule of deck building, or a value made of nothing.
fn harmless(path: &str, v: &Value) -> bool {
    fn blank(v: &Value) -> bool {
        match v {
            Value::Obj(ms) => ms.iter().all(|m| blank(&m.1)),
            v => !fields::is_present(v) || *v == Value::Bool(false),
        }
    }
    let value = one_line(v);
    path == "name"
        || HARMLESS.iter().any(|h| path.ends_with(h.0))
        || DEFAULTS
            .iter()
            .any(|d| path.ends_with(d.0) && value.starts_with(d.1))
        || (path == "abilities[]"
            // Fuse is said on both halves; partner and its like are rules of deck building
            // (CR 702.102a, 702.124).
            && ["mechanic:\"Fuse\"", "kind:\"DeckRule\"", "Partner:"]
                .iter()
                .any(|w| value.contains(w)))
        || blank(v)
}

/// Whether `v` is, or names, the wrapper of a keyword with its reminder text (CR 207.2): a swap
/// between it and the keyword itself says the same.
fn reminder_wrapper(v: &Value) -> bool {
    v.str() == Some("WithReminder") || v.get("kind").and_then(Value::str) == Some("WithReminder")
}

/// The value at `way` of `v`.
fn at<'a>(v: &'a Value, way: &[Step]) -> &'a Value {
    way.iter().fold(v, |v, s| match (v, s) {
        (Value::Obj(ms), Step::Member(i)) => &ms[*i].1,
        (Value::Arr(a), Step::Item(i)) => &a[*i],
        _ => unreachable!("the way was read from this tree"),
    })
}

/// Whether some target slot numbered `slot` under `v` takes at most one target (CR 601.2c).
fn one_target(v: &Value, slot: i64) -> bool {
    let single = v.get("count").is_some_and(|c| {
        ["Exactly", "UpTo"]
            .iter()
            .any(|k| c.get(k).and_then(|n| n.get("args")).and_then(Value::int) == Some(1))
    });
    (single && v.get("slot").and_then(Value::int) == Some(slot))
        || match v {
            Value::Obj(ms) => ms.iter().any(|m| one_target(&m.1, slot)),
            Value::Arr(a) => a.iter().any(|x| one_target(x, slot)),
            _ => false,
        }
}

/// Whether `other` in the place of `v`, at `way` of `tree`, says the same thing. Each arm has
/// its reason. A swap one way only is one-way here: "all of" that any value satisfies is a fault.
fn same_meaning(tree: &Value, way: &[Step], v: &Value, other: &Value) -> bool {
    let tag = |v: &Value| v.str().map_or_else(|| kind(v), str::to_owned);
    let (a, b) = (tag(v), tag(other));
    let up = |n: usize| at(tree, &way[..way.len().saturating_sub(n)]);
    match (a.as_str(), b.as_str()) {
        // No teams: every other player is an opponent (CR 102.2, 102.3).
        ("OpponentsOf", "OthersThan") | ("OthersThan", "OpponentsOf") => return true,
        // "Exactly n" does as much as it can (CR 609.3).
        ("AsManyAsCan", "Exactly") | ("Exactly", "AsManyAsCan") => return true,
        // A filter of "all of nothing" passes what "any" passes.
        ("Any", "AllOf") => return true,
        // What a resolution's effect covers is decided by what it changes (CR 611.2c).
        ("Snapshot", "LiveObjects") | ("LiveObjects", "Snapshot") => return true,
        // A count is never below 0.
        ("Equal", "LessOrEqual") => {
            let zero = up(1).get("value").and_then(|n| n.get("args"));
            if zero.and_then(Value::int) == Some(0) {
                return true;
            }
        }
        _ => {}
    }
    // The one target of a slot, named singly or as the slot's targets (CR 601.2c).
    let (targets, text) = match (a.as_str(), b.as_str()) {
        (_, "Targets") => (other, one_line(v)),
        ("Targets", _) => (v, one_line(other)),
        _ => (v, String::new()),
    };
    if let Some(slot) = targets.get("args").and_then(Value::int)
        && text.contains("kind:\"Target\"")
        && one_target(tree, slot)
    {
        return true;
    }
    // Said twice: an item of an "all of" replaced by an "all of" that holds it, and the same
    // for "any of".
    if let Some(Step::Item(_)) = way.last()
        && up(2).get("kind").and_then(Value::str) == Some(b.as_str())
        && matches!(b.as_str(), "AllOf" | "AnyOf")
        && other
            .get("args")
            .and_then(Value::arr)
            .is_some_and(|x| x.contains(v))
    {
        return true;
    }
    reminder_wrapper(v) || reminder_wrapper(other)
}

/// The values seen at each member path (indexes dropped), across the cards.
type Seen = BTreeMap<String, Vec<Value>>;

/// Collects the values of every member and item below `v` into `seen`.
fn collect(v: &Value, path: &str, seen: &mut Seen) {
    match v {
        Value::Obj(ms) => {
            for (k, child) in ms {
                let path = format!("{path}.{k}");
                keep(seen, &path, child);
                collect(child, &path, seen);
            }
        }
        Value::Arr(items) => {
            let path = format!("{path}[]");
            for item in items {
                keep(seen, &path, item);
                collect(item, &path, seen);
            }
        }
        _ => {}
    }
}

/// Keeps `v` as a value of `path` when none of its kind is kept there yet.
fn keep(seen: &mut Seen, path: &str, v: &Value) {
    let kept = seen.entry(path.to_owned()).or_default();
    if kept.len() < KEPT && !kept.iter().any(|k| kind(k) == kind(v)) {
        kept.push(v.clone());
    }
}

/// What tells two values of one path apart: the word of a string or the tag of a tagged value, so
/// that the values kept are of different meanings and not one meaning with different operands.
pub(crate) fn kind(v: &Value) -> String {
    if let Some(tag) = v.get("kind").and_then(Value::str) {
        return tag.to_owned();
    }
    match v {
        Value::Arr(a) => a.iter().map(kind).collect::<Vec<_>>().join("+"),
        Value::Obj(ms) if ms.len() == 1 => ms[0].0.clone(),
        Value::Obj(ms) => ms
            .iter()
            .map(|m| m.0.as_str())
            .collect::<Vec<_>>()
            .join(","),
        v => format!("{v:?}"),
    }
}

pub(crate) fn at_mut<'a>(mut v: &'a mut Value, way: &[Step]) -> &'a mut Value {
    for s in way {
        v = match (v, s) {
            (Value::Obj(ms), Step::Member(i)) => &mut ms[*i].1,
            (Value::Arr(a), Step::Item(i)) => &mut a[*i],
            _ => unreachable!("the way was read from this tree"),
        };
    }
    v
}

/// `v` without the member or item at `way`.
fn without(v: &Value, way: &[Step]) -> Value {
    let mut out = v.clone();
    let (last, up) = way.split_last().expect("not the root");
    match (at_mut(&mut out, up), last) {
        (Value::Obj(ms), Step::Member(i)) => drop(ms.remove(*i)),
        (Value::Arr(a), Step::Item(i)) => drop(a.remove(*i)),
        _ => unreachable!("the way was read from this tree"),
    }
    out
}

/// Other legal values for `v`, which sits at `path`.
fn others(v: &Value, path: &str, seen: &Seen) -> Vec<Value> {
    let mut out = match v {
        Value::Bool(b) => return vec![Value::Bool(!b)],
        Value::Int(i) => vec![Value::Int(i + 1)],
        Value::Uint(u) => vec![Value::Uint(u - 1)],
        _ => Vec::new(),
    };
    let same = kind(v);
    let found = seen.get(path).into_iter().flatten();
    out.extend(found.filter(|o| kind(o) != same).take(SWAPS).cloned());
    out
}

/// Whether `v` says something by which one it is: a word, a number, a flag or a tagged value.
fn word(v: &Value) -> bool {
    match v {
        Value::Obj(ms) => ms.len() == 1 || v.get("kind").is_some(),
        Value::Arr(_) | Value::Null => false,
        _ => true,
    }
}

/// The program of the card whose faces are `recs`, or `None` when it is refused.
pub(crate) fn program(schema: &Schema, recs: &[FaceRec], st: &Subtypes) -> Option<String> {
    let run = || {
        let l = judge_card(schema, &recs.iter().collect::<Vec<_>>()).ok()?;
        let faces: Vec<&gx_ir::card::Card> = std::iter::once(&l.card).chain(&l.faces).collect();
        let levels: Vec<gx_compile::class::ClassBar> = l
            .levels
            .iter()
            .map(|lv| gx_compile::class::ClassBar {
                cost: lv.cost,
                first: lv.first,
            })
            .collect();
        let case = l.case.map(|m| gx_compile::case::CaseBar {
            to_solve: m.to_solve,
            solved_first: m.solved_first,
        });
        let rows = layout::compile_lowered(&faces, l.layout, &levels, case, st).ok()?;
        Some(format!("{rows:?}"))
    };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(run))
        .ok()
        .flatten()
}

/// A member the program does not depend on.
struct Found {
    id: String,
    /// The line printed for it.
    line: String,
    /// Its class, its path and what stood there ([`tags`]), with what took its place for a swap:
    /// what a batch's check compares cards by.
    shape: String,
}

/// One card under change.
struct Card<'a> {
    schema: &'a Schema<'a>,
    recs: Vec<FaceRec>,
    st: Subtypes,
    base: String,
    seen: &'a Seen,
    out: Vec<Found>,
    tried: usize,
    all: bool,
    quiet: usize,
}

impl Card<'_> {
    /// Whether face `f` with the tree `card` gives the program of the card as it is.
    fn same(&mut self, f: usize, card: Value) -> bool {
        self.tried += 1;
        let was = std::mem::replace(&mut self.recs[f].card, card);
        let same = program(self.schema, &self.recs, &self.st).as_ref() == Some(&self.base);
        self.recs[f].card = was;
        same
    }

    /// Changes every member and item below `v`, the node of face `f` at `way` and `path`.
    fn walk(
        &mut self,
        f: usize,
        tree: &Value,
        v: &Value,
        way: &mut Vec<Step>,
        path: &str,
        led: &fields::Ledger,
    ) {
        let children: Vec<(Step, String, &Value)> = match v {
            Value::Obj(ms) => (ms.iter().enumerate())
                .map(|(i, (k, c))| (Step::Member(i), format!("{path}.{k}"), c))
                .collect(),
            Value::Arr(a) => (a.iter().enumerate())
                .map(|(i, c)| (Step::Item(i), format!("{path}[]"), c))
                .collect(),
            _ => return,
        };
        for (step, path, child) in children {
            // `false` is what a flag is without being written.
            if !fields::is_present(child) || *child == Value::Bool(false) || led.is_consumed(child)
            {
                continue;
            }
            way.push(step);
            // What the report says of this member, if anything.
            let mut found = None;
            let gone = self.same(f, without(tree, way));
            if gone || word(child) {
                let mut moved = false;
                for other in others(child, &path, self.seen) {
                    let mut changed = tree.clone();
                    *at_mut(&mut changed, way) = other.clone();
                    if !self.same(f, changed) {
                        moved = true;
                        if gone {
                            break;
                        }
                    } else if !gone && !same_meaning(tree, way, child, &other) {
                        found = Some((
                            "swap",
                            format!("{} -> {}", one_line(child), one_line(&other)),
                            format!("{} -> {}", tags(child), tags(&other)),
                        ));
                        break;
                    }
                }
                if gone {
                    let class = if moved { "drop" } else { "inert" };
                    found = Some((class, one_line(child), tags(child)));
                }
            }
            match found {
                Some(_) if !self.all && harmless(&path[1..], child) => self.quiet += 1,
                Some((class, value, tags)) => {
                    let id = self.recs[f].oracle_id.clone();
                    let path = &path[1..];
                    self.out.push(Found {
                        line: format!("@ {id} {class} {f} {path} {value}"),
                        shape: format!("{class} {path} {tags}"),
                        id,
                    });
                }
                None => self.walk(f, tree, child, way, &path, led),
            }
            way.pop();
        }
    }
}

/// The first 160 characters of `v`.
fn one_line(v: &Value) -> String {
    format!("{}", Short(v)).chars().take(160).collect()
}

/// A value on one line.
struct Short<'a>(&'a Value);

impl std::fmt::Display for Short<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self.0 {
            Value::Null => write!(f, "null"),
            Value::Bool(b) => write!(f, "{b}"),
            Value::Int(i) => write!(f, "{i}"),
            Value::Uint(u) => write!(f, "{u}"),
            Value::Num(n) => write!(f, "{n}"),
            Value::Str(s) => write!(f, "{s:?}"),
            Value::Arr(a) => {
                write!(f, "[")?;
                a.iter().try_for_each(|v| write!(f, "{},", Short(v)))?;
                write!(f, "]")
            }
            Value::Obj(ms) => {
                write!(f, "{{")?;
                ms.iter()
                    .try_for_each(|(k, v)| write!(f, "{k}:{},", Short(v)))?;
                write!(f, "}}")
            }
        }
    }
}

/// What `v` is, whatever its numbers are: its word, or the tags of a tagged value and of the one
/// in it, so that "the card a query finds" is not "the card of the event".
fn tags(v: &Value) -> String {
    match v {
        Value::Int(_) | Value::Uint(_) | Value::Num(_) => "number".to_owned(),
        _ => match v.get("args").filter(|a| a.get("kind").is_some()) {
            Some(inner) => format!("{} of {}", kind(v), kind(inner)),
            None => kind(v),
        },
    }
}

/// The findings of `found` whose shape no card of `old` shows, sorted by shape.
fn news<'a>(found: &'a [Found], old: &BTreeSet<&str>) -> Vec<&'a Found> {
    let is_old = |f: &Found| old.contains(f.id.as_str());
    let known: BTreeSet<&str> = (found.iter().filter(|f| is_old(f)))
        .map(|f| f.shape.as_str())
        .collect();
    let mut new: Vec<&Found> = (found.iter())
        .filter(|f| !is_old(f) && !known.contains(f.shape.as_str()))
        .collect();
    new.sort_by(|a, b| (&a.shape, &a.line).cmp(&(&b.shape, &b.line)));
    new
}

/// The members of one card that its program does not depend on, and how many changes were
/// tried; `None` for a card that does not compile.
fn check<'a>(
    schema: &'a Schema<'a>,
    recs: Vec<FaceRec>,
    names: &[String],
    seen: &'a Seen,
) -> Option<(Vec<Found>, usize, usize)> {
    let st = Subtypes::default();
    st.set_card_names(
        names
            .iter()
            .enumerate()
            .map(|(i, n)| (n.as_str(), i as u16 + 1)),
    );
    let base = program(schema, &recs, &st)?;
    let all = std::env::var_os("GX_MEMBER_ALL").is_some();
    let mut card = Card {
        schema,
        recs,
        st,
        base,
        seen,
        out: Vec::new(),
        tried: 0,
        all,
        quiet: 0,
    };
    // Without this a difference of two runs would read as a member that matters.
    assert_eq!(
        program(card.schema, &card.recs, &card.st).as_ref(),
        Some(&card.base),
        "unstable"
    );
    for f in 0..card.recs.len() {
        let tree = card.recs[f].card.clone();
        let ((), led) = fields::armed(&tree, || {
            // The armed pass reads by address, so it lowers this very tree.
            let _ = lower::judge(schema, &card.recs[f]);
        });
        card.walk(f, &tree, &tree, &mut Vec::new(), "", &led);
    }
    Some((card.out, card.tried, card.quiet))
}

#[test]
fn member_check() {
    let Ok(ids) = std::env::var(IDS) else {
        println!("member check: SKIP: {IDS} is unset");
        return;
    };
    let Some(dir) = ogram::default_dir() else {
        println!("member check: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let number = |k: &str, no: usize| {
        std::env::var(k)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(no)
    };
    let (every, threads) = (number("GX_MEMBER_EVERY", 1), number("GX_MEMBER_THREADS", 8));
    let wanted: BTreeSet<String> = if ids == "all" {
        cards
            .iter()
            .step_by(every)
            .map(|l| l.oracle_id.clone())
            .collect()
    } else {
        let text = std::fs::read_to_string(&ids).expect("the file of ids");
        text.split_whitespace().map(str::to_owned).collect()
    };
    let skip = std::env::var("GX_MEMBER_SKIP")
        .map(|p| std::fs::read_to_string(p).expect("the file of ids to leave out"))
        .unwrap_or_default();
    let skip: BTreeSet<&str> = skip.split_whitespace().collect();
    let wanted: BTreeSet<String> = wanted
        .into_iter()
        .filter(|w| !skip.contains(w.as_str()))
        .collect();
    let old = std::env::var(OLD)
        .ok()
        .map(|p| std::fs::read_to_string(p).expect("the file of ids that compiled before"));
    let old: Option<BTreeSet<&str>> = (old.as_ref())
        .map(|t| t.lines().filter_map(|l| l.split_whitespace().next()).collect());
    let mut faces: BTreeMap<String, Vec<FaceRec>> = BTreeMap::new();
    let mut seen = Seen::new();
    // A full id is looked up; a shorter one is a prefix.
    let short: Vec<&String> = wanted.iter().filter(|w| w.len() < 36).collect();
    rel.faces(|r, _| {
        if !r.pool {
            return;
        }
        collect(&r.card, "", &mut seen);
        if wanted.contains(&r.oracle_id)
            || short.iter().any(|w| r.oracle_id.starts_with(w.as_str()))
        {
            faces
                .entry(r.oracle_id.clone())
                .or_default()
                .push(r.clone());
        }
    })
    .expect("the faces decode");
    let names: Vec<String> = cards.iter().map(|l| l.name.clone()).collect();
    let faces: Vec<Vec<FaceRec>> = faces.into_values().collect();
    let (next, compiled, tried) = (
        AtomicUsize::new(0),
        AtomicUsize::new(0),
        AtomicUsize::new(0),
    );
    let quiet = AtomicUsize::new(0);
    // Printed lines by class and path, the ids that do not compile, and the lines a batch's check
    // holds back until every card is read.
    let (shapes, refused, held) = (
        Mutex::new(BTreeMap::<String, usize>::new()),
        Mutex::new(Vec::new()),
        Mutex::new(Vec::new()),
    );
    // A change may make the front end panic: that is a refusal here, and not worth a trace.
    std::panic::set_hook(Box::new(|_| {}));
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| {
                let schema = Schema::new(&rel.schema).expect("the schema");
                while let Some(recs) = faces.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let mut recs = recs.clone();
                    recs.sort_by_key(|r| r.face_index);
                    let id = recs[0].oracle_id.clone();
                    let Some((out, n, q)) = check(&schema, recs, &names, &seen) else {
                        refused.lock().expect("no panic under the lock").push(id);
                        continue;
                    };
                    quiet.fetch_add(q, Ordering::Relaxed);
                    for f in &out {
                        let w: Vec<&str> = f.line.splitn(6, ' ').collect();
                        let key = format!("{} {}", w[2], w[4]);
                        *shapes
                            .lock()
                            .expect("no panic under the lock")
                            .entry(key)
                            .or_default() += 1;
                    }
                    tried.fetch_add(n, Ordering::Relaxed);
                    let done = compiled.fetch_add(1, Ordering::Relaxed) + 1;
                    if old.is_some() {
                        held.lock().expect("no panic under the lock").extend(out);
                    } else if !out.is_empty() {
                        let lines: Vec<&str> = out.iter().map(|f| f.line.as_str()).collect();
                        println!("{}", lines.join("\n"));
                    }
                    if done % 500 == 0 {
                        println!("member check: {done} cards");
                    }
                }
            });
        }
    });
    let _ = std::panic::take_hook();
    if let Some(old) = &old {
        let held = held.into_inner().expect("no panic under the lock");
        let new = news(&held, old);
        new.iter().for_each(|f| println!("{}", f.line));
        let kinds: BTreeSet<&str> = new.iter().map(|f| f.shape.as_str()).collect();
        println!(
            "member check: {} findings of {} kinds that no older card shows",
            new.len(),
            kinds.len()
        );
    } else {
        for (shape, n) in shapes.into_inner().expect("no panic under the lock") {
            println!("= {n} {shape}");
        }
    }
    let refused = refused.into_inner().expect("no panic under the lock");
    if ids != "all" && !refused.is_empty() {
        println!("member check: do not compile: {}", refused.join(" "));
    }
    println!(
        "member check: {} cards found, {} compile, {} changes tried, {} harmless not printed",
        faces.len(),
        compiled.into_inner(),
        tried.into_inner(),
        quiet.into_inner()
    );
}

#[test]
fn a_member_is_dropped_and_swapped_where_it_sits() {
    let v = gx_front::json::parse(br#"{"a":{"b":["x","y"]},"c":"z"}"#).expect("json");
    let way = [Step::Member(0), Step::Member(0), Step::Item(0)];
    let less = gx_front::json::parse(br#"{"a":{"b":["y"]},"c":"z"}"#).expect("json");
    assert_eq!(without(&v, &way), less);
    let mut seen = Seen::new();
    collect(&v, "", &mut seen);
    assert_eq!(
        others(&Value::Str("x".into()), ".a.b[]", &seen),
        [Value::Str("y".into())]
    );
}

/// A batch's check prints a finding of an added card when no older card has one of its shape: the
/// "from your graveyard" that a reader once threw away (CR 608.2c) beside a harmless neighbour.
#[test]
fn only_a_kind_of_finding_no_older_card_shows_is_news() {
    let v = |s: &str| gx_front::json::parse(s.as_bytes()).expect("json");
    let query = v(r#"{"args":{"args":{"index":0},"kind":"Query"},"kind":"One"}"#);
    let event = v(r#"{"args":{"kind":"EventSubject"},"kind":"One"}"#);
    assert_eq!((tags(&v("3")), tags(&v("7"))), ("number".into(), "number".into()));
    let found = [("old", &event), ("new", &event), ("new", &query)].map(|(id, v)| Found {
        id: id.to_owned(),
        line: String::new(),
        shape: format!("swap a[].objects {}", tags(v)),
    });
    let new: Vec<&str> = news(&found, &BTreeSet::from(["old"]))
        .iter()
        .map(|f| f.shape.as_str())
        .collect();
    assert_eq!(new, ["swap a[].objects One of Query"]);
}
