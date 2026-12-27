//! `gx-front::lower::lanes::pick_set`: objects chosen out of a set, by a player
//! or at random, and what the instructions after it do with them (CR 608.2c,
//! 608.2d, 609.3).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `ChooseObjects { player, objects, count, constraints: [] or [AtRandom] }`, result `r` | `Effect::Pick`, one pick list or random draws; the picks are kept as the set `KEPT + r` | 608.2c, 608.2d |
//! | `WithSelections { steps, action }`, a step's chooser `Chance` or one player | one `Effect::Pick` for each step, then the action | 608.2c, 608.2d |
//! | `Selected(r)`, `Prepared(k)`, `One(Result r)` after it | `ObjSet::Moved(id)` | 608.2c |
//! | `Unselected(r)`, or the offered set "other than" `Result r` | `ObjSet::Moved(id + 64)`: what was offered and not picked | 608.2c |
//! | `Matching { filter, one of those }`; `ObjectMatches { Result r, filter }` | `ObjSet::MovedWhere(id, filter)`; a count of it of 1 or more | 608.2c |
//!
//! The lane is asked after every other one that takes a choice, so a shape with
//! an effect of its own keeps it. It lowers the rest of the list it stands in,
//! with each read of the choice marked by the id. A read it cannot mark refuses
//! `shape:pick read`, and a choice no later instruction reads
//! `Operation::ChooseObjects`; a library, or a hand another player would have to be
//! shown, `shape:pick set`; a set tested by a card name, `shape:pick name`; any other
//! constraint its own kind.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::instructions_at;
use crate::lower::filter::{filter, number, player_ref, set as lower_set};
use crate::lower::{Refusal, args, kind, null, shape};
use gx_ir::effect::{Effect, KEPT, Pick};
use gx_ir::filter::{ObjSet, PlayerSet, Zone};

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[
    "Operation::ChooseObjects",
    "Operation::WithSelections",
    "ObjectSet::Selected",
    "ObjectSet::Unselected",
    "ObjectSet::Prepared",
    "SelectionConstraint::AtRandom",
    "SelectionChooser::Chance",
    "SelectionChooser::Players",
    "Count::AnyNumber",
];

/// This lane's hooks; [`run`] is asked by `ability::instructions`.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    set: Some(set),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The nodes a rewritten read becomes: a kept set, and the members of one that
/// match. No parser kind has these names.
const KEPT_SET: &str = "KeptSet";
const KEPT_WHERE: &str = "KeptWhere";

/// Result ids a pick may have, so that the ids of the rest fit above them.
const IDS: i64 = 64;
/// The first id of a step of a `WithSelections`, which has no result of its own.
const STEPS: i64 = 48;

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn obj(members: Vec<(&str, Value)>) -> Value {
    Value::Obj(
        members
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect(),
    )
}

fn node(k: &str, a: Value) -> Value {
    obj(vec![("kind", Value::Str(k.into())), ("args", a)])
}

/// `Reveal` of a `ChooseObjects` kept set (not a `WithSelections` `Prepared` step).
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k != "Reveal" {
        return None;
    }
    let o = field(a, "objects");
    let base = i64::from(KEPT);
    let id = (kind(o) == Some(KEPT_SET)).then(|| args(o).int()).flatten()?;
    (base..base + STEPS).contains(&id).then(|| lower_set(o).map(Effect::Reveal))
}

/// Exempts `Operation::Reveal` when every `Reveal` in `a` shows cards picked by a
/// preceding `ChooseObjects` in the same instruction list (CR 701.20a, 608.2d).
fn exempt(a: &Value, k: &str) -> bool {
    k == "Operation::Reveal" && only_chosen_reveals(a)
}

fn has_observed(v: &Value) -> bool {
    match v {
        Value::Obj(m) => kind(v) == Some("Observed") || m.iter().any(|(_, x)| has_observed(x)),
        Value::Arr(xs) => xs.iter().any(has_observed),
        _ => false,
    }
}

