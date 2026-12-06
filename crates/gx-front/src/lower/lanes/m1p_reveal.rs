//! `gx-front::lower::lanes::m1p_reveal`: the M1P-3 lane's lowering: reveal
//! until a card passes a filter, the revealed rest to the graveyard, and
//! discover (CR 701.20a, 701.57a, 118.9).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `RevealUntil { count 1, at_most null, filter, library }` then `Move { Observed(that result) in the library -> OwnersGraveyard }` (a plain move), anywhere in a body | `Library::RevealUntilRest { player: library, filter, to: graveyard, rest: Graveyard, cast_free: None, into: 0 }` | 701.20a |
//! | `Keyword { action: Discover { amount: Constant(N) }, actor: One(AbilityController) }` | `Library::RevealUntilRest { player: You, filter: not a land and mana value at most N, to: hand, rest: Bottom, cast_free: Some(N), into: 0 }` | 701.57a, 118.9 |
//! | `RevealUntil { count 1, filter, library }` then `Move(Observed -> Exile, face up)`, `PayCost(optional, PlayerAction(PlayCards: cast free, count 1, the moved card if its mana value is at most C))` and `If(not PaymentChosen, then Move(that card in exile -> OwnersHand))` | `Library::RevealUntilRest { player: library, filter, to: hand, rest: Exile, cast_free: Some(C), into: 0 }` | 701.20a, 118.9, 608.2c |
//! | `Recorded(k)` after a discover whose result is `k` in the same body | `ObjSet::Found(k)` | 701.57a, 608.2h |
//!
//! Both rewrite in the `ability` hook: it finds the shape anywhere in the
//! ability (nested bodies too), replaces it in a copy by one lane-private
//! `Effect` whose operation is `M1pRevealUntilRest` or `M1pDiscover`, and
//! lowers the copy with the shared lowering; the `effect` hook then lowers
//! those two kinds. The chain's own kinds (`Operation::RevealUntil`,
//! `ObjectSet::Observed`, `ObjectSet::InZone`) are exempted only inside an
//! ability that holds the matched chain ([`exempt`]); any other arrangement of
//! them keeps its refusal by name. A discover with any other actor or an
//! amount that is not a constant refuses `shape:discover actor` or
//! `shape:discover amount`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::m1_thisway::with;
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::ability as lower_ability;
use crate::lower::filter::{filter, number, player_ref};
use crate::lower::{Refusal, args, empty, kind, null, shape};
use gx_ir::ability::Ability;
use gx_ir::effect::{Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, Prop};
use gx_ir::library::{Dest, Library, Rest};
use gx_ir::value::{Cmp, Value as Num};

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["KeywordAction::Discover"];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    set: Some(found_set),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The lane-private operation kind of a matched reveal-until chain.
const UNTIL: &str = "M1pRevealUntilRest";
/// The lane-private operation kind of a discover.
const DISCOVER: &str = "M1pDiscover";
/// The lane-private object set of a discover's found card.
const FOUND: &str = "M1pFound";
/// The chain kinds exempted inside an ability holding the chain.
const CHAIN: &[&str] = &[
    "Operation::RevealUntil",
    "ObjectSet::Observed",
    "ObjectSet::InZone",
];
/// The exile chain's own kind beside [`CHAIN`]'s.
const EXILE_CHAIN: &[&str] = &["CostPart::PlayerAction"];

/// The value of a member, or null.
fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// An object from its members.
fn obj(m: &[(&str, Value)]) -> Value {
    Value::Obj(
        m.iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect(),
    )
}

/// An `Effect` instruction's result and operation (kind, arguments).
fn effect_op(inst: &Value) -> Option<(&Value, &str, &Value)> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = field(a, "operation");
    Some((field(a, "result"), kind(op)?, args(op)))
}

/// Whether `inst` is a discover keyword action.
fn is_discover(inst: &Value) -> bool {
    matches!(effect_op(inst), Some((_, "Keyword", a)) if field(a, "action").get("Discover").is_some())
}

/// A reveal-until of one card and the move of its revealed cards (the found
/// one among them) to their owners' graveyards, at `ins[at]`: the chain's
/// `(result, library, filter)`.
fn chain(ins: &[Value], at: usize) -> Option<(&Value, &Value, &Value)> {
    let (res, "RevealUntil", ra) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let one = field(ra, "count");
    if kind(one) != Some("Constant") || args(one).int() != Some(1) || !null(ra.get("at_most")) {
        return None;
    }
    let (_, "Move", ma) = effect_op(ins.get(at + 1)?)? else {
        return None;
    };
    let from = field(ma, "objects");
    let seen = field(args(from), "objects");
    let grave = field(ma, "destination").get("OwnersGraveyard")?;
    let plain = empty(grave.get("counters")) && empty(grave.get("states"));
    let observed = kind(seen) == Some("Observed") && args(seen).int() == res.int();
    let library = field(args(from), "zone").str() == Some("Library");
    (empty(ma.get("qualifiers")) && plain && kind(from) == Some("InZone") && observed && library)
        .then(|| (res, field(ra, "library"), field(ra, "filter")))
}

