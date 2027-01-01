//! `gx-front::lower::lanes::held_ref`: the object a delayed trigger's body
//! names, kept from the ability that made the trigger (CR 603.7c, 400.7).
//!
//! | In the delayed body | Kept | Read in the body as |
//! |---|---|---|
//! | `One(Target)`, `Targets(i)` | `One(Target(i))` | `ObjSet::Held` |
//! | the union a word of several targets became | `Union` of one `Target` each | `ObjSet::Held` |
//! | `One(EventSubject)`, a block pair's other creature | `One(EventSubject)` | `ObjSet::Held` |
//! | `One(AttachedToCurrentOrLastKnown(Source))` | `One(AttachedToSourceLki)` | `ObjSet::Held` |
//! | permanents that are "that creature" or the source | `Union` of the two | `ObjSet::Held` |
//! | the same object named by a member (`object`, `source`) or inside `ControllerOf` or `SameObject`, when it is the only object kept | the same | `ObjRef::EventSubject`: the trigger's group is what it holds |
//! | the event's object of a trigger on the source's own event, in a body [`keep`] does not take | nothing | the source |
//!
//! What the body makes itself (a `result` of one of its own instructions) is not
//! the creating ability's and stays as it is ([`own_results`]).
//!
//! Design: [08-triggers.md](../../../../../docs/hld/08-triggers.md).

use super::Hooks;
use super::m1p_delayed::{HELD_SET, OUTER};
use crate::json::Value;
use crate::lower::filter::{obj_ref, target_index};
use crate::lower::{args, evsubj, kind};
use gx_ir::filter::{ObjRef, ObjSet};

/// This lane answers no hook: `m1p_delayed` asks it.
pub const HOOKS: Hooks = Hooks::NONE;

/// A node of kind `k` with no arguments.
fn bare(k: &str) -> Value {
    Value::Obj(vec![("kind".to_owned(), Value::Str(k.to_owned()))])
}

/// The object of the creating ability `v` names: a target, or the one object its
/// event is about.
fn outer_object(v: &Value) -> Option<ObjRef> {
    match kind(v)? {
        "Target" => target_index(args(v)).ok().map(ObjRef::Target),
        "EventSubject" => Some(ObjRef::EventSubject),
        // CR 509.3d: "that creature" of a block pair is the pair row's subject.
        "BlockPair" => obj_ref(v).ok().filter(|o| *o == ObjRef::EventSubject),
        // CR 608.2h: what the source was attached to as it left.
        "AttachedToCurrentOrLastKnown" => obj_ref(v).ok().filter(|o| *o == ObjRef::AttachedToSourceLki),
        _ => None,
    }
}

/// The objects the set `v` names, when each is one [`outer_object`] or the source
/// beside one: the whole node is then what the trigger holds.
fn outer_set(v: &Value) -> Option<Vec<ObjRef>> {
    match kind(v)? {
        "One" => outer_object(args(v)).map(|o| vec![o]),
        // An "up to one target" word: the lanes before this one leave a word of one
        // place as it is and spread or mark any other.
        "Targets" if v.get(crate::lower::xrun::RUN).is_none() => {
            u8::try_from(args(v).int()?).ok().map(|i| vec![ObjRef::Target(i)])
        }
        "Union" => {
            let mut out = Vec::new();
            for x in args(v).arr()? {
                out.extend(outer_set(x)?);
            }
            (!out.is_empty()).then_some(out)
        }
        "Zone" => either(args(v)),
        _ => None,
    }
}

/// "That creature and this one" on the battlefield: the permanents that are the
/// same object as one of two, the source and an [`outer_object`].
fn either(zone: &Value) -> Option<Vec<ObjRef>> {
    let shared = zone.get("scope")?.get("Shared").and_then(Value::str);
    let f = zone.get("filter")?;
    if kind(zone) != Some("Permanent") || shared != Some("Battlefield") || kind(f) != Some("AnyOf") {
        return None;
    }
    let mut out = Vec::new();
    for x in args(f).arr()? {
        if kind(x) != Some("SameObject") {
            return None;
        }
        out.push(match kind(args(x)) {
            Some("Source") => ObjRef::Source,
            _ => outer_object(args(x))?,
        });
    }
    (out.len() == 2 && out.contains(&ObjRef::Source) && out.iter().any(|o| *o != ObjRef::Source)).then_some(out)
}

