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
//! A **hand tool of the integrator** (not run by CI and not run by plain `cargo test` or
//! `bazelisk test`): it does nothing unless `GX_MEMBER_IDS` names a file of Oracle ids, one a
//! line, or `all` for every card that compiles. Run it over a batch's new cards with
//! `tools/cards/member_check.sh --new` (or `--ids <file>`). Every yes/no (`Value::Bool`) member is
//! tried both ways (`true -> false` and `false -> true`), so a dropped non-regenerable flag
//! (`regeneration: false`, CR 701.19c) or unpreventable flag (`preventable: false`, CR 615.12) is
//! seen.
//!
//! No per-card baseline list and no older-card shape suppression (`GX_MEMBER_OLD` is disallowed):
//! every accepted finding shape must sit in [`HARMLESS`], [`DEFAULTS`], or [`same_meaning`] with
//! an explicit CR rule citation, never accepted merely because an older card already shows it.
//!
//! Options: `GX_MEMBER_EVERY=n` takes one card in `n`, `GX_MEMBER_SKIP=<file>` leaves out the ids
//! of that file (with `all` and an older `census.ids`: the cards that compile since),
//! `GX_MEMBER_THREADS` sets the threads (default 8), `GX_MEMBER_FAIL=1` exits non-zero if any
//! reported finding remains, `GX_MEMBER_IDS` is unset or empty, an asked id is not in the release,
//! an asked card does not compile, or 0 cards were checked (including in `--new` mode).
//!
//! One line a member: `@ <oracle id> <class> <face> <indexed path> <value>`. The indexed path
//! carries every array index (for example `instructions[3]`) so two places in one card with the
//! same unindexed path cannot mask each other in output or deduplication keys.
//!
//! What it cannot see:
//! - a card that compiled before and got worse: `abcards.py` plays its cases on both heads and
//!   `symcmp.py` compares its two programs;
//! - a word thrown away in a path or shape accepted as harmless or default in [`HARMLESS`],
//!   [`DEFAULTS`], or [`same_meaning`];
//! - a word the card's data does not hold: no change of the tree can show it;
//! - words that are read and DO change the compiled program, yet compile to the wrong behavior:
//!   mutating the member moves the program, so this check considers the member used even though
//!   the compiled effect is wrong (scenarios and outside suites catch these);
//! - `"Exactly"` is accepted against `"AsManyAsCan"` in [`same_meaning`] (CR 609.3 for resolving
//!   effects), which is wrong in a cost where partial payment is illegal (CR 118.3);
//! - a fixed set (`Snapshot`) is accepted against a live set (`LiveObjects`) in [`same_meaning`],
//!   which misses continuous effects whose affected set is locked at resolution rather than live
//!   (CR 611.2c).
//!
//! ```sh
//! tools/cards/member_check.sh --new             # integrator hand tool: newly compiled cards
//! GX_MEMBER_IDS=$PWD/.spike/ids cargo test -p gx-compile --test tests member_check::member_check -- --nocapture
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
/// Disallowed legacy environment variable for older-card shape suppression.
const OLD: &str = "GX_MEMBER_OLD";
/// The environment variable that fails the test when any reported finding remains.
const FAIL: &str = "GX_MEMBER_FAIL";

use checks::{one_line, others, without, word};

#[path = "member_check/checks.rs"]
mod checks;
#[path = "member_check/runner.rs"]
mod runner;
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
    (
        "schema_version",
        "the number of the data's own format (not a game rule)",
    ),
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
        "the number that names a result: it says nothing where no rule reads it (CR 608.2c)",
    ),
    (
        "tokens[].words",
        "where the token's characteristics were read from; the token holds them (CR 111.3)",
    ),
];