/// `One(Query(index 0, Matching(filter, Transition(After, r))))`: the card a
/// move numbered `r` moved, passing `filter`.
fn moved_card(v: &Value, r: Option<i64>, filter: &Value) -> bool {
    let q = args(v);
    let m = field(args(q), "objects");
    let tr = field(args(m), "objects");
    kind(v) == Some("One")
        && kind(q) == Some("Query")
        && field(args(q), "index").int() == Some(0)
        && kind(m) == Some("Matching")
        && field(args(m), "filter") == filter
        && kind(tr) == Some("Transition")
        && field(args(tr), "phase").str() == Some("After")
        && field(args(tr), "result").int() == r
}

/// A reveal-until of one card into exile, the found card cast free when its
/// mana value is at most C, else to its owner's hand, at `ins[at]`: the
/// chain's `(result, library, filter, C)`.
fn exile_chain(ins: &[Value], at: usize) -> Option<(&Value, &Value, &Value, &Value)> {
    let (res, "RevealUntil", ra) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let (one, flt) = (field(ra, "count"), field(ra, "filter"));
    if kind(one) != Some("Constant") || args(one).int() != Some(1) || !null(ra.get("at_most")) {
        return None;
    }
    let (r1, "Move", ma) = effect_op(ins.get(at + 1)?)? else {
        return None;
    };
    let seen = field(ma, "objects");
    let ex = field(ma, "destination").get("Exile")?;
    if kind(seen) != Some("Observed")
        || args(seen).int() != res.int()
        || !empty(ma.get("qualifiers"))
        || field(ex, "visibility").str() != Some("FaceUp")
        || !empty(field(ex, "arrival").get("counters"))
        || !empty(field(ex, "arrival").get("states"))
    {
        return None;
    }
    let (r2, "PayCost", pa) = effect_op(ins.get(at + 2)?)? else {
        return None;
    };
    let [part] = field(field(pa, "cost"), "parts").arr()? else {
        return None;
    };
    let act = part.get("PlayerAction")?;
    let [play] = field(field(act, "body"), "instructions").arr()? else {
        return None;
    };
    let (_, "PlayCards", pc) = effect_op(play)? else {
        return None;
    };
    let cards = field(pc, "cards");
    let mv = field(args(cards), "filter");
    let test = field(args(mv), "test");
    let cap = field(args(test), "value");
    let count = field(field(pc, "count"), "Exactly");
    let you = |v: &Value| kind(v) == Some("AbilityController");
    let one_you = |v: &Value| kind(v) == Some("One") && you(args(v));
    if !matches!(pa.get("optional"), Some(Value::Bool(true)))
        || !you(field(pa, "player"))
        || !you(field(act, "player"))
        || field(pc, "action").str() != Some("CastSpell")
        || !crate::lower::play::plain_terms(pc)
            .is_some_and(|(cost, exile)| cost.str() == Some("Free") && exile == &Value::Bool(false))
        || !one_you(field(pc, "actor"))
        || kind(count) != Some("Constant")
        || args(count).int() != Some(1)
        || kind(cards) != Some("Matching")
        || kind(mv) != Some("Property")
        || field(args(mv), "property").str() != Some("ManaValue")
        || kind(test) != Some("Compare")
        || field(args(test), "comparison").str() != Some("LessOrEqual")
        || kind(cap) != Some("Constant")
        || !moved_card(field(args(cards), "objects"), r1.int(), flt)
    {
        return None;
    }
    let iff = ins.get(at + 3)?;
    let ia = args(iff);
    let cond = field(ia, "condition");
    let [back] = field(field(ia, "then"), "instructions").arr()? else {
        return None;
    };
    let (_, "Move", ba) = effect_op(back)? else {
        return None;
    };
    let from = field(ba, "objects");
    let hand = field(ba, "destination").get("OwnersHand")?;
    let not_paid = kind(cond) == Some("Not")
        && kind(args(cond)) == Some("PaymentChosen")
        && args(args(cond)).int() == r2.int();
    let other = field(field(ia, "otherwise"), "instructions");
    (kind(iff) == Some("If")
        && not_paid
        && other.arr().is_some_and(<[Value]>::is_empty)
        && empty(ba.get("qualifiers"))
        && empty(hand.get("counters"))
        && empty(hand.get("states"))
        && kind(from) == Some("InZone")
        && field(args(from), "zone").str() == Some("Exile")
        && moved_card(field(args(from), "objects"), r1.int(), flt))
    .then(|| (res, field(ra, "library"), flt, cap))
}

