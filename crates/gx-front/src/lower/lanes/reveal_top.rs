//! `gx-front::lower::lanes::reveal_top`: "reveal the top card of your library",
//! then act on it by what it is (CR 701.20a, 701.20b, 608.2c, 608.2h).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `Reveal { Take { count 1, from Top, Any card of one player's library } }` with result `r`, read later | `Library::RevealTop { player, n: 1 }` | 701.20a |
//! | `Matching { filter, Observed(r) }` | `ObjSet::MovedWhere(i, filter)`, `i` the reveal's effect index | 608.2c |
//! | `Observed(r)` as a `Move`'s objects | `ObjSet::Moved(i)` | 608.2c, 400.7 |
//! | `ObjectProperty { CurrentOrLastKnown, p, Query { index 0, Observed(r) } }` | `Expr::Sum(p, Moved(i))` (`arith`) | 608.2h, 202.3 |
//! | `PlayCards { cards: the revealed card (`InZone(Library)` of it, or the top card again), free, up to one, cast_filter: mana value at most n }` | `PlayCards { set: MovedWhere(i, ManaValue <= n), free, count 1 }`: the filter is the cap of the cast, read as it is offered (`compile` peels it) | 118.9, 202.3, 608.2g, 608.2h |
//! | `PlayCards { cards: the revealed card, free, exactly one, no cast_filter }` (inside a "you may") | `PlayCards { set: Moved(i), free, count 1 }` | 118.9, 608.2g |
//! | `ChooseObjects { you, up to one, Matching { f, InZone(Library, Observed(r)) }, CanMoveTo d }` then `Move { Selected, d }` | `If(Count(MovedWhere(i, f)) >= 1) { Optional(Move(Moved(i), d)) }`: with at most one card revealed, the pick of up to one is a "you may" | 608.2d, 400.7 |
//! | `Matching { InSet(the top card again), Observed(r) }` ("if it is still on top") | `ObjSet::MovedWhere(i, Zone(Library))`: nothing between the reveal and the test but this lane's own reads and moves can bury the card | 701.20b, 400.7 |
//!
//! As `m1_thisway` does for a mill, the `ability` hook finds the reveal, lowers the
//! prefix before it to learn its effect index, and hands the shared lowering a copy
//! whose `Reveal` is a `RevealTop` and whose `Observed(r)` carry that index in a
//! `revealed` member, which the `set` hook reads. The move of the top card right
//! after the reveal is of the card revealed (CR 701.20b). A chain `library::look`
//! lowers, a second reveal, a reveal of more than one card, of a chosen name or
//! of a hand, and an `Observed(r)` anywhere else keep the refusals
//! `Operation::Reveal` and `ObjectSet::Observed` ([`exempt`] stays false).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::m1_thisway::{Swap, body_map_with, with};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::instructions;
use crate::lower::filter::{filter, player_set};
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::library::Library;
use gx_ir::play::PlayCards;
use gx_ir::value::Cmp;

/// The parser kinds this lane lowers: none globally ([`exempt`] decides per ability).
pub const KINDS: &[&str] = &[];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    set: Some(set),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The member a marked `Observed` carries: the reveal's effect index.
const REVEALED: &str = "revealed";
/// The member a marked `Matching`'s `Observed` carries when the test is "still the top card".
const TOP: &str = "top";
/// The operation kind a `Reveal` this lane takes is renamed to in the copy.
const OP: &str = "RevealTop";

/// An ability with a reveal this lane takes: lowered from a marked copy.
fn ability(a: &Value) -> Answer<Ability> {
    match copy(a) {
        // A copy with a reader left over cannot lower: `shown_set` reads more of them.
        Ok(Some(c)) if left(&c) => None,
        Ok(Some(c)) => Some(super::fold_credit::lowered(a, &c, super::fold_credit::pick)),
        Ok(None) => None,
        Err(e) => Some(Err(e)),
    }
}

/// The marked copy of ability `a`, `None` when it has no reveal this lane takes.
fn copy(a: &Value) -> Swap<Value> {
    body_map_with(a, &rewrite)
}