/// Values that are what their member means when it is not written, by the end of the path and the
/// start of the value, each with why.
const DEFAULTS: [(&str, &str, &str); 11] = [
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
    (
        ".order",
        "\"DestinationDefault\"",
        "no order is specified (CR 401.4, 608.2c)",
    ),
    (
        ".index",
        "0",
        "the first object of a single-object result unless another index is named (CR 608.2c)",
    ),
    (
        ".args.entry",
        "{controller:null,counters:[],states:[],tapped:false,}",
        "a token enters untapped, with no counter, under its creator's control unless said (CR 110.5b, 111.2)",
    ),
    (
        ".Battlefield.arrival",
        "{controller:null,counters:[],states:[],tapped:false,}",
        "a permanent enters untapped and with no counter unless said (CR 110.5b, 122.6)",
    ),
    (
        ".RemoveCounters.removals[].player",
        "{kind:\"AbilityController\",}",
        "the player who activates an ability pays its costs (CR 602.2b, 601.2h)",
    ),
    (
        "PlayPermission.terms.cost",
        "\"Normal\"",
        "a permission to cast for its normal cost adds nothing to the cast (CR 601.3)",
    ),
];

/// Whether `path` names a boolean field whose omitted default is `true` (listed in [`DEFAULTS`],
/// such as `.preventable` under CR 615.12 and `.regeneration` under CR 701.19c). Every other
/// boolean flag in the schema defaults to `false` when omitted.
fn default_true_bool(path: &str) -> bool {
    DEFAULTS
        .iter()
        .any(|d| d.1 == "true" && path.ends_with(d.0))
}