fn only_chosen_reveals(a: &Value) -> bool {
    fn walk_ins(ins: &[Value], seen: &mut bool) -> bool {
        let mut picks = Vec::new();
        for inst in ins {
            if let Some((r, "ChooseObjects", ca)) = effect_op(inst)
                && !has_observed(ca)
            {
                picks.push(r);
            } else if let Some((_, "Reveal", ra)) = effect_op(inst) {
                let o = field(ra, "objects");
                if kind(o) != Some("Selected") || !args(o).int().is_some_and(|r| picks.contains(&r))
                {
                    return false;
                }
                *seen = true;
            } else if !walk(inst, seen) {
                return false;
            }
        }
        true
    }
    fn walk(v: &Value, seen: &mut bool) -> bool {
        match v {
            Value::Obj(_) if kind(v) == Some("Reveal") => false,
            Value::Obj(m) => m.iter().all(|(k, x)| match (k.as_str(), x.arr()) {
                ("instructions", Some(ins)) => walk_ins(ins, seen),
                _ => walk(x, seen),
            }),
            Value::Arr(xs) => xs.iter().all(|x| walk(x, seen)),
            _ => true,
        }
    }
    let mut seen = false;
    walk(a, &mut seen) && seen
}

fn effect_op(inst: &Value) -> Option<(i64, &str, &Value)> {
    let a = (kind(inst) == Some("Effect")).then(|| args(inst))?;
    let op = field(a, "operation");
    Some((field(a, "result").int()?, kind(op)?, args(op)))
}

/// A read this lane marked: a kept set, or its members that match.
fn set(v: &Value) -> Answer<ObjSet> {
    let id = |v: &Value| v.int().and_then(|n| u8::try_from(n).ok());
    let a = args(v);
    match kind(v)? {
        KEPT_SET => Some(id(a).map(ObjSet::Moved).ok_or_else(|| shape("pick read"))),
        KEPT_WHERE => Some(
            filter(field(a, "filter")).and_then(|f| {
                id(field(a, "id"))
                    .map(|k| ObjSet::MovedWhere(k, Box::new(f)))
                    .ok_or_else(|| shape("pick read"))
            }),
        ),
        _ => None,
    }
}

/// What a later instruction calls the picks.
#[derive(Clone, Copy)]
struct Reads<'a> {
    /// `Selected(r)`, `Unselected(r)` and `Result r`, or `Prepared(r)`.
    r: i64,
    prepared: bool,
    /// The id the picks are kept by; the rest's is `id + 64`.
    id: i64,
    /// The objects offered.
    from: &'a Value,
}