/// Whether `v` holds a chain (`exile`: an exile chain) or a discover anywhere.
fn holds(v: &Value, chains: bool, discovers: bool) -> bool {
    holds_any(v, chains, false, discovers)
}

/// [`holds`], the exile chain counted when `exile`.
fn holds_any(v: &Value, chains: bool, exile: bool, discovers: bool) -> bool {
    let at = |ins: &[Value], i| {
        (chains && (chain(ins, i).is_some() || exile_chain(ins, i).is_some()))
            || (exile && exile_chain(ins, i).is_some())
    };
    match v {
        Value::Obj(m) => {
            (discovers && is_discover(v))
                || m.iter().any(|(k, x)| {
                    let own = k == "instructions"
                        && x.arr()
                            .is_some_and(|ins| (0..ins.len()).any(|i| at(ins, i)));
                    own || holds_any(x, chains, exile, discovers)
                })
        }
        Value::Arr(xs) => xs.iter().any(|x| holds_any(x, chains, exile, discovers)),
        _ => false,
    }
}

/// `v` with each `Recorded(k)` of a result in `ks` replaced by the
/// lane-private found set; `None` when none is.
fn found_refs(v: &Value, ks: &[i64]) -> Option<Value> {
    match v {
        Value::Obj(m) => {
            if kind(v) == Some("Recorded") && args(v).int().is_some_and(|k| ks.contains(&k)) {
                return Some(with(v, "kind", Value::Str(FOUND.into())));
            }
            let mut out = Vec::with_capacity(m.len());
            let mut changed = false;
            for (k, x) in m {
                let new = found_refs(x, ks);
                changed |= new.is_some();
                out.push((k.clone(), new.unwrap_or_else(|| x.clone())));
            }
            changed.then_some(Value::Obj(out))
        }
        Value::Arr(xs) => {
            let new: Vec<Option<Value>> = xs.iter().map(|x| found_refs(x, ks)).collect();
            new.iter().any(Option::is_some).then(|| {
                Value::Arr(
                    xs.iter()
                        .zip(new)
                        .map(|(x, n)| n.unwrap_or_else(|| x.clone()))
                        .collect(),
                )
            })
        }
        _ => None,
    }
}

/// Whether `v` holds a node of kind `k` anywhere.
fn has_kind(v: &Value, k: &str) -> bool {
    match v {
        Value::Obj(m) => kind(v) == Some(k) || m.iter().any(|(_, x)| has_kind(x, k)),
        Value::Arr(xs) => xs.iter().any(|x| has_kind(x, k)),
        _ => false,
    }
}

/// `v` with every chain and discover replaced by its lane-private effect;
/// `None` when there is none.
fn rewrite(v: &Value) -> Option<Value> {
    match v {
        Value::Obj(m) => {
            if is_discover(v) {
                let a = args(v);
                let op = field(a, "operation");
                let new = obj(&[
                    ("kind", Value::Str(DISCOVER.into())),
                    ("args", args(op).clone()),
                ]);
                return Some(with(v, "args", with(a, "operation", new)));
            }
            let mut out = Vec::with_capacity(m.len());
            let mut changed = false;
            for (k, x) in m {
                let new = match x.arr() {
                    Some(ins) if k == "instructions" => rewrite_body(ins),
                    _ => rewrite(x),
                };
                changed |= new.is_some();
                out.push((k.clone(), new.unwrap_or_else(|| x.clone())));
            }
            changed.then_some(Value::Obj(out))
        }
        Value::Arr(xs) => rewrite_all(xs).map(Value::Arr),
        _ => None,
    }
}

/// `xs` with each member rewritten; `None` when none changed.
fn rewrite_all(xs: &[Value]) -> Option<Vec<Value>> {
    let new: Vec<Option<Value>> = xs.iter().map(rewrite).collect();
    new.iter().any(Option::is_some).then(|| {
        xs.iter()
            .zip(new)
            .map(|(x, n)| n.unwrap_or_else(|| x.clone()))
            .collect()
    })
}