/// Whether nothing is said by `v` at `path` for finding `class`: the card's own name (CR 201.1:
/// a name test reads the table of names), a path of [`HARMLESS`], a value of [`DEFAULTS`] (for
/// booleans and integers, where [`others`] always tries another value, only `drop` — never `inert`
/// — so a reader that ignores the member is caught even on its default value), a `drop` of `false`
/// on a boolean field whose default is `false` (CR 608.2c: written `false` and omitted mean the
/// same, while `inert`, `true` against absent, and `false` on a default-`true` field remain
/// findings), Fuse on one half of a split card (CR 702.102a: the other half's gives the card the
/// same), a rule of deck building, or an absent/empty value.
fn harmless(class: &str, path: &str, v: &Value) -> bool {
    fn blank(v: &Value) -> bool {
        match v {
            Value::Obj(ms) => ms.iter().all(|m| blank(&m.1)),
            v => !fields::is_present(v),
        }
    }
    let value = one_line(v);
    let scalar = matches!(v, Value::Bool(_) | Value::Int(_) | Value::Uint(_));
    path == "name"
        || HARMLESS.iter().any(|h| path.ends_with(h.0))
        || ((class == "drop" || !scalar)
            && DEFAULTS
                .iter()
                .any(|d| path.ends_with(d.0) && value.starts_with(d.1)))
        || (class == "drop" && matches!(v, Value::Bool(false)) && !default_true_bool(path))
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

/// Whether some target slot numbered `slot` under `v` takes targets, whatever their count
/// (CR 601.2c).
fn target_slot(v: &Value, slot: i64) -> bool {
    (v.get("count").is_some() && v.get("slot").and_then(Value::int) == Some(slot))
        || match v {
            Value::Obj(ms) => ms.iter().any(|m| target_slot(&m.1, slot)),
            Value::Arr(a) => a.iter().any(|x| target_slot(x, slot)),
            _ => false,
        }
}

/// The target slot when `v` names the objects of a target word and `other` names its targets bare
/// (CR 115.4, 601.2c).
fn object_targets(v: &Value, other: &Value) -> Option<i64> {
    let objs = v.get("args")?;
    let slot = objs.get("args").and_then(Value::int)?;
    (v.get("kind").and_then(Value::str) == Some("Objects")
        && objs.get("kind").and_then(Value::str) == Some("Targets")
        && other.get("kind").and_then(Value::str) == Some("Targets")
        && other.get("args").and_then(Value::int) == Some(slot))
    .then_some(slot)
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
        // "Exactly n" does as much as it can (CR 609.3); blind spot in costs (CR 118.3, see
        // header).
        ("AsManyAsCan", "Exactly") | ("Exactly", "AsManyAsCan") => return true,
        // A filter of "all of nothing" passes what "any" passes (CR 608.2c).
        ("Any", "AllOf") => return true,
        // What a resolution's effect covers is decided by what it changes (CR 611.2c); blind spot
        // between a fixed set and a live set (see header).
        ("Snapshot", "LiveObjects") | ("LiveObjects", "Snapshot") => return true,
        // A count is never below 0 (CR 107.1b).
        ("Equal", "LessOrEqual") => {
            let zero = up(1).get("value").and_then(|n| n.get("args"));
            if zero.and_then(Value::int) == Some(0) {
                return true;
            }
        }
        _ => {}
    }
    // A divided total given as "up to" makes "any number" of targets and "up to" that total
    // the same count only while the UpTo names that distributed amount: each target takes at
    // least one (CR 601.2d). Another number is another cap, and an unreadable pair is a finding.
    if matches!(
        (a.as_str(), b.as_str()),
        ("UpTo", "AnyNumber") | ("AnyNumber", "UpTo")
    ) {
        let count = if a.as_str() == "UpTo" { v } else { other };
        let amount = up(1)
            .get("distribute")
            .filter(|d| d.get("kind").and_then(Value::str) == Some("DistributionUpTo"))
            .and_then(|d| d.get("args"));
        if amount.is_some_and(|a| !a.is_null() && count.get("UpTo") == Some(a)) {
            return true;
        }
    }
    // A life-gain event has a positive amount (CR 119.9): one or more such events are the same
    // question as their total amount being one or more (CR 603.4).
    if matches!(
        (a.as_str(), b.as_str()),
        ("Occurrences", "TotalAmount") | ("TotalAmount", "Occurrences")
    ) && up(2).get("kind").and_then(Value::str) == Some("EventHistory")
        && up(1)
            .get("event")
            .and_then(|e| e.get("Player"))
            .and_then(|p| p.get("event"))
            .and_then(Value::str)
            == Some("GainsLife")
    {
        let test = up(3).get("test").and_then(|t| t.get("args"));
        let n = test.and_then(|t| {
            let v = t.get("value")?;
            v.int().or_else(|| v.get("args").and_then(Value::int))
        });
        if matches!(
            (test.and_then(|t| t.get("comparison")).and_then(Value::str), n),
            (Some("GreaterOrEqual" | "Less"), Some(1))
                | (Some("Greater" | "LessOrEqual" | "Equal"), Some(0))
        ) {
            return true;
        }
    }
    // The targets of one word, named as their objects or bare (CR 115.4, 601.2c).
    if object_targets(v, other)
        .or_else(|| object_targets(other, v))
        .is_some_and(|slot| target_slot(tree, slot))
    {
        return true;
    }
    // Any odd number and any even number are the two parities a count can have (CR 122.1, 107.1).
    if up(3).get("kind").and_then(Value::str) == Some("Counters")
        && up(3)
            .get("args")
            .and_then(|a| a.get("comparison"))
            .and_then(Value::str)
            == Some("SameParity")
        && let (Some(x), Some(y)) = (v.int(), other.int())
        && x & 1 == y & 1
    {
        return true;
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
    // for "any of" (CR 608.2c).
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
    // Cards looked at, and those of them still in the zone they were seen in: one that left it is a new
    // object, which the text does not find (CR 400.7).
    let still_there = |all: &Value, there: &Value| {
        kind(all) == "Observed"
            && kind(there) == "InZone"
            && ["Library", "Hand"].contains(&there.get("args").and_then(|a| a.get("zone")).and_then(Value::str).unwrap_or(""))
            && there.get("args").and_then(|a| a.get("objects")) == Some(all)
    };
    if still_there(v, other) || still_there(other, v) {
        return true;
    }
    // A one-element union is the set it wraps (CR 608.2c).
    let singleton_union = |u: &Value, single: &Value| {
        u.get("kind").and_then(Value::str) == Some("Union")
            && u.get("args")
                .and_then(Value::arr)
                .is_some_and(|xs| xs.len() == 1 && xs[0] == *single)
    };
    if singleton_union(v, other) || singleton_union(other, v) {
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
#[derive(Debug)]
struct Found {
    id: String,
    face: usize,
    class: String,
    /// Unindexed path (for summary counts).
    path: String,
    /// Indexed path including array positions (for printed lines and dedup keys).
    pos: String,
    /// The line printed for it.
    line: String,
}

impl Found {
    /// Position-sensitive key so two places in one card with the same unindexed path cannot mask
    /// each other.
    fn key(&self) -> (&str, usize, &str, &str) {
        (
            self.id.as_str(),
            self.face,
            self.class.as_str(),
            self.pos.as_str(),
        )
    }
}

/// One card under change.
struct Card<'a, E> {
    recs: Vec<FaceRec>,
    base: String,
    seen: &'a Seen,
    eval: E,
    out: Vec<Found>,
    tried: usize,
    all: bool,
    quiet: usize,
}

impl<E: FnMut(&[FaceRec]) -> Option<String>> Card<'_, E> {
    /// Whether face `f` with the tree `card` gives the program of the card as it is.
    fn same(&mut self, f: usize, card: Value) -> bool {
        self.tried += 1;
        let was = std::mem::replace(&mut self.recs[f].card, card);
        let same = (self.eval)(&self.recs).as_ref() == Some(&self.base);
        self.recs[f].card = was;
        same
    }

    /// Changes every member and item below `v`, the node of face `f` at `way`, unindexed `path`,
    /// and indexed `pos`.
    #[allow(clippy::too_many_arguments)]
    fn walk(
        &mut self,
        f: usize,
        tree: &Value,
        v: &Value,
        way: &mut Vec<Step>,
        path: &str,
        pos: &str,
        led: &fields::Ledger,
    ) {
        let children: Vec<(Step, String, String, &Value)> = match v {
            Value::Obj(ms) => (ms.iter().enumerate())
                .map(|(i, (k, c))| {
                    (
                        Step::Member(i),
                        format!("{path}.{k}"),
                        format!("{pos}.{k}"),
                        c,
                    )
                })
                .collect(),
            Value::Arr(a) => (a.iter().enumerate())
                .map(|(i, c)| (Step::Item(i), format!("{path}[]"), format!("{pos}[{i}]"), c))
                .collect(),
            _ => return,
        };
        for (step, path, pos, child) in children {
            if !fields::is_present(child) || led.is_consumed(child) {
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
                        ));
                        break;
                    }
                }
                if gone {
                    let class = if moved { "drop" } else { "inert" };
                    found = Some((class, one_line(child)));
                }
            }
            match found {
                Some((class, _)) if !self.all && harmless(class, &path[1..], child) => {
                    self.quiet += 1;
                }
                Some((class, value)) => {
                    let id = self.recs[f].oracle_id.clone();
                    let path = path[1..].to_owned();
                    let pos = pos[1..].to_owned();
                    self.out.push(Found {
                        line: format!("@ {id} {class} {f} {pos} {value}"),
                        id,
                        face: f,
                        class: class.to_owned(),
                        path,
                        pos,
                    });
                }
                None => self.walk(f, tree, child, way, &path, &pos, led),
            }
            way.pop();
        }
    }
}