/// The `result` ids of the instructions in `body`: what they make is its own.
pub(super) fn own_results(body: &Value) -> Vec<i64> {
    fn walk(v: &Value, out: &mut Vec<i64>) {
        match v {
            Value::Arr(xs) => xs.iter().for_each(|x| walk(x, out)),
            Value::Obj(m) => {
                if kind(v) == Some("Effect") {
                    out.extend(args(v).get("result").and_then(Value::int));
                }
                m.iter().for_each(|(_, x)| walk(x, out));
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(body, &mut out);
    out
}

/// Whether the node `v` reads the result of an instruction in `own`.
pub(super) fn reads_own(v: &Value, own: &[i64]) -> bool {
    let id = match kind(v) {
        Some("Transition" | "Result") => args(v).get("result").and_then(Value::int),
        Some("Created") => args(v).int(),
        Some("BoundValue") => args(v).int(),
        _ => None,
    };
    id.is_some_and(|i| own.contains(&i))
}

/// The result ids of the instructions of `body` that put what the trigger holds
/// onto the battlefield.
fn returns(body: &Value) -> Vec<i64> {
    let ins = body.get("instructions").and_then(Value::arr).unwrap_or(&[]);
    ins.iter()
        .filter_map(|x| {
            let op = args(x).get("operation")?;
            let m = args(op);
            (kind(op) == Some("Move")
                && m.get("destination")?.get("Battlefield").is_some()
                && kind(m.get("objects")?) == Some(HELD_SET))
            .then(|| args(x).get("result")?.int())?
        })
        .collect()
}

/// `v` with "those creatures" after a return of what the trigger holds read as
/// the objects the return made (CR 400.7, 608.2c): the release names them by the
/// first one, `Result { index: 0 }`.
fn made(v: &Value, back: &[i64]) -> Value {
    if kind(v) == Some("One") && kind(args(v)) == Some("Result") && reads_own(args(v), back) {
        let after = args(args(v)).get("phase").and_then(Value::str) == Some("After");
        // Wrong engine (scenario mutant): what the return made is the source.
        if after && crate::toggle::on("held-return-made-the-source") {
            return Value::Obj(vec![("kind".to_owned(), Value::Str("One".to_owned())), ("args".to_owned(), bare("Source"))]);
        }
        if let Some(r) = args(args(v)).get("result").filter(|_| after) {
            return Value::Obj(vec![
                ("kind".to_owned(), Value::Str("Created".to_owned())),
                ("args".to_owned(), r.clone()),
            ]);
        }
    }
    match v {
        Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), made(x, back))).collect()),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| made(x, back)).collect()),
        other => other.clone(),
    }
}

/// The body of a held trigger with what its own return made read as a set
/// ([`made`]); unchanged when it returns nothing a later instruction names.
pub(super) fn returned(body: Value) -> Value {
    let back = returns(&body);
    if back.is_empty() { body } else { made(&body, &back) }
}

/// Builds `Compare(CountObjects(Transition(After, r)) > 0)` for a rewritten delayed sacrifice.
fn did_sacrifice(r: i64) -> Value {
    let node = |k: &str, a: Value| {
        Value::Obj(vec![
            ("kind".to_owned(), Value::Str(k.into())),
            ("args".to_owned(), a),
        ])
    };
    let obj = |m: Vec<(&str, Value)>| Value::Obj(m.into_iter().map(|(k, v)| (k.to_owned(), v)).collect());
    let moved = node(
        "Transition",
        obj(vec![
            ("phase", Value::Str("After".into())),
            ("result", Value::Int(r)),
        ]),
    );
    node(
        "Compare",
        obj(vec![
            ("left", node("CountObjects", moved)),
            (
                "test",
                node(
                    "Compare",
                    obj(vec![
                        ("comparison", Value::Str("Greater".into())),
                        ("value", node("Constant", Value::Int(0))),
                    ]),
                ),
            ),
        ]),
    )
}

/// Rewrites a delayed body of `[PayCost(optional: false, Sacrifice(choose: null, outer_set)), If(PaymentChosen(r), then, empty)]`
/// into a plain `Sacrifice` followed by `If(CountObjects(Transition(After, r)) > 0, then)` (CR 701.21a, 608.2c).
pub(super) fn sacrifice_if(body: &Value) -> Option<Value> {
    let [first, second] = body.get("instructions")?.arr()? else {
        return None;
    };
    let op = (kind(first) == Some("Effect") && kind(second) == Some("If"))
        .then(|| args(first).get("operation"))??;
    let pa = (kind(op) == Some("PayCost")).then(|| args(op))?;
    if pa.get("optional") != Some(&Value::Bool(false)) {
        return None;
    }
    let [part] = pa.get("cost")?.get("parts")?.arr()? else {
        return None;
    };
    let sac = part.get("Sacrifice")?;
    if !matches!(sac.get("choose"), None | Some(Value::Null)) {
        return None;
    }
    let objs = sac.get("objects")?;
    outer_set(objs)?;
    let r = args(first).get("result")?.int()?;
    let sa = args(second);
    let cond = sa.get("condition")?;
    if kind(cond) != Some("PaymentChosen") || args(cond).int() != Some(r) {
        return None;
    }
    let otherwise = sa
        .get("otherwise")
        .and_then(|o| o.get("instructions"))
        .and_then(Value::arr);
    if !otherwise.is_none_or(<[Value]>::is_empty) {
        return None;
    }
    let node = |k: &str, a: Value| {
        Value::Obj(vec![
            ("kind".to_owned(), Value::Str(k.into())),
            ("args".to_owned(), a),
        ])
    };
    let obj = |m: Vec<(&str, Value)>| Value::Obj(m.into_iter().map(|(k, v)| (k.to_owned(), v)).collect());
    let sac_op = node(
        "Sacrifice",
        obj(vec![
            ("choose", Value::Null),
            ("objects", objs.clone()),
            ("players", node("One", pa.get("player")?.clone())),
        ]),
    );
    let mut out = vec![node(
        "Effect",
        obj(vec![("operation", sac_op), ("result", Value::Int(r))]),
    )];
    // Wrong lowering (scenario mutant): drops the "if you/they do" guard so the follow-up runs
    // even when the held creature was not sacrificed (CR 701.21a, 608.2c).
    if crate::toggle::on("held-sacrifice-if-dropped") {
        out.extend(sa.get("then")?.get("instructions")?.arr()?.iter().cloned());
    } else {
        out.push(node(
            "If",
            obj(vec![
                ("condition", did_sacrifice(r)),
                ("otherwise", obj(vec![("instructions", Value::Arr(vec![]))])),
                ("then", sa.get("then")?.clone()),
            ]),
        ));
    }
    Some(obj(vec![("instructions", Value::Arr(out))]))
}