impl Reads<'_> {
    fn result(&self, v: &Value) -> bool {
        let a = args(v);
        !self.prepared
            && kind(v) == Some("Result")
            && field(a, "result").int() == Some(self.r)
            && field(a, "phase").str() == Some("After")
            && matches!(field(a, "index").int(), None | Some(0))
    }

    /// The kept set `v` names.
    fn names(&self, v: &Value) -> Option<Value> {
        let at = |id: i64| Some(node(KEPT_SET, Value::Int(id)));
        let mine = args(v).int() == Some(self.r);
        match kind(v)? {
            "Prepared" if self.prepared && mine => at(self.id),
            "Selected" if !self.prepared && mine => at(self.id),
            "Unselected" if !self.prepared && mine => at(self.id + IDS),
            "One" if self.result(args(v)) => at(self.id),
            "Zone" if self.others(v) => at(self.id + IDS),
            _ => None,
        }
    }

    /// Whether `v` is the offered set without the one object picked ("all
    /// other creatures").
    fn others(&self, v: &Value) -> bool {
        let (a, b) = (args(v), args(self.from));
        if kind(self.from) != Some("Zone")
            || field(a, "kind") != field(b, "kind")
            || field(a, "scope") != field(b, "scope")
        {
            return false;
        }
        let f = field(a, "filter");
        let Some(parts) = (kind(f) == Some("AllOf")).then(|| args(f).arr()).flatten() else {
            return false;
        };
        let mine = |x: &&Value| {
            let n = args(x);
            kind(x) == Some("Not") && kind(n) == Some("SameObject") && self.result(args(n))
        };
        let left: Vec<&Value> = parts.iter().filter(|x| !mine(x)).collect();
        let g = field(b, "filter");
        let whole = (kind(g) == Some("AllOf")).then(|| args(g).arr()).flatten();
        left.len() + 1 == parts.len()
            && match (whole, left.as_slice()) {
                (Some(w), l) => w.iter().collect::<Vec<_>>() == l,
                (None, [x]) => *x == g,
                _ => false,
            }
    }

    /// `v` with every read marked; `None` when it holds none.
    fn mark(&self, v: &Value) -> Option<Value> {
        let a = args(v);
        let whose = |x: &Value| args(x).clone();
        let new = match kind(v) {
            Some("Matching") => self.names(field(a, "objects")).map(|k| {
                node(
                    KEPT_WHERE,
                    obj(vec![("id", whose(&k)), ("filter", field(a, "filter").clone())]),
                )
            }),
            // CR 608.2c, 608.2h: "that card's mana value / power / toughness / color count".
            Some("ObjectProperty") => self.prop_of_kept(a),
            // CR 608.2c: "if it's a creature card".
            Some("ObjectMatches") if self.result(field(a, "object")) => {
                let hits = node(
                    KEPT_WHERE,
                    obj(vec![
                        ("id", Value::Int(self.id)),
                        ("filter", field(a, "filter").clone()),
                    ]),
                );
                let one = node(
                    "Compare",
                    obj(vec![
                        ("comparison", Value::Str("GreaterOrEqual".into())),
                        ("value", node("Constant", Value::Int(1))),
                    ]),
                );
                Some(node(
                    "Compare",
                    obj(vec![("left", node("CountObjects", hits)), ("test", one)]),
                ))
            }
            _ => self.names(v),
        };
        if new.is_some() {
            crate::fields::read(v);
            return new;
        }
        match v {
            Value::Obj(m) => {
                let mut out: Option<Vec<(String, Value)>> = None;
                for (i, (_, x)) in m.iter().enumerate() {
                    if let Some(n) = self.mark(x) {
                        out.get_or_insert_with(|| m.clone())[i].1 = n;
                    }
                }
                out.map(Value::Obj)
            }
            Value::Arr(xs) => {
                let mut out: Option<Vec<Value>> = None;
                for (i, x) in xs.iter().enumerate() {
                    if let Some(n) = self.mark(x) {
                        out.get_or_insert_with(|| xs.clone())[i] = n;
                    }
                }
                out.map(Value::Arr)
            }
            _ => None,
        }
    }

    /// `ObjectProperty(CurrentOrLastKnown, Power|Toughness|ManaValue|ColorCount, Result)`
    /// of the kept pick rewritten to `Aggregate(Sum, prop, KeptSet(id))`.
    fn prop_of_kept(&self, a: &Value) -> Option<Value> {
        if field(a, "information").str() != Some("CurrentOrLastKnown")
            || !matches!(
                field(a, "property").str(),
                Some("Power" | "Toughness" | "ManaValue" | "ColorCount")
            )
            || !self.result(field(a, "object"))
        {
            return None;
        }
        let prop = field(a, "property").clone();
        let _ = field(a, "information");
        let r = field(a, "object");
        let _ = kind(r);
        let ra = args(r);
        let _ = ra.get("index");
        let _ = ra.get("phase");
        let _ = ra.get("result");
        Some(node(
            "Aggregate",
            obj(vec![
                ("aggregation", Value::Str("Sum".into())),
                ("property", prop),
                ("objects", node(KEPT_SET, Value::Int(self.id))),
            ]),
        ))
    }

    /// Whether `v` still names the picks in a way [`Self::mark`] did not take.
    fn left(&self, v: &Value) -> bool {
        let a = args(v);
        let own = match kind(v) {
            Some("Prepared") => self.prepared && a.int() == Some(self.r),
            Some("Selected" | "Unselected" | "Observed" | "Recorded") => {
                !self.prepared && a.int() == Some(self.r)
            }
            Some("Result" | "Transition") => {
                !self.prepared && field(a, "result").int() == Some(self.r)
            }
            _ => false,
        };
        own || match v {
            Value::Obj(m) => m.iter().any(|(_, x)| self.left(x)),
            Value::Arr(xs) => xs.iter().any(|x| self.left(x)),
            _ => false,
        }
    }
}

