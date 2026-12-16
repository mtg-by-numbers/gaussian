//! `gx-front::lower::lanes::piles`: "reveal the top N cards of your library. An opponent
//! separates those cards into two piles. Put one pile into your hand and the other on the
//! bottom of your library in any order" (CR 700.3, 701.20a, 401.4).
//!
//! | Instructions | Lowers to |
//! |---|---|
//! | `Reveal(Take(N, Top, your library))`, `SeparatePiles(you, the revealed cards, one of your opponents)`, `Move(the pile chosen -> your hand)`, then `ReorderLibrary(you, Bottom, Chosen, the revealed cards but the pile moved)` | `Library::RevealPiles { player: You, n: N, rest: BottomChosen }` |
//! | the same, then `Move(the revealed cards but the pile moved -> their owner's graveyard)` | `Library::RevealPiles { player: You, n: N, rest: Graveyard }` |
//! | the same two with `SeparatePiles(one of your opponents choosing, the revealed cards, you separating)` | `Library::RevealPilesChosen { player: You, n: N, rest }` |
//!
//! A chain is found in an ability's instruction lists at any depth by rewriting a copy (as
//! `attach_any` does): the four become one operation of this lane's own, `GxPiles`, which the
//! `effect` hook lowers. The kinds of the chain are exempted only inside an ability holding it.
//! Any other shape keeps its refusals.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::ability as lower_ability;
use crate::lower::{args, kind, shape};
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerRef;
use gx_ir::library::{Library, Rest};

/// The parser kinds this lane lowers everywhere: none (the chain lowers only whole).
pub const KINDS: &[&str] = &[];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The synthetic operation a matched chain becomes.
const OP: &str = "GxPiles";

/// The kinds a matched chain is exempted for.
const KINDS_OF: [&str; 8] = [
    "Operation::Reveal",
    "Operation::SeparatePiles",
    "Operation::ReorderLibrary",
    "ObjectSet::Observed",
    "ObjectSet::Difference",
    "PlayerRef::OneOf",
    "CardOrder::Chosen",
    "SequenceEnd::Bottom",
];

pub(super) fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

pub(super) fn obj(members: Vec<(&str, Value)>) -> Value {
    Value::Obj(members.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}

/// `(result, operation kind, operation arguments)` of an `Effect` instruction.
pub(super) fn effect_op(inst: &Value) -> Option<(Option<i64>, &str, &Value)> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = field(a, "operation");
    Some((a.get("result").and_then(Value::int), kind(op)?, args(op)))
}

pub(super) fn is_you(v: &Value) -> bool {
    kind(v) == Some("AbilityController")
}

/// Whether `v` is `Observed(r)` read in the library.
fn observed_in_library(v: &Value, r: i64) -> bool {
    kind(v) == Some("InZone")
        && field(args(v), "zone").str() == Some("Library")
        && kind(field(args(v), "objects")) == Some("Observed")
        && field(args(v), "objects").get("args").and_then(Value::int) == Some(r)
}

/// `(result, N)` of a `Reveal` of the top `N` cards of your library.
fn revealed(inst: &Value) -> Option<(i64, i64)> {
    let (Some(rev), "Reveal", ra) = effect_op(inst)? else {
        return None;
    };
    let take = field(ra, "objects");
    let zone = field(args(take), "objects");
    let scope = field(field(args(zone), "scope"), "Players");
    (kind(take) == Some("Take")
        && field(args(take), "from").str() == Some("Top")
        && kind(field(args(take), "count")) == Some("Constant")
        && kind(zone) == Some("Zone")
        && kind(field(args(zone), "filter")) == Some("Any")
        && field(scope, "zone").str() == Some("Library")
        && kind(field(scope, "players")) == Some("One")
        && is_you(args(field(scope, "players"))))
    .then(|| args(field(args(take), "count")).int())
    .flatten()
    .map(|n| (rev, n))
}

/// Whether `v` is one of your opponents.
pub(super) fn is_opponent(v: &Value) -> bool {
    kind(v) == Some("OneOf")
        && kind(args(v)) == Some("OpponentsOf")
        && is_you(field(args(v), "args"))
}

/// The result of a `SeparatePiles` of the cards revealed by `rev`, and whether an opponent
/// chooses the pile (you separating) or you choose it (one of your opponents separating).
fn separated(inst: &Value, rev: i64) -> Option<(i64, bool)> {
    let (Some(sep), "SeparatePiles", sa) = effect_op(inst)? else {
        return None;
    };
    let (who, by) = (field(sa, "separator"), field(sa, "chooser"));
    let opponent_chooses = is_you(who) && is_opponent(by);
    ((opponent_chooses || (is_you(by) && is_opponent(who)))
        && observed_in_library(field(sa, "objects"), rev)
        && matches!(field(sa, "visibility"), Value::Null))
    .then_some((sep, opponent_chooses))
}

/// The result of a `Move` of the chosen pile `sep` to its owner's hand.
fn to_hand(inst: &Value, sep: i64) -> Option<i64> {
    let (Some(mv), "Move", ma) = effect_op(inst)? else {
        return None;
    };
    let hand = field(field(ma, "destination"), "OwnersHand").get("states").is_some();
    let objects = field(ma, "objects");
    (hand && kind(objects) == Some("Selected") && args(objects).int() == Some(sep)).then_some(mv)
}

