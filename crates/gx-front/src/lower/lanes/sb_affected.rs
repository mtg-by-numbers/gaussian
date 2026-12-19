//! `gx-front::lower::lanes::sb_affected`: "those creatures" after an effect on a
//! set (CR 608.2c, 611.2c, 701.26b), a reason the single-blocker census ranked
//! (sb-run7).
//!
//! A first instruction on a plain set (an effect, a goad or a tap) and a later
//! one that names its result: an untap, an effect on `Affected` or a goad of it.
//! "Creatures target player controls get +2/+2 until end of turn. Untap them."
//! The second's set is the first's, read again as it resolves (CR 608.2c): the
//! same group only while nothing moves anyone in or out of it, so the first's
//! filter goes through an allow list ([`filter_stable`]: types, colours, tokens,
//! and a controller only when no control is taken). A control change under a
//! filter that names a controller or a size, a union, a reference to another
//! instruction and an instruction between that is not itself such a reading keep
//! the `ObjectSet::Affected` refusal. The effect read again is always a
//! snapshot, also when the card writes it as live: "those creatures" is a fixed
//! group (CR 611.2c). The kind is exempted only inside an ability whose every
//! `Affected` is such a reading ([`exempt`]).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::Hooks;
use crate::json::Value;
use crate::lower::ability::effects_of;
use crate::lower::filter::set;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::effect::Effect;

/// The parser kinds this lane lowers: none; `ObjectSet::Affected` is
/// [`exempt`]ed inside the readings of [`again`] only.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: the census exemption (the readings are matched in
/// [`again`], asked from `lanes::m1_t15::pair`).
pub const HOOKS: Hooks = Hooks {
    exempt: Some(exempt),
    ..Hooks::NONE
};

fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Which second instruction reads the set again.
#[derive(Clone, Copy, PartialEq)]
enum Read {
    Untap,
    Effect,
    Goad,
}

/// `Affected(r)`'s result number, when `v` is that reference.
fn affected(v: &Value) -> Option<i64> {
    (kind(v) == Some("Affected"))
        .then(|| args(v).int())
        .flatten()
}

/// The reading `inst` makes of an earlier instruction's set: what it reads
/// and the result number it names.
fn read_of(inst: &Value) -> Option<(Read, i64)> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let op = at(args(inst), "operation");
    let o = args(op);
    match kind(op) {
        Some("SetTapped") if matches!(at(o, "tapped"), Value::Bool(false)) => {
            Some((Read::Untap, affected(at(o, "objects"))?))
        }
        Some("CreateContinuousEffect") => {
            Some((Read::Effect, affected(at(at(o, "affected"), "Objects"))?))
        }
        Some("KeywordEach") if at(at(o, "action"), "Goad").obj().is_some() => {
            Some((Read::Goad, affected(at(o, "objects"))?))
        }
        _ => None,
    }
}

/// What a change may take from or give to a member it changes, so that a filter
/// reading it no longer names the same group: card types (and supertypes),
/// subtypes, colours. A change that only adds keeps a positive test true.
const TYPES: u8 = 1;
const SUBTYPES: u8 = 2;
const COLOURS: u8 = 4;

/// Which tests the changes `cs` of an effect may flip (CR 613.1d, 613.1e): a
/// type, subtype or colour set or replaced; an addition touches none.
fn touched(cs: Option<&[Value]>) -> u8 {
    let adds = |a: &Value| a.str() == Some("Add");
    cs.unwrap_or(&[]).iter().fold(0, |t, c| {
        let a = args(c);
        t | match kind(c) {
            Some("SetCardTypes" | "ReplaceCardTypes") => TYPES,
            Some("Subtypes") if a.get("Add").is_none() => SUBTYPES,
            Some("AllCreatureTypes") => SUBTYPES,
            Some("Colors") if !adds(a.get("mode").unwrap_or(&Value::Null)) => COLOURS,
            _ => 0,
        }
    })
}

/// The allow list over the parser's filter kinds: only tests an instruction of
/// this lane cannot change (CR 205, 202.2, 111.1: type, supertype, subtype,
/// colour, token), and a controller (CR 108.4) only when `controls` is false.
fn filter_stable(v: &Value, controls: bool, touched: u8) -> bool {
    match kind(v) {
        Some("AllOf") => args(v).arr().is_some_and(|xs| {
            !xs.is_empty() && xs.iter().all(|x| filter_stable(x, controls, touched))
        }),
        Some("CardType" | "Supertype") => args(v).str().is_some() && touched & TYPES == 0,
        Some("Subtype") => args(v).str().is_some() && touched & SUBTYPES == 0,
        Some("Color") => args(v).str().is_some() && touched & COLOURS == 0,
        Some("Token") => true,
        Some("ControlledBy") => !controls,
        _ => false,
    }
}

/// Whether the objects `v`, read again after instructions that change control
/// when `controls`, are the same ones: one reference, or a battlefield set
/// under [`filter_stable`].
fn stable(v: &Value, controls: bool, touched: u8) -> bool {
    match kind(v) {
        Some("Targets" | "One") => true,
        Some("Zone") => {
            let z = args(v);
            at(z, "kind").str() == Some("Permanent")
                && at(z, "scope").obj().is_some_and(
                    |m| matches!(m, [(k, s)] if k == "Shared" && s.str() == Some("Battlefield")),
                )
                && filter_stable(at(z, "filter"), controls, touched)
        }
        _ => false,
    }
}

/// The changes of a `CreateContinuousEffect`, if it has them.
fn changes(o: &Value) -> Option<&[Value]> {
    at(o, "changes").arr()
}