/// Core mutation loop with caller-supplied lowering and program evaluation hooks.
fn check_with<L, E>(
    recs: Vec<FaceRec>,
    seen: &Seen,
    all: bool,
    mut lower_armed: L,
    eval: E,
) -> Option<(Vec<Found>, usize, usize)>
where
    L: FnMut(&FaceRec),
    E: FnMut(&[FaceRec]) -> Option<String>,
{
    let mut card = Card {
        recs,
        base: String::new(),
        seen,
        eval,
        out: Vec::new(),
        tried: 0,
        all,
        quiet: 0,
    };
    card.base = (card.eval)(&card.recs)?;
    // Without this a difference of two runs would read as a member that matters.
    assert_eq!(
        (card.eval)(&card.recs).as_ref(),
        Some(&card.base),
        "unstable"
    );
    for f in 0..card.recs.len() {
        let armed_rec = card.recs[f].clone();
        let ((), led) = fields::armed(&armed_rec.card, || {
            // Both `lower_armed` and `walk` see the exact `armed_rec.card` addresses, so
            // `led.is_consumed(child)` matches every `fields::consume` call.
            lower_armed(&armed_rec);
        });
        card.walk(
            f,
            &armed_rec.card,
            &armed_rec.card,
            &mut Vec::new(),
            "",
            "",
            &led,
        );
    }
    Some((card.out, card.tried, card.quiet))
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
    let all = std::env::var_os("GX_MEMBER_ALL").is_some();
    check_with(
        recs,
        seen,
        all,
        |rec| {
            let _ = lower::judge(schema, rec);
        },
        |rs| program(schema, rs, &st),
    )
}