/// Whether `v` reads the kept set `id`.
fn holds(v: &Value, id: i64) -> bool {
    let a = args(v);
    match kind(v) {
        Some(KEPT_SET) => a.int() == Some(id),
        Some(KEPT_WHERE) => field(a, "id").int() == Some(id),
        _ => match v {
            Value::Obj(m) => m.iter().any(|(_, x)| holds(x, id)),
            Value::Arr(xs) => xs.iter().any(|x| holds(x, id)),
            _ => false,
        },
    }
}

/// Lowers a choice at `ins[at]` and every instruction after it.
pub(crate) fn run(
    ins: &[Value],
    at: usize,
    base: usize,
) -> Option<(usize, Result<Vec<Effect>, Refusal>)> {
    let inst = ins.get(at)?;
    let a = (kind(inst) == Some("Effect")).then(|| args(inst))?;
    let op = field(a, "operation");
    let all = ins.len() - at;
    let r = field(a, "result").int();
    match kind(op)? {
        "ChooseObjects" => Some((all, chosen(args(op), r, &ins[at + 1..], base))),
        "WithSelections" => Some((1, prepared(args(op), a, base))),
        _ => None,
    }
}

/// A `ChooseObjects` with result `r`, then `rest`.
fn chosen(x: &Value, r: Option<i64>, rest: &[Value], base: usize) -> Result<Vec<Effect>, Refusal> {
    let r = r.filter(|r| (0..STEPS).contains(r)).ok_or_else(|| shape("pick read"))?;
    let at_random = match field(x, "constraints").arr().unwrap_or(&[]) {
        [] => false,
        [c] if c.str() == Some("AtRandom") => true,
        [c, ..] => return Err(constraint(c)),
    };
    let from = field(x, "objects");
    let reads = Reads { r, prepared: false, id: i64::from(KEPT) + r, from };
    picked(field(x, "player"), (field(x, "count"), at_random), reads, rest, base)
}

fn constraint(c: &Value) -> Refusal {
    let k = c.str().or_else(|| c.obj().and_then(|m| m.first()).map(|(k, _)| k.as_str()));
    format!("SelectionConstraint::{}", k.unwrap_or("?"))
}

/// A `WithSelections`: each step's pick in order, then the action.
fn prepared(x: &Value, inst: &Value, base: usize) -> Result<Vec<Effect>, Refusal> {
    let steps = field(x, "steps").arr().unwrap_or(&[]);
    let action = node(
        "Effect",
        obj(vec![
            ("result", field(inst, "result").clone()),
            ("operation", field(x, "action").clone()),
        ]),
    );
    let since = crate::fields::mark();
    let out = steps_from(steps, 0, std::slice::from_ref(&action), base);
    if out.is_ok() {
        crate::fields::read_rewritten(since, field(x, "action"), field(args(&action), "operation"));
    }
    out
}