/// `RevealTop` of the player `a` names.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k == "PlayCards" && a.get("cards").is_some_and(|c| c.get(REVEALED).is_some()) {
        return Some(cast(a));
    }
    if k != OP {
        return None;
    }
    let who = a.get("players").unwrap_or(&Value::Null);
    Some(player_set(who).and_then(|p| match p {
        PlayerSet::One(player) => Ok(Effect::Library(Box::new(Library::RevealTop { player, n: 1 }))),
        _ => Err(shape("reveal top player")),
    }))
}

/// The cards of a marked reveal, with or without the test on them.
fn set(v: &Value) -> Answer<ObjSet> {
    match kind(v) {
        Some("Observed") if v.get(REVEALED).is_some() => Some(index(v).map(ObjSet::Moved)),
        Some("Matching") => {
            let o = args(v).get("objects").filter(|o| o.get(REVEALED).is_some())?;
            let f = args(v).get("filter").unwrap_or(&Value::Null);
            Some(index(o).and_then(|i| {
                // Wrong lowering (scenario mutant, CR 608.2c): the card's type test is dropped.
                // Wrong lowering (scenario mutant, CR 701.20b): "still on top" read as "the
                // library has a card", whatever became of the one revealed.
                if o.get(TOP).is_some() && crate::toggle::on("reveal-top-still-on-top-always") {
                    return Ok(ObjSet::Zone {
                        zone: Zone::Library,
                        players: Some(PlayerSet::One(PlayerRef::You)),
                        filter: Filter::Any,
                    });
                }
                let f = if crate::toggle::on("reveal-top-test-ignored") {
                    Filter::Any
                } else if o.get(TOP).is_some() {
                    still_on_top()
                } else {
                    filter(f)?
                };
                Ok(ObjSet::MovedWhere(i, Box::new(f)))
            }))
        }
        _ => None,
    }
}

/// "It is still on top of the library" (CR 701.20b): the revealed card is still in
/// the library (the lane admits nothing between that could bury it).
fn still_on_top() -> Filter {
    // Wrong lowering (scenario mutant, CR 701.20b): never on top.
    if crate::toggle::on("reveal-top-still-on-top-never") {
        return Filter::Not(Box::new(Filter::Zone(Zone::Library)));
    }
    Filter::Zone(Zone::Library)
}

/// `PlayCards` of the revealed card: free, with a cap on the spell's mana value
/// when "up to one" (CR 118.9, 202.3, 608.2g). Any other terms refuse.
fn cast(a: &Value) -> Result<Effect, Refusal> {
    let terms = a.get("terms").unwrap_or(&Value::Null);
    let cap = terms.get("cast_filter").filter(|f| !f.is_null());
    let plain = with(a, "terms", with(terms, "cast_filter", Value::Null));
    let since = crate::fields::mark();
    let plain_ok = crate::lower::play::plain_terms(&plain)
        .is_some_and(|(cost, exile)| cost.str() == Some("Free") && matches!(exile, Value::Bool(false)));
    let count = a.get("count").unwrap_or(&Value::Null);
    let one = |v: Option<&Value>| v.is_some_and(|n| kind(n) == Some("Constant") && args(n).int() == Some(1));
    let actor = a.get("actor").unwrap_or(&Value::Null);
    let by_you = kind(actor) == Some("One") && kind(args(actor)) == Some("AbilityController");
    // The cap is the mark of an optional cast limited to mana value at most n;
    // without one the cast is of exactly one, inside an "optional".
    let well = plain_ok && by_you && a.get("action").and_then(Value::str) == Some("CastSpell")
        && if cap.is_some() { one(count.get("UpTo")) } else { one(count.get("Exactly")) };
    if !well {
        return Err(shape("reveal top cast"));
    }
    let i = index(a.get("cards").unwrap_or(&Value::Null))?;
    let set = match cap {
        None => ObjSet::Moved(i),
        Some(f) => match filter(f)? {
            f @ Filter::Compare(Prop::ManaValue, Cmp::Le, _) => ObjSet::MovedWhere(i, Box::new(wrong_names(f))),
            _ => return Err(shape("reveal top cast cap")),
        },
    };
    // #3536: the terms judged in the copy without the cap are the release's, read.
    crate::lower::play::read_terms(&plain);
    crate::fields::read_rewritten(since, a, &plain);
    Ok(Effect::PlayCards(Box::new(PlayCards { set, free: true, count: 1 })))
}