/// Whether the changes of a `CreateContinuousEffect` take control.
fn moves(o: &Value) -> bool {
    changes(o).is_some_and(|cs| {
        cs.iter()
            .any(|c| matches!(kind(c), Some("SetController" | "SetControllerOf")))
    })
}

/// The plain set the instruction `inst` (the first) acts on, when it is one
/// whose members that instruction does not move. An untap read keeps what
/// it always accepted of an effect with no change of control (any filter).
fn first_set(inst: &Value, untap: bool) -> Option<&Value> {
    let op = at(args(inst), "operation");
    let o = args(op);
    match kind(op)? {
        "CreateContinuousEffect" => {
            let objects = at(at(o, "affected"), "Objects");
            let ctl = moves(o);
            let t = touched(changes(o));
            let ok = if ctl || t != 0 || !untap {
                stable(objects, ctl, t)
            } else {
                kind(objects) != Some("Union") && !objects.is_null()
            };
            ok.then_some(objects)
        }
        "KeywordEach" if at(at(o, "action"), "Goad").obj().is_some() => {
            let objects = at(o, "objects");
            stable(objects, false, 0).then_some(objects)
        }
        "SetTapped" => {
            let objects = at(o, "objects");
            stable(objects, false, 0).then_some(objects)
        }
        _ => None,
    }
}

/// The reading `ins[at_]` makes and the set it reads again, when the instruction
/// that numbered it is a first that keeps its set, and nothing but readings of
/// the same result lies between the two.
fn source(ins: &[Value], at_: usize) -> Option<(Read, &Value)> {
    let (read, r) = read_of(ins.get(at_)?)?;
    let first = ins[..at_]
        .iter()
        .position(|i| kind(i) == Some("Effect") && at(args(i), "result").int() == Some(r))?;
    if ins[first + 1..at_]
        .iter()
        .any(|i| read_of(i).is_none_or(|(_, q)| q != r))
    {
        return None;
    }
    let objects = first_set(&ins[first], read == Read::Untap)?;
    // A second that takes control too moves the set for any later reading.
    let o = args(at(args(&ins[at_]), "operation"));
    let t = touched(changes(o));
    (!(read == Read::Effect && (moves(o) || t != 0)) || stable(objects, moves(o), t))
        .then_some((read, objects))
}

/// A node of kind `k` with the arguments `a`, member `key` replaced by `v` and,
/// when `snapshot`, the evaluation made a snapshot.
fn with(k: &str, a: &Value, key: &str, v: Value, snapshot: bool) -> Value {
    let Value::Obj(kv) = a else {
        return Value::Null;
    };
    let kv = kv
        .iter()
        .map(|(n, x)| {
            if n == key {
                (n.clone(), v.clone())
            } else if snapshot && n == "evaluation" {
                (n.clone(), Value::Str("Snapshot".to_owned()))
            } else {
                (n.clone(), x.clone())
            }
        })
        .collect();
    Value::Obj(vec![
        ("kind".to_owned(), Value::Str(k.to_owned())),
        ("args".to_owned(), Value::Obj(kv)),
    ])
}

/// Lowers the instruction at `ins[at_]` when it reads again the set of an
/// earlier one: an untap, an effect over "those creatures" or a goad of them.
/// `None` for any other instruction.
pub(crate) fn again(ins: &[Value], at_: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    let (read, objects) = source(ins, at_)?;
    let o = args(at(args(&ins[at_]), "operation"));
    let one = |v: Vec<Effect>| match <[Effect; 1]>::try_from(v) {
        Ok([e]) => Ok(e),
        Err(_) => Err(shape("those creatures")),
    };
    let lowered = match read {
        Read::Untap => set(objects).map(Effect::Untap),
        // "Those creatures" is a fixed group whether the card writes the
        // effect as a snapshot or live on its objects (CR 611.2c); a fully
        // live effect, or none, is not this reading.
        Read::Effect if !matches!(
            at(o, "evaluation").str(),
            Some("Snapshot" | "LiveObjects")
        ) =>
        {
            Err(shape("those creatures evaluation"))
        }
        Read::Effect => {
            let obj = Value::Obj(vec![("Objects".to_owned(), objects.clone())]);
            // Wrong on purpose under a mutant: the effect keeps the evaluation the card
            // writes, so a rules-only one over the set is live (CR 611.2c).
            let snapshot = !crate::toggle::on("those-creatures-read-live");
            let node = with("CreateContinuousEffect", o, "affected", obj, snapshot);
            effects_of(&node).and_then(one)
        }
        Read::Goad => {
            let node = with("KeywordEach", o, "objects", objects.clone(), false);
            super::goad::each(args(&node)).and_then(one)
        }
    };
    Some((1, lowered))
}

/// Whether every `Affected` set in ability `a` is a reading [`again`] lowers.
fn exempt(a: &Value, k: &str) -> bool {
    k == "ObjectSet::Affected" && {
        let mut n = [0; 2];
        tally(a, &mut n);
        n[0] > 0 && n[0] == n[1]
    }
}

/// Counts the `Affected` references under `v` (`n[0]`) and the instructions
/// that are a reading [`again`] lowers (`n[1]`).
fn tally(v: &Value, n: &mut [usize; 2]) {
    match v {
        Value::Arr(xs) => {
            for (i, x) in xs.iter().enumerate() {
                n[1] += usize::from(source(xs, i).is_some());
                tally(x, n);
            }
        }
        Value::Obj(kv) => {
            n[0] += usize::from(kind(v) == Some("Affected"));
            kv.iter().for_each(|(_, x)| tally(x, n));
        }
        _ => {}
    }
}