/// Whether `set` is the cards revealed by `rev` less the pile moved by `mv`, in the library.
fn left_over(set: &Value, rev: i64, mv: i64) -> bool {
    let diff = field(args(set), "objects");
    let gone = field(args(diff), "excluding");
    kind(set) == Some("InZone")
        && field(args(set), "zone").str() == Some("Library")
        && kind(diff) == Some("Difference")
        && kind(field(args(diff), "objects")) == Some("Observed")
        && args(field(args(diff), "objects")).int() == Some(rev)
        && kind(gone) == Some("Union")
        && matches!(args(gone).arr(), Some([m]) if kind(m) == Some("Transition")
            && field(args(m), "result").int() == Some(mv)
            && field(args(m), "phase").str() == Some("Before"))
}

/// Where the cards not taken go, by the instruction after the move to the hand.
fn rest_of(inst: &Value, rev: i64, mv: i64) -> Option<&'static str> {
    let (_, op, oa) = effect_op(inst)?;
    let objects = field(oa, "objects");
    match op {
        "ReorderLibrary"
            if is_you(field(oa, "chooser"))
                && is_you(field(oa, "library_owner"))
                && field(oa, "end").str() == Some("Bottom")
                && field(oa, "order").str() == Some("Chosen") =>
        {
            left_over(objects, rev, mv).then_some("BottomChosen")
        }
        "Move"
            if field(field(oa, "destination"), "OwnersGraveyard").get("states").is_some()
                && field(oa, "qualifiers").arr().is_some_and(<[_]>::is_empty) =>
        {
            left_over(objects, rev, mv).then_some("Graveyard")
        }
        _ => None,
    }
}

/// The count and rest of the chain at `ins[at]`: the `Reveal` of the top `N` of your library,
/// the separation, the move of the chosen pile to your hand and the disposal of the other.
fn matched(ins: &[Value], at: usize) -> Option<(i64, &'static str, bool)> {
    let (rev, n) = revealed(ins.get(at)?)?;
    let (sep, opponent_chooses) = separated(ins.get(at + 1)?, rev)?;
    let mv = to_hand(ins.get(at + 2)?, sep)?;
    Some((n, rest_of(ins.get(at + 3)?, rev, mv)?, opponent_chooses))
}

/// An instruction array with its matched chains replaced; `None` when none matched.
fn rewrite(ins: &[Value]) -> Option<Vec<Value>> {
    let mut out = Vec::with_capacity(ins.len());
    let mut found = false;
    let mut i = 0;
    while i < ins.len() {
        if let Some((n, rest, opponent_chooses)) = matched(ins, i) {
            let op = obj(vec![
                ("kind", Value::Str(OP.into())),
                (
                    "args",
                    obj(vec![
                        ("count", Value::Int(n)),
                        ("rest", Value::Str(rest.into())),
                        ("opponent_chooses", Value::Bool(opponent_chooses)),
                    ]),
                ),
            ]);
            let a = obj(vec![("result", Value::Int(0xffff_ffff)), ("operation", op)]);
            out.push(obj(vec![("kind", Value::Str("Effect".into())), ("args", a)]));
            found = true;
            i += 4;
        } else {
            out.push(ins[i].clone());
            i += 1;
        }
    }
    found.then_some(out)
}

/// `v` with every `instructions` array (at any depth) rewritten; `None` when nothing matched.
fn walk(v: &Value) -> Option<Value> {
    walk_by(v, rewrite)
}

/// [`walk`] with the rewrite of an instruction array another lane's.
pub(super) fn walk_by(v: &Value, rw: fn(&[Value]) -> Option<Vec<Value>>) -> Option<Value> {
    match v {
        Value::Obj(m) => {
            let mut out = m.clone();
            let mut changed = false;
            for (k, x) in &mut out {
                let inner = walk_by(x, rw);
                let base = inner.as_ref().unwrap_or(x);
                let again = (k == "instructions")
                    .then(|| base.arr())
                    .flatten()
                    .and_then(rw);
                if let Some(new) = again {
                    *x = Value::Arr(new);
                    changed = true;
                } else if let Some(new) = inner {
                    *x = new;
                    changed = true;
                }
            }
            changed.then_some(Value::Obj(out))
        }
        Value::Arr(xs) => {
            let mut out = xs.clone();
            let mut changed = false;
            for x in &mut out {
                if let Some(new) = walk_by(x, rw) {
                    *x = new;
                    changed = true;
                }
            }
            changed.then_some(Value::Arr(out))
        }
        _ => None,
    }
}

/// An ability holding the chain, lowered from a copy with the synthetic operation; `None` else.
fn ability(a: &Value) -> Answer<Ability> {
    Some(lower_ability(&walk(a)?))
}

/// Whether kind `k` inside ability `a` is lowered by a chain this lane matched there.
fn exempt(a: &Value, k: &str) -> bool {
    KINDS_OF.contains(&k) && walk(a).is_some()
}

/// The synthetic operation's `Library::RevealPiles`.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k != OP {
        return None;
    }
    let rest = match field(a, "rest").str() {
        Some("Graveyard") => Rest::Graveyard,
        _ => Rest::BottomChosen,
    };
    let opponent_chooses = matches!(field(a, "opponent_chooses"), Value::Bool(true));
    Some(
        u8::try_from(field(a, "count").int().unwrap_or(-1))
            .map_err(|_| shape("piles count"))
            .map(|n| {
                Effect::Library(Box::new(if opponent_chooses {
                    Library::RevealPilesChosen {
                        player: PlayerRef::You,
                        n,
                        rest,
                    }
                } else {
                    Library::RevealPiles {
                        player: PlayerRef::You,
                        n,
                        rest,
                    }
                }))
            }),
    )
}