/// The cap, or with the scenario mutant the number of lands, not of their names.
fn wrong_names(f: Filter) -> Filter {
    use gx_ir::arith::{DistinctProp, Expr};
    use gx_ir::value::Value as Num;
    if !crate::toggle::on("reveal-top-land-names-counted-as-lands") {
        return f;
    }
    match f {
        Filter::Compare(p, c, Num::Expr(e)) => match *e {
            // Wrong lowering (CR 201.2): each land counts, not each name.
            Expr::Distinct(set, DistinctProp::Names) => Filter::Compare(p, c, Num::Expr(Box::new(Expr::Add(Num::Count(Box::new(set)), Num::Fixed(0))))),
            e => Filter::Compare(p, c, Num::Expr(Box::new(e))),
        },
        f => f,
    }
}

/// Whether ability `a` is one this lane lowers whole: its `Reveal` and every
/// `Observed` of it are taken, so none is left to refuse.
fn exempt(a: &Value, k: &str) -> bool {
    let ours = [
        "Operation::Reveal",
        "ObjectSet::Observed",
        "Operation::ChooseObjects",
        "SelectionConstraint::CanMoveTo",
        "ObjectSet::Take",
        "ObjectFilter::InSet",
    ];
    if !ours.contains(&k) {
        return false;
    }
    matches!(copy(a), Ok(Some(c)) if !left(&c))
}

/// Whether `v` holds a `Reveal` or an `Observed` this lane did not take.
fn left(v: &Value) -> bool {
    match v {
        Value::Obj(m) => {
            matches!(kind(v), Some("Reveal" | "ChooseObjects" | "Take" | "InSet"))
                || (kind(v) == Some("Observed") && v.get(REVEALED).is_none())
                || m.iter().any(|(_, x)| left(x))
        }
        Value::Arr(xs) => xs.iter().any(left),
        _ => false,
    }
}

/// The effect index a marked node carries.
fn index(v: &Value) -> Result<u8, Refusal> {
    v.get(REVEALED)
        .and_then(Value::int)
        .and_then(|i| u8::try_from(i).ok())
        .ok_or_else(|| shape("reveal top source"))
}

/// The library's players when `inst` is `Reveal` of exactly the top card of one
/// player's library, and its result id.
fn top_card(inst: &Value) -> Option<(&Value, &Value, i64)> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let op = args(inst).get("operation")?;
    let r = args(inst).get("result").and_then(Value::int)?;
    let take = op.get("args").filter(|_| kind(op) == Some("Reveal"))?.get("objects")?;
    let t = args(take);
    let one = t.get("count").is_some_and(|c| kind(c) == Some("Constant") && args(c).int() == Some(1));
    let zone = t.get("objects").filter(|z| kind(z) == Some("Zone"))?;
    let lib = args(zone).get("scope").and_then(|s| s.get("Players"))?;
    let any = args(zone).get("filter").is_some_and(|f| kind(f) == Some("Any"));
    (kind(take) == Some("Take")
        && one
        && t.get("from").and_then(Value::str) == Some("Top")
        && any
        && lib.get("zone").and_then(Value::str) == Some("Library")
        && (0..0xFFFF_FF00).contains(&r))
    .then(|| (lib.get("players").unwrap_or(&Value::Null), args(op).get("objects").unwrap_or(&Value::Null), r))
}

/// The body's instructions with its one reveal renamed and its readers marked;
/// `lead` effects come before the body's own.
fn rewrite(ins: &[Value], lead: usize) -> Swap<Vec<Value>> {
    let since = crate::fields::mark();
    let Some(j) = ins.iter().position(|x| top_card(x).is_some()) else {
        return Ok(None);
    };
    let Some((who, take, r)) = top_card(&ins[j]) else {
        return Ok(None);
    };
    // A second reveal, or a chain `library::look` lowers, is not this lane's.
    let reveals = |x: &Value| kind(args(x).get("operation").unwrap_or(&Value::Null)) == Some("Reveal");
    if ins.iter().enumerate().any(|(i, x)| i != j && reveals(x))
        || crate::lower::library::look::lower_at(ins, j, &[]).is_some_and(|(_, e)| e.is_ok())
    {
        return Ok(None);
    }
    let at = i64::try_from(instructions(&ins[..j])?.len() + lead).map_err(|_| shape("reveal top source"))?;
    let mut out = ins[..=j].to_vec();
    let mut k = j + 1;
    while k < ins.len() {
        // The move right after the reveal takes the top card again: the card
        // revealed (CR 701.20b).
        let ctx = Ctx { r, at, take, again: (k == j + 1).then_some(take), since };
        if let Some(pair) = pick(ins, k, r) {
            let Ok(Some(new)) = mark(&pair, &ctx) else {
                return Ok(None);
            };
            out.push(new);
            k += 2;
            continue;
        }
        match mark(&ins[k], &ctx) {
            Ok(Some(new)) => out.push(new),
            Ok(None) => out.push(ins[k].clone()),
            Err(()) => return Ok(None),
        }
        k += 1;
    }
    crate::fields::consume(
        args(&ins[j]).get("operation").unwrap_or(&Value::Null),
        "CR 701.20a: the reveal is the top card of one library, renamed",
    );
    let renamed = obj(&[("kind", Value::Str(OP.into())), ("args", obj(&[("players", who.clone())]))]);
    out[j] = with(&ins[j], "args", with(args(&ins[j]), "operation", renamed));
    Ok(Some(out))
}