/// An `instructions` array with each chain folded to one effect and every
/// other instruction rewritten; `None` when nothing changed.
fn rewrite_body(ins: &[Value]) -> Option<Value> {
    let mut out = Vec::with_capacity(ins.len());
    let mut changed = false;
    let mut found: Vec<i64> = Vec::new();
    let mut i = 0;
    while i < ins.len() {
        if let Some((res, library, flt, cap)) = exile_chain(ins, i) {
            let op = obj(&[
                ("kind", Value::Str(UNTIL.into())),
                (
                    "args",
                    obj(&[
                        ("library", library.clone()),
                        ("filter", flt.clone()),
                        ("cap", cap.clone()),
                    ]),
                ),
            ]);
            out.push(obj(&[
                ("kind", Value::Str("Effect".into())),
                ("args", obj(&[("result", res.clone()), ("operation", op)])),
            ]));
            changed = true;
            i += 4;
            continue;
        }
        if let Some((res, library, flt)) = chain(ins, i) {
            let op = obj(&[
                ("kind", Value::Str(UNTIL.into())),
                (
                    "args",
                    obj(&[("library", library.clone()), ("filter", flt.clone())]),
                ),
            ]);
            out.push(obj(&[
                ("kind", Value::Str("Effect".into())),
                ("args", obj(&[("result", res.clone()), ("operation", op)])),
            ]));
            changed = true;
            i += 2;
            continue;
        }
        // CR 701.57a, 608.2h: a later read of the discovered card.
        let seen = found_refs(&ins[i], &found);
        let here = seen.as_ref().unwrap_or(&ins[i]);
        if is_discover(here)
            && let Some(k) = field(args(here), "result").int()
        {
            found.push(k);
        }
        match rewrite(here).or(seen) {
            Some(n) => {
                changed = true;
                out.push(n);
            }
            None => out.push(ins[i].clone()),
        }
        i += 1;
    }
    changed.then_some(Value::Arr(out))
}

/// An ability holding a chain or a discover: lowered from a copy with each
/// replaced by its lane-private effect; `None` for any other.
fn ability(a: &Value) -> Answer<Ability> {
    if !holds(a, true, true) {
        return None;
    }
    rewrite(a).map(|copy| lower_ability(&copy))
}

/// Whether kind `k` inside ability `a` must not be refused: the chain's own
/// kinds, only where the ability holds the matched chain (CR 701.20a); a
/// recorded set, only where every one reads a discover's found card.
fn exempt(a: &Value, k: &str) -> bool {
    match k {
        "ObjectSet::Recorded" => {
            holds(a, false, true) && rewrite(a).is_some_and(|c| !has_kind(&c, "Recorded"))
        }
        _ if EXILE_CHAIN.contains(&k) => holds_any(a, false, true, false),
        _ => CHAIN.contains(&k) && holds(a, true, false),
    }
}

/// The lane-private found set (CR 701.57a, 608.2h).
fn found_set(v: &Value) -> Answer<ObjSet> {
    if kind(v) != Some(FOUND) {
        return None;
    }
    Some(match args(v).int().and_then(|k| u8::try_from(k).ok()) {
        Some(k) => Ok(ObjSet::Found(k)),
        None => Err(shape("found card")),
    })
}

/// The lane-private operations.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    match k {
        UNTIL => Some(until(a)),
        DISCOVER => Some(discover(a)),
        _ => None,
    }
}

/// A reveal-until of one card with the revealed cards to the graveyard
/// (CR 701.20a), or, with a cap, every card into exile and the found one
/// cast free or put into the hand (CR 118.9, 608.2c).
fn until(a: &Value) -> Result<Effect, Refusal> {
    let (to, rest, cast_free) = match field(a, "cap") {
        Value::Null => (Destination::Graveyard, Rest::Graveyard, None),
        c => (Destination::Hand, Rest::Exile, Some(number(c)?)),
    };
    Ok(Effect::Library(Box::new(Library::RevealUntilRest {
        player: player_ref(field(a, "library"))?,
        filter: filter(field(a, "filter"))?,
        to: Dest::Zone(to),
        rest,
        cast_free,
        into: 0,
    })))
}

/// Discover N by you (CR 701.57a): reveal until a card that is not a land and
/// has mana value at most N, cast it free or put it into hand, the rest on the
/// bottom in a random order.
fn discover(a: &Value) -> Result<Effect, Refusal> {
    let you = field(a, "actor");
    if kind(you) != Some("One") || kind(args(you)) != Some("AbilityController") {
        return Err(shape("discover actor"));
    }
    let amount = field(field(a, "action"), "Discover");
    let Ok(Num::Fixed(n)) = number(field(amount, "amount")) else {
        return Err(shape("discover amount"));
    };
    if n < 0 {
        return Err(shape("discover amount"));
    }
    let found = Filter::AllOf(vec![
        Filter::Not(Box::new(Filter::Type(CardType::Land))),
        Filter::Compare(Prop::ManaValue, Cmp::Le, Num::Fixed(n)),
    ]);
    Ok(Effect::Library(Box::new(Library::RevealUntilRest {
        player: gx_ir::filter::PlayerRef::You,
        filter: found,
        to: Dest::Zone(Destination::Hand),
        rest: Rest::Bottom,
        cast_free: Some(Num::Fixed(n)),
        into: 0,
    })))
}