/// Whether `v` holds a payment or adds mana: a delayed trigger that keeps an object
/// for one is not lowered.
pub(super) fn pays(v: &Value) -> bool {
    match v {
        Value::Obj(m) => matches!(kind(v), Some("PayCost" | "AddMana")) || m.iter().any(|(_, x)| pays(x)),
        Value::Arr(xs) => xs.iter().any(pays),
        _ => false,
    }
}

/// What a walk of a delayed body found: the objects of its sets and whether some
/// member names the object by itself.
#[derive(Default)]
struct Found {
    set: Option<Vec<ObjRef>>,
    alone: bool,
}

impl Found {
    /// Notes the set `xs`; `false` when the body also names another one.
    fn note(&mut self, xs: Vec<ObjRef>) -> bool {
        self.set.get_or_insert_with(|| xs.clone()) == &xs
    }
}

/// `v` with each reference to the creating ability's object replaced; `at` says
/// `v` stands where one object is named.
fn walk(v: &Value, at: bool, own: &[i64], found: &mut Found) -> Option<Value> {
    if let Some(xs) = outer_set(v) {
        return found.note(xs).then(|| bare(HELD_SET));
    }
    if at && let Some(o) = outer_object(v) {
        found.alone = true;
        // Wrong engine (scenario mutant): the source stands for the object held.
        let read = if crate::toggle::on("held-object-is-the-source") { "Source" } else { "EventSubject" };
        return found.note(vec![o]).then(|| bare(read));
    }
    match v {
        Value::Arr(xs) => xs.iter().map(|x| walk(x, false, own, found)).collect::<Option<Vec<_>>>().map(Value::Arr),
        Value::Obj(m) => {
            if reads_own(v, own) {
                return Some(v.clone());
            }
            if kind(v).is_some_and(|k| OUTER.contains(&k)) {
                return None;
            }
            let inner = matches!(kind(v), Some("ControllerOf" | "SameObject"));
            m.iter()
                .map(|(k, x)| {
                    let one = matches!(k.as_str(), "object" | "source") || (inner && k == "args");
                    Some((k.clone(), walk(x, one, own, found)?))
                })
                .collect::<Option<Vec<_>>>()
                .map(Value::Obj)
        }
        other => Some(other.clone()),
    }
}

/// The delayed `body` with what it names of the creating ability read from what
/// the trigger holds, that set, and whether the body also names the one object by
/// itself (CR 603.7c); `None` for a body that names anything else of that ability.
pub(super) fn keep(body: &Value) -> Option<(Value, ObjSet, bool)> {
    let mut found = Found::default();
    let new = walk(body, false, &own_results(body), &mut found)?;
    let xs = found.set?;
    match xs.as_slice() {
        [one] => Some((new, ObjSet::One(*one), found.alone)),
        // CR 608.2c: "it" is one object, so a set of several is read as a set only.
        _ if found.alone => None,
        _ => Some((new, ObjSet::Union(xs.into_iter().map(ObjSet::One).collect()), false)),
    }
}

/// `body` with the event's object read as the source, inside a trigger on the
/// source's own event: the delayed trigger has the same source (CR 603.7d), so it
/// needs to hold nothing.
pub(super) fn as_source(body: &Value) -> Option<Value> {
    fn go(v: &Value) -> Value {
        match v {
            Value::Obj(_) if kind(v) == Some("EventSubject") => bare("Source"),
            Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), go(x))).collect()),
            Value::Arr(xs) => Value::Arr(xs.iter().map(go).collect()),
            other => other.clone(),
        }
    }
    evsubj::own_event().then(|| go(body)).filter(|b| b != body)
}