/// The context of a marking: the reveal's result `r`, its effect index `at`,
/// its `take`, the `take` again where a move or a cast right after it names the top card,
/// and the mark before [`top_card`] read the `take`.
struct Ctx<'a> {
    r: i64,
    at: i64,
    take: &'a Value,
    again: Option<&'a Value>,
    since: crate::fields::Mark,
}

/// `Effect` instruction `x`'s `(result, operation)`, when the operation is of kind `op`.
fn op_of<'a>(x: &'a Value, op: &str) -> Option<(i64, &'a Value)> {
    if kind(x) != Some("Effect") {
        return None;
    }
    let o = args(x).get("operation").filter(|o| kind(o) == Some(op))?;
    Some((args(x).get("result").and_then(Value::int)?, args(o)))
}

/// "Choose up to one revealed card of a kind, then move it": `ins[k]` and `ins[k + 1]` as
/// the one instruction that tests the card and then offers its move (CR 608.2d, 400.7).
/// With at most one card revealed, picking up to one of the cards that pass is a "you may".
fn pick(ins: &[Value], k: usize, r: i64) -> Option<Value> {
    let (res, c) = op_of(ins.get(k)?, "ChooseObjects")?;
    let (_, m) = op_of(ins.get(k + 1)?, "Move")?;
    let dest = m.get("destination")?;
    let cons = c.get("constraints")?.arr()?;
    let sel = m.get("objects").filter(|o| kind(o) == Some("Selected") && args(o).int() == Some(res))?;
    let upto = c.get("count")?.get("UpTo").is_some_and(|n| kind(n) == Some("Constant") && args(n).int() == Some(1));
    let you = c.get("player").is_some_and(|p| kind(p) == Some("AbilityController"));
    let from = c.get("objects").filter(|o| kind(o) == Some("Matching"))?;
    let lib = args(from).get("objects").filter(|o| kind(o) == Some("InZone"))?;
    let seen = args(lib).get("objects").filter(|o| is_observed(o, r))?;
    let library = args(lib).get("zone").and_then(Value::str) == Some("Library");
    let [one] = cons else { return None };
    let moves = one.get("CanMoveTo")?.get("destination")? == dest
        && m.get("qualifiers").and_then(Value::arr).is_some_and(<[Value]>::is_empty);
    if !(upto && you && library && moves) {
        return None;
    }
    crate::fields::consume(c.get("constraints")?, "CR 608.2d: the pick of up to one of one card is its \"you may\"");
    crate::fields::consume(sel, "CR 608.2d: the move is of the card picked");
    crate::fields::consume(lib, "CR 701.20b: the card is revealed, in the library");
    let of = |k: &str, a: Value| obj(&[("kind", Value::Str(k.into())), ("args", a)]);
    let filter = args(from).get("filter")?.clone();
    let seen = seen.clone();
    let mv = of("Move", obj(&[("destination", dest.clone()), ("objects", seen.clone()), ("qualifiers", Value::Arr(vec![]))]));
    let inner = of("Effect", obj(&[("operation", mv), ("result", Value::Int(4_294_967_295))]));
    let maybe = of("Optional", obj(&[("body", instrs(vec![inner])), ("decider", obj(&[("kind", Value::Str("AbilityController".into()))]))]));
    let test = of("Matching", obj(&[("filter", filter), ("objects", seen)]));
    let at_least_one = of("Compare", obj(&[("comparison", Value::Str("GreaterOrEqual".into())), ("value", of("Constant", Value::Int(1)))]));
    let cond = of("Compare", obj(&[("left", of("CountObjects", test)), ("test", at_least_one)]));
    Some(of("If", obj(&[("condition", cond), ("otherwise", instrs(vec![])), ("then", instrs(vec![maybe]))])))
}