fn steps_from(
    steps: &[Value],
    i: i64,
    rest: &[Value],
    base: usize,
) -> Result<Vec<Effect>, Refusal> {
    let Some((step, later)) = steps.split_first() else {
        return instructions_at(rest, base);
    };
    if let Some(c) = field(step, "constraints").arr().and_then(<[Value]>::first) {
        return Err(constraint(c));
    }
    let chooser = field(step, "chooser");
    let you = node("AbilityController", Value::Null);
    let (by, at_random) = match (chooser.str(), chooser.get("Players")) {
        (Some("Chance"), _) => (&you, true),
        (_, Some(p)) if kind(p) == Some("One") => (args(p), false),
        (_, Some(_)) => return Err(shape("pick by several players")),
        _ => return Err(format!("SelectionChooser::{}", chooser.str().unwrap_or("?"))),
    };
    // Each step's own picks are marked in the steps after it and the action.
    let reads = Reads {
        r: field(step, "binding").int().ok_or_else(|| shape("pick read"))?,
        prepared: true,
        id: i64::from(KEPT) + STEPS + i,
        from: field(step, "objects"),
    };
    if later.is_empty() {
        return picked(by, (field(step, "count"), at_random), reads, rest, base);
    }
    Err(shape("pick in several steps"))
}

/// The pick and the instructions of `rest`, each read of it marked.
fn picked(
    by: &Value,
    (count, at_random): (&Value, bool),
    reads: Reads<'_>,
    rest: &[Value],
    base: usize,
) -> Result<Vec<Effect>, Refusal> {
    let whole = Value::Arr(rest.to_vec());
    let marked = reads.mark(&whole).unwrap_or(whole);
    if reads.left(&marked) {
        return Err(shape("pick read"));
    }
    // A pick nothing reads means a word of the text was lost.
    if !holds(&marked, reads.id) && !holds(&marked, reads.id + IDS) {
        return Err("Operation::ChooseObjects".into());
    }
    let by = player_ref(by)?;
    let from = lower_set(reads.from)?;
    // CR 201.4: inside a token's ability a card's name is read as the token's own, so a pick by
    // name would offer nothing.
    if by_name(reads.from) {
        return Err(shape("pick name"));
    }
    if !open(&from, by, at_random) {
        return Err(shape("pick set"));
    }
    let id = |n: i64| u8::try_from(n).map_err(|_| shape("pick read"));
    let (n, up_to) = counted(count)?;
    let mut out = vec![Effect::Pick(Box::new(Pick {
        by,
        from,
        n,
        up_to,
        at_random,
        keep: id(reads.id)?,
        rest: holds(&marked, reads.id + IDS).then(|| id(reads.id + IDS)).transpose()?,
    }))];
    let since = crate::fields::mark();
    let list = marked.arr().unwrap_or(&[]);
    out.extend(instructions_at(list, base + 1)?);
    for (o, n) in rest.iter().zip(list) {
        crate::fields::read_rewritten(since, o, n);
    }
    Ok(out)
}

/// How many are picked, and whether fewer may be (CR 609.3).
fn counted(c: &Value) -> Result<(Option<gx_ir::value::Value>, bool), Refusal> {
    if c.str() == Some("AnyNumber") {
        return Ok((None, true));
    }
    for (k, up_to) in [("UpTo", true), ("Exactly", false), ("AsManyAsCan", false)] {
        if let Some(n) = c.get(k).filter(|n| !null(Some(n))) {
            return Ok((Some(number(n)?), up_to));
        }
    }
    Err(shape("pick count"))
}

/// Whether the set `v` tests a card name.
fn by_name(v: &Value) -> bool {
    kind(v) == Some("Name")
        || match v {
            Value::Obj(m) => m.iter().any(|(_, x)| by_name(x)),
            Value::Arr(xs) => xs.iter().any(by_name),
            _ => false,
        }
}

/// Whether `by` can see every object of `s` to pick among them: no library, and
/// no hand but their own, unless nobody chooses.
fn open(s: &ObjSet, by: gx_ir::filter::PlayerRef, at_random: bool) -> bool {
    match s {
        ObjSet::Zone { zone: Zone::Library, .. } => false,
        ObjSet::Zone { zone: Zone::Hand, players, .. } => {
            at_random || *players == Some(PlayerSet::One(by))
        }
        ObjSet::Union(v) => v.iter().all(|s| open(s, by, at_random)),
        ObjSet::ChosenUpTo(_) | ObjSet::Found(_) | ObjSet::RunWord => false,
        _ => true,
    }
}