#[test]
fn member_check() {
    checks::reject_old_shape_suppression(std::env::var_os(OLD).is_some())
        .unwrap_or_else(|e| panic!("{e}"));
    let fail = runner::is_truthy(std::env::var_os(FAIL).as_deref());
    let ids_env = std::env::var(IDS).ok();
    let Some(ids) = runner::require_ids(ids_env.as_deref(), fail).unwrap_or_else(|e| panic!("{e}"))
    else {
        println!("member check: SKIP: {IDS} is unset");
        return;
    };
    let Some(dir) = ogram::default_dir() else {
        assert!(
            !fail && std::env::var_os("GX_ORACLE_REQUIRE").is_none(),
            "member check: {}",
            ogram::ABSENT
        );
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
    let raw_ids: Vec<String> = if ids == "all" {
        cards
            .iter()
            .step_by(every)
            .map(|l| l.oracle_id.clone())
            .collect()
    } else {
        let text = std::fs::read_to_string(&ids).expect("the file of ids");
        text.split_whitespace().map(str::to_owned).collect()
    };
    let skip_raw = std::env::var("GX_MEMBER_SKIP").ok();
    let skip: BTreeSet<String> = skip_raw
        .as_deref()
        .map(|p| std::fs::read_to_string(p).expect("the file of ids to leave out"))
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let mode = if ids == "all" {
        runner::IdsMode::All(&raw_ids)
    } else {
        runner::IdsMode::Explicit(&raw_ids)
    };
    let (asked_explicit, wanted) = runner::resolve_wanted(mode, &skip);
    let mut collector = runner::Collector::new(&wanted);
    if !wanted.is_empty() {
        rel.faces(|r, _| collector.push(r))
            .expect("the faces decode");
    }
    let (faces, missing, seen) = collector.finish();
    let names: Vec<String> = cards.iter().map(|l| l.name.clone()).collect();
    let schema = Schema::new(&rel.schema).expect("the schema");
    // A change may make the front end panic: that is a refusal here, and not worth a trace.
    std::panic::set_hook(Box::new(|_| {}));
    let (summary, verdict) = runner::evaluate_batch(
        &faces,
        &seen,
        missing,
        runner::RunConfig {
            asked_explicit,
            fail,
            threads,
        },
        |recs, seen| check(&schema, recs, &names, seen),
    );
    let _ = std::panic::take_hook();
    for f in &summary.held {
        println!("{}", f.line);
    }
    for (shape, n) in &summary.shapes {
        println!("= {n} {shape}");
    }
    if asked_explicit && !summary.missing.is_empty() {
        println!("member check: not in release: {}", summary.missing.join(" "));
    }
    if asked_explicit && !summary.refused.is_empty() {
        println!("member check: do not compile: {}", summary.refused.join(" "));
    }
    println!(
        "member check: {} cards found, {} compile, {} changes tried, {} harmless not printed",
        summary.found_cards, summary.compiled, summary.tried, summary.quiet
    );
    if let Err(msg) = verdict {
        panic!("{msg}");
    }
}