/// A body of `ins`.
fn instrs(ins: Vec<Value>) -> Value {
    obj(&[("instructions", Value::Arr(ins))])
}

/// An object value of `members`.
fn obj(members: &[(&str, Value)]) -> Value {
    Value::Obj(members.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect())
}

/// Whether `v` is `Observed(r)`.
fn is_observed(v: &Value, r: i64) -> bool {
    kind(v) == Some("Observed") && args(v).int() == Some(r)
}

/// `v` with its objects (a `PlayCards`' cards) marked, when they are the revealed card
/// ([`mark`]): `None` for a node that names none.
fn retarget(v: &Value, c: &Ctx<'_>) -> Option<Value> {
    let objects = if kind(v) == Some("PlayCards") { "cards" } else { "objects" };
    if !matches!(kind(v), Some("Matching" | "Query" | "Move" | "PlayCards")) {
        return None;
    }
    let o = args(v).get(objects)?;
    let zoned = kind(o) == Some("InZone")
        && args(o).get("zone").and_then(Value::str) == Some("Library")
        && args(o).get("objects").is_some_and(|x| is_observed(x, c.r));
    let top = kind(v) == Some("Matching")
        && args(v).get("filter").is_some_and(|f| kind(f) == Some("InSet") && args(f) == c.take);
    let again = c.again == Some(o) && matches!(kind(v), Some("Move" | "PlayCards"));
    if !(is_observed(o, c.r) || again || (zoned && kind(v) == Some("PlayCards"))) {
        return None;
    }
    crate::fields::read(o);
    if again {
        // CR 701.20b: the top card again is the `take` the reveal read, so
        // what [`top_card`] read of it is this one's, read (#3536).
        crate::fields::read_rewritten(c.since, o, c.take);
    }
    let mut marked = with(
        &obj(&[("kind", Value::Str("Observed".into())), ("args", Value::Int(c.r))]),
        REVEALED,
        Value::Int(c.at),
    );
    let mut node = v.clone();
    if top {
        crate::fields::consume(
            args(v).get("filter").unwrap_or(&Value::Null),
            "CR 701.20b: the test of the top card again is the mark's",
        );
        marked = with(&marked, TOP, Value::Bool(true));
        // The test is the mark's now: the filter that named the top card goes.
        let any = obj(&[("kind", Value::Str("Any".into()))]);
        node = with(&node, "args", with(args(&node), "filter", any));
    }
    Some(with(&node, "args", with(args(&node), objects, marked)))
}

/// `v` with each `Observed(r)` (and a `Take` that is `again`) marked with the reveal's
/// index: the objects of a `Matching`, a `Query` or a `Move`, the cards of a
/// `PlayCards` (alone, or as `InZone` of the library), and the test "in the set of
/// the top card again" (marked [`TOP`]). `Err` for an `Observed(r)` anywhere else.
fn mark(v: &Value, c: &Ctx<'_>) -> Result<Option<Value>, ()> {
    match v {
        Value::Obj(m) => {
            if is_observed(v, c.r) {
                return Err(());
            }
            if let Some(node) = retarget(v, c) {
                return Ok(Some(node));
            }
            let mut out: Option<Vec<(String, Value)>> = None;
            for (i, (_, x)) in m.iter().enumerate() {
                if let Some(new) = mark(x, c)? {
                    out.get_or_insert_with(|| m.clone())[i].1 = new;
                }
            }
            Ok(out.map(Value::Obj))
        }
        Value::Arr(xs) => {
            let mut out: Option<Vec<Value>> = None;
            for (i, x) in xs.iter().enumerate() {
                if let Some(new) = mark(x, c)? {
                    out.get_or_insert_with(|| xs.clone())[i] = new;
                }
            }
            Ok(out.map(Value::Arr))
        }
        _ => Ok(None),
    }
}
