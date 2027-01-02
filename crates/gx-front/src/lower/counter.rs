//! `gx-front::lower::counter`: the counter lowering family: countering a spell
//! on the stack to its owner's graveyard (CR 701.6a, 115.1, 112.1); the counters put on
//! objects: their kinds, their ids and the filter that counts them (CR 122.1); removing
//! counters, putting each object's own number on it, and moving the counters of one object
//! onto another or putting on it as many as the first had.
//!
//! | Operation / Target | Lowers to |
//! |---|---|
//! | `Counter { objects, destination: OwnersGraveyard { counters: [], states: [] }, destination_when: null }` | `Effect::Counter(objects, destination)`; also `Exile` face up, `OwnersHand` and the top or bottom of the library (CR 614.6) |
//! | `DoubleCounters { kind, objects }` | `AddCounters` of `CountersOn`; `CountersWhole` for a set or every kind (CR 701.10e) |
//! | `TargetKind::Object { kind: Spell, zones: [Stack] }` | `TargetKind::Object(Zone::Stack)` with `Filter::Spell` |
//!
//! Refused by name: any other destination, one for some spells only
//! (`destination_when`) or arrival modifiers
//! (`shape:counter destination`), and any object set the shared lowering
//! refuses.
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `RemoveCounters { removals: [{ kind, amount: Count(Exactly(n)), recipients: Objects(s), selection: null }] }` | `Effect::RemoveCounters(s, kind, n)` | 122.1, 122.8 |
//! | the same with `amount: All` on one object `o` | `count: CountersOn(Some(kind), o)` | 122.1 |
//! | the same with `amount: All` on a set | `Effect::CountersWhole(on, kind, true)` | 122.1 |
//! | the same with `amount: All` and `kind: null` | `Effect::CountersWhole(on, EachKind, true)` | 122.1, 122.8 |
//! | `PutCountersEach { objects, kind, up_to: false, amount: ObjectProperty { CurrentOrLastKnown, Affected, P } }` with `P` power, toughness, mana value or colour count | `Effect::AddCountersEach { on, counter, count: P }` | 122.1, 608.2f, 105.2, 202.2 |
//! | the same with `up_to: true` and a constant `n` | over each object, `BindValue(CHOSEN_NUMBER, PickNumber(0, n))` and `AddCounters` of `ChosenNumber` | 608.2d |
//!
//! | the same with `amount: All` from players | `Effect::LosePlayerCounters(players, kind)`, `EachKind` with `kind: null` | 122.1 |
//! | the same with a `selection` | `lanes::pick_set`: the pick, then the removal from what was picked | 608.2d |
//!
//! Every other removal keeps a refusal by name: more than one removal
//! (`shape:counter removals`), a selected removal (`shape:counter removal
//! selection`), no kind (`shape:counter removal kind`), any other amount
//! (`shape:counter removal amount`) and a remover other than the ability's
//! controller (`shape:counter remover`). Any other `up_to` or amount of a
//! `PutCountersEach` refuses `shape:counters each amount`.
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `MoveCounters { actor: you, amount, from: One(a), kind, to: One(b) }` | `Effect::MoveCounters { from: a, to: b, counter, count }`; `amount` `One` is 1, `All` is every one of the kind, `Exactly(n)` is `n` | 122.5 |
//! | `DuplicateCounters { copies: All, from: On(One(a)), kind, to }` | `Effect::AddCounters { on: to, counter, count: CountersOn(Some(kind), a) }`; from a player, `Effect::PutPlayerCounters` of `PlayerCounters` (CR 122.1f, 122.8, 701.10e) | 122.8, 608.2h |
//! | either with `kind: null` and every counter ("all counters", "its counters") | the same with `EachKind` and `CountersOn(None, a)`: each kind by its own number | 122.5, 122.8 |
//!
//! A move is one removal and one placement, and neither happens when one cannot
//! (CR 122.5); a placement of the counters an object has or had moves nothing
//! (CR 122.8). What stays refused, by name: some counters of no named kind ("a
//! counter": `shape:moved counter kind`), a number the player picks
//! (`shape:moved counter amount`), a mover other than the ability's controller
//! (`shape:counter mover`), and counters from or onto several objects
//! (`shape:moved counters' object`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{comparison as comparison_of, number, set};
use super::{Refusal, args, field, filter, kind as node_kind, null, shape};
use crate::json::Value;
use crate::toggle;
use gx_ir::arith::Expr;
use gx_ir::effect::{Counter, CounterAct, CounterHolder, Effect, OwnNumber, PickedCounters};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::value::{Cmp, Value as Num};

mod cost;
pub(in crate::lower) mod heard;
mod picked;
mod put;
pub(in crate::lower) use cost::part as cost_part;
pub(in crate::lower) use picked::missing;
pub(in crate::lower) use put::placed;

/// The effect an operation of kind `kind` with arguments `a` lowers to, or
/// `None` for today's arm and refusal (`super::ability::effect` asks for every op).
pub fn effect(kind: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    match kind {
        "Counter" => Some(counter(a)),
        "DoubleCounters" => Some(double(a)),
        "RemoveCounters" => Some(removal(a)),
        "PutCountersEach" => Some(each(a)),
        "MoveCounters" => Some(moved(a)),
        "DistributeCounters" => Some(picked::shared(a)),
        "DuplicateCounters" => Some(copied(a)),
        "PutChosenCounters" => Some(chosen(a)),
        _ => None,
    }
}

/// `PutChosenCounters`: counters whose kind or recipient per colour is chosen as the effect
/// resolves (CR 122.1, 608.2d).
fn chosen(a: &Value) -> Result<Effect, Refusal> {
    let Some(pairs) = a.obj() else {
        return Err(shape("chosen counters"));
    };
    if pairs
        .iter()
        .any(|(k, v)| !matches!(k.as_str(), "choice" | "objects") && !super::statics::is_inert(v))
    {
        return Err(shape("chosen counters"));
    }
    let choice = field(a, "choice");
    let Some([(variant, val)]) = choice.obj() else {
        return Err("Operation::PutChosenCounters".into());
    };
    let objects = field(a, "objects");
    match variant.as_str() {
        "OneOf" => {
            let list = val.arr().unwrap_or(&[]);
            if !(2..=gx_ir::effect::MAX_LISTS).contains(&list.len()) {
                return Err(shape("chosen counter kinds"));
            }
            let kinds: Vec<Counter> = list.iter().map(object_kind).collect::<Result<_, _>>()?;
            let k = super::each_object::fresh_binding()?;
            super::each_object::for_each_set(k, objects, false, |o| {
                // Scoped wrong lowering (CR 608.2d): puts the first listed kind without asking.
                if toggle::on("chosen-counter-first-only") {
                    return Ok(vec![Effect::AddCounters {
                        on: ObjSet::One(o),
                        counter: kinds[0],
                        count: Num::Fixed(1),
                    }]);
                }
                let arms = kinds
                    .iter()
                    .map(|&counter| {
                        vec![Effect::AddCounters {
                            on: ObjSet::One(o),
                            counter,
                            count: Num::Fixed(1),
                        }]
                    })
                    .collect();
                Ok(vec![Effect::ChooseAmong(arms)])
            })
        }
        "OnePerColor" => {
            let counter = object_kind(val)?;
            let on = set(objects)?;
            if !matches!(
                on,
                ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    ..
                }
            ) {
                return Err(shape("chosen counter objects"));
            }
            Ok(Effect::PutCountersPerColour { on, counter })
        }
        other => Err(format!("CounterChoice::{other}")),
    }
}

/// `DoubleCounters`: as many again (CR 701.10e) of one kind, or of each kind an
/// object holds by its own number, on one object or on each of a set.
fn double(a: &Value) -> Result<Effect, Refusal> {
    super::statics::check_keys(a, &["kind", "objects"]).map_err(|_| shape("doubled counters"))?;
    let k = match field(a, "kind") {
        Value::Null => Counter::EachKind,
        k => object_kind(k)?,
    };
    Ok(match set(field(a, "objects"))? {
        ObjSet::One(o) if k != Counter::EachKind => Effect::AddCounters {
            on: ObjSet::One(o),
            counter: k,
            count: Num::Expr(Box::new(Expr::CountersOn(Some(k), o))),
        },
        on => Effect::CountersWhole(on, k, false),
    })
}

/// A `Counter` operation (CR 701.6a): counters objects to their owner's graveyard, or to the zone
/// the effect names instead (CR 614.6), optionally only when the spell matches `destination_when`.
fn counter(a: &Value) -> Result<Effect, Refusal> {
    use gx_ir::effect::Destination as D;
    let refuse = || shape("counter destination");
    let to = super::ability::destination(field(a, "destination")).map_err(|_| refuse())?;
    if !matches!(
        to,
        D::Graveyard | D::Exile | D::Hand | D::LibraryTop | D::LibraryBottom
    ) {
        return Err(refuse());
    }
    let on = set(field(a, "objects"))?;
    if null(a.get("destination_when")) {
        return Ok(Effect::Counter(on, to));
    }
    let when = Box::new(super::filter::filter(field(a, "destination_when"))?);
    Ok(Effect::CounterWhen { on, to, when })
}

/// The `gx-view` counter-pool id of a non-±1/±1 power/toughness counter
/// (CR 122.1a, 613.4c; `gx-view::sba_cand::counter::PT_COUNTERS`).
pub const fn pt_code(p: i64, t: i64) -> Option<u8> {
    match (p, t) {
        (0, 1) => Some(0x70),
        (0, 2) => Some(0x71),
        (1, 0) => Some(0x72),
        (1, 2) => Some(0x73),
        (2, 0) => Some(0x74),
        (2, 2) => Some(0x75),
        (0, -1) => Some(0x76),
        (0, -2) => Some(0x77),
        (-1, 0) => Some(0x78),
        (-2, -1) => Some(0x79),
        (-2, -2) => Some(0x7A),
        (2, 1) => Some(0x7B),
        (-2, 0) => Some(0x7C),
        (1, -1) => Some(0x7D),
        (-1, 1) => Some(0x7E),
        _ => None,
    }
}

/// The form of a counter kind the parser writes as an operand (a `Vocabulary` word or a `Term` of
/// the family `CounterType`), as in the event `NthCounter`.
fn operand(k: &Value) -> Option<&str> {
    let of = args(k);
    (matches!(node_kind(k), Some("Vocabulary" | "Term"))
        && field(of, "family").str() == Some("CounterType"))
    .then(|| field(of, "form").str())
    .flatten()
}

/// Lowers a `{"PowerToughness": [dp, dt]}` counter kind (CR 122.1a, 613.4c), or the `PTCounter`
/// [`operand`], returning `None` when `k` is neither.
pub fn pt_kind(k: &Value) -> Option<Result<Counter, Refusal>> {
    let pair = match operand(k) {
        Some("PTCounter") => field(args(k), "operands"),
        _ => k.get("PowerToughness")?,
    };
    let [p, t] = pair.arr()? else {
        return None;
    };
    let int = |v: &Value| {
        v.int()
            .or_else(|| (node_kind(v) == Some("Integer")).then(|| args(v).int())?)
    };
    Some(match (int(p), int(t)) {
        (Some(1), Some(1)) => Ok(Counter::PlusOne),
        (Some(-1), Some(-1)) => Ok(Counter::MinusOne),
        (Some(dp), Some(dt)) => pt_code(dp, dt)
            .map(Counter::Pt)
            .ok_or_else(|| "CounterKind::PowerToughness".into()),
        _ => Err("CounterKind::PowerToughness".into()),
    })
}

/// The counter kind a `CounterKind` value names (CR 122.1): `PowerToughness`
/// `±1/±1` and the non-±1/±1 P/T counters in [`pt_code`], plus the named kinds
/// this engine has ids for, `StunCounter` (CR 122.1d) and `PageCounter` (a
/// counter with no rules meaning of its own). Every other name refuses
/// `CounterName::<name>`, so a card using it says which name it needs rather
/// than a bare `CounterKind::Named`.
///
/// The enter family and [`placed`] both call it, so an entry counter, an entry
/// grant and an effect agree.
pub fn kind(k: &Value) -> Result<Counter, Refusal> {
    if let Some(res) = pt_kind(k) {
        return res;
    }
    let Some(name) = operand(k).or_else(|| k.get("Named").and_then(Value::str)) else {
        return Err("CounterKind::Named".into());
    };
    match name {
        "StunCounter" => Ok(Counter::Stun),
        // CR 122.1c, 122.1h: kinds the rules give a meaning.
        "ShieldCounter" => Ok(Counter::Shield),
        "FinalityCounter" => Ok(Counter::Finality),
        // CR 122.1j: the engine's layer 7c reads it.
        "HoneCounter" => Ok(Counter::Hone),
        "PageCounter" => Ok(Counter::Page),
        "LoreCounter" => Ok(Counter::Lore),
        "GoldCounter" => Ok(Counter::Gold),
        "SoulCounter" => Ok(Counter::Soul),
        "IncubationCounter" => Ok(Counter::Incubation),
        "FellowshipCounter" => Ok(Counter::Fellowship),
        "DivinityCounter" => Ok(Counter::Divinity),
        "RevivalCounter" => Ok(Counter::Revival),
        "WishCounter" => Ok(Counter::Wish),
        "BaitCounter" => Ok(Counter::Bait),
        "StashCounter" => Ok(Counter::Stash),
        // CR 122.1, 702.63a: vanishing (and suspend) count down with them.
        "TimeCounter" => Ok(Counter::Time),
        // CR 122.1: a charge counter has no rules meaning of its own; a
        // Spacecraft's station counters are the same kind (CR 722.2).
        "ChargeCounter" => Ok(Counter::Charge),
        // CR 711.1, 122.1: a leveler's level counter (`lower::stages` reads its bands).
        "LevelCounter" => Ok(Counter::Level),
        // CR 306.5b, 122.1: the loyalty lane (`lanes::m1p_loyalty`) owns the kind.
        "LoyaltyCounter" => Ok(Counter::Loyalty),
        // CR 310.4c, 122.1: the loyalty lane's `intrinsic_defense` writes the entry.
        "DefenseCounter" => Ok(Counter::Defense),
        // CR 122.1f, 704.5c: poison is a player counter.
        "PoisonCounter" => Ok(Counter::Poison),
        // CR 122.1i: so is rad.
        "RadCounter" => Ok(Counter::Rad),
        "ExperienceCounter" => Ok(Counter::Experience),
        // CR 107.17.
        "TicketCounter" => Ok(Counter::Ticket),
        // CR 122.1: a kind with no rules meaning of its own, by its index;
        // CR 122.1b: a keyword counter, by its index.
        _ => plain(name)
            .or_else(|| keyword(name))
            .or_else(|| rare(name))
            .ok_or_else(|| format!("CounterName::{name}")),
    }
}

/// Like [`kind`], refusing player-only counter kinds (`Counter::on_player`, CR 122.1f,
/// 122.1i) where only an object counter is legal.
pub fn object_kind(k: &Value) -> Result<Counter, Refusal> {
    match kind(k)? {
        Counter::Poison => Err(shape("poison counter on object")),
        // CR 122.1g, 122.1i.
        c if c.on_player() => Err(shape("player counter on object")),
        c => Ok(c),
    }
}

/// "With [a number of] counters on it", the arguments of `ObjectFilter::Counters` (CR 122.1):
/// a kind, or `null`, which counts every counter on the object
/// (loyalty and defense counters are counters, CR 306.5b, 310.4b).
pub(super) fn filter(a: &Value) -> Result<Filter, Refusal> {
    let kind = match field(a, "kind") {
        Value::Null => Counter::EachKind,
        // CR 122.1b: a keyword counter is a counter of its kind; a player's is on no object.
        k => match kind(k)? {
            c if c.on_player() => return Err(shape("player counter filter")),
            c => c,
        },
    };
    let comparison = field(a, "comparison");
    // CR 122.1, 107.1: an odd or even number of counters of every kind together.
    if let Some("SameParity" | "DifferentParity") = comparison.str() {
        if kind != Counter::EachKind {
            return Err(shape("counter parity kind"));
        }
        let Num::Fixed(n) = number(field(a, "value"))? else {
            return Err(shape("counter parity"));
        };
        let odd = n & 1 == 1;
        return Ok(Filter::CounterParity(
            if comparison.str() == Some("DifferentParity") {
                !odd
            } else {
                odd
            },
        ));
    }
    let cmp = comparison_of(comparison)
        .ok()
        .filter(|c| *c != Cmp::Ne)
        .ok_or_else(|| shape("counter comparison"))?;
    let value = number(field(a, "value"))?;
    Ok(Filter::Counters { kind, cmp, value })
}

/// Whether the arguments `a` of an `ObjectMatches` condition ask if the event's object had a
/// counter of any kind on it as it left (CR 603.10a). How many it had, or of which kind, is
/// another test.
pub(super) fn had_any(a: &Value) -> bool {
    super::kind(field(a, "object")) == Some("EventSubject") && some(field(a, "filter"))
}

/// Whether filter `f` is "has a counter on it", of any kind (CR 122.1).
pub(super) fn some(f: &Value) -> bool {
    super::kind(f) == Some("Counters")
        && matches!(
            filter(args(f)),
            Ok(Filter::Counters {
                kind: Counter::EachKind,
                cmp: Cmp::Gt,
                value: Num::Fixed(0)
            } | Filter::Counters {
                kind: Counter::EachKind,
                cmp: Cmp::Ge,
                value: Num::Fixed(1)
            })
        )
}

/// The [`Counter::Plain`] the parser's counter name `name` is, if its kind
/// has no rules meaning of its own (CR 122.1; `gx_ir::effect::PLAIN_COUNTERS`).
pub(in crate::lower) fn plain(name: &str) -> Option<Counter> {
    let base = name.strip_suffix("Counter")?;
    let i = gx_ir::effect::PLAIN_COUNTERS
        .iter()
        .position(|n| *n == base)?;
    let i = u8::try_from(i).ok()?;
    gx_ir::effect::plain_counter_id(i).map(|_| Counter::Plain(i))
}

/// The [`Counter::Rare`] the parser's counter name `name` is, if few cards use it (CR 122.1;
/// `gx_ir::effect::RARE_COUNTERS`).
fn rare(name: &str) -> Option<Counter> {
    let i = gx_ir::effect::RARE_COUNTERS.binary_search(&name.strip_suffix("Counter")?);
    u8::try_from(i.ok()?).ok().map(Counter::Rare)
}

/// The [`Counter::Keyword`] the parser's counter name `name` is, if it is a
/// keyword counter (CR 122.1b; `gx_ir::effect::KEYWORD_COUNTERS`).
fn keyword(name: &str) -> Option<Counter> {
    let base = name.strip_suffix("Counter")?;
    let i = gx_ir::effect::KEYWORD_COUNTERS
        .iter()
        .position(|n| *n == base)?;
    u8::try_from(i).ok().map(Counter::Keyword)
}

/// The one removal of a `RemoveCounters`.
fn removal(a: &Value) -> Result<Effect, Refusal> {
    let [r] = a.get("removals").and_then(Value::arr).unwrap_or(&[]) else {
        return Err(shape("counter removals"));
    };
    if !matches!(r.get("selection"), None | Some(Value::Null)) {
        return Err(shape("counter removal selection"));
    }
    let player = r.get("player").unwrap_or(&Value::Null);
    if node_kind(player) != Some("AbilityController") {
        return Err(shape("counter remover"));
    }
    let rec = r.get("recipients").unwrap_or(&Value::Null);
    let amount = r.get("amount").unwrap_or(&Value::Null);
    if node_kind(rec) == Some("Players") {
        return lost(args(rec), r.get("kind"), amount);
    }
    if node_kind(rec) != Some("Objects") {
        return Err(shape("counter removal recipients"));
    }
    let on = set(args(rec))?;
    let k = match r.get("kind").unwrap_or(&Value::Null) {
        // "Remove all counters from it": every kind, each by its own number (CR 122.1).
        Value::Null if matches!(amount, Value::Str(s) if s == "All") => {
            return Ok(Effect::CountersWhole(on, Counter::EachKind, true));
        }
        // CR 608.2d: "remove a counter from it", a kind its controller picks as it resolves.
        Value::Null => {
            return picked::some_off(&on, amount, None)
                .unwrap_or_else(|| picked::one_off(&on, amount));
        }
        k => object_kind(k)?,
    };
    if let Some(e) = picked::some_off(&on, amount, Some(k)) {
        return e;
    }
    let count = match (amount, &on) {
        (Value::Str(s), ObjSet::One(o)) if s == "All" && *o != ObjRef::EventOther => {
            Num::Expr(Box::new(Expr::CountersOn(Some(k), *o)))
        }
        // Each object of a set loses every counter of the kind it has (CR 122.1), and so does the one a text
        // is followed about in place of its event: it is still there (CR 614.6).
        (Value::Str(s), _) if s == "All" => {
            return Ok(Effect::CountersWhole(on, k, true));
        }
        _ => match amount.get("Count").and_then(|c| c.get("Exactly")) {
            Some(n) => filter::number(n)?,
            None => return Err(shape("counter removal amount")),
        },
    };
    Ok(Effect::RemoveCounters(on, k, count))
}

/// "Each opponent loses all counters", "target player loses all rad counters" (CR 122.1).
fn lost(players: &Value, k: Option<&Value>, amount: &Value) -> Result<Effect, Refusal> {
    if amount.str() != Some("All") {
        return Err(shape("counter removal amount"));
    }
    let k = match k {
        None | Some(Value::Null) => Counter::EachKind,
        Some(k) => kind(k)?,
    };
    if k != Counter::EachKind && !k.on_player() {
        return Err(shape("counter removal recipients"));
    }
    Ok(Effect::LosePlayerCounters(filter::player_set(players)?, k))
}

/// The number of each object by itself: its property, or "the difference" of its power and its base
/// power (CR 208.4b).
fn own_number(v: &Value) -> Option<OwnNumber> {
    if let Some(p) = super::arith::own_property(v) {
        return Some(OwnNumber::Prop(p));
    }
    let of = |v: &Value, p| {
        let a = args(v);
        node_kind(v) == Some("ObjectProperty")
            && a.get("property").and_then(Value::str) == Some(p)
            && a.get("information").and_then(Value::str) == Some("CurrentOrLastKnown")
            && a.get("object").and_then(node_kind) == Some("Affected")
    };
    match args(v).arr()? {
        [now, base] if node_kind(v) == Some("Subtract") => {
            (of(now, "Power") && of(base, "BasePower")).then_some(OwnNumber::PowerOverBase)
        }
        _ => None,
    }
}

/// `PutCountersEach`: counters on each of some objects, as many as that
/// object's own number (CR 122.1, 608.2c, 608.2f), or "up to" a constant (CR 608.2d).
fn each(a: &Value) -> Result<Effect, Refusal> {
    if null(a.get("objects")) {
        return Err(shape("counters each objects"));
    }
    let objects = a.get("objects").unwrap_or(&Value::Null);
    let counter = object_kind(a.get("kind").unwrap_or(&Value::Null))?;
    if matches!(a.get("up_to"), Some(Value::Bool(true))) {
        let most = a.get("amount").and_then(super::constant);
        let most = most.and_then(|n| u8::try_from(n).ok()).filter(|&n| n > 0);
        let most = most.ok_or_else(|| shape("counters each amount"))?;
        let pick = Num::Expr(Box::new(Expr::PickNumber(0, most)));
        let k = super::each_object::fresh_binding()?;
        return super::each_object::for_each_set(k, objects, true, |o| {
            Ok(vec![
                Effect::BindValue(gx_ir::arith::CHOSEN_NUMBER, pick.clone()),
                Effect::AddCounters {
                    on: ObjSet::One(o),
                    counter,
                    count: Num::Expr(Box::new(Expr::ChosenNumber)),
                },
            ])
        });
    }
    let on = set(objects)?;
    let Some(count) = own_number(a.get("amount").unwrap_or(&Value::Null)) else {
        return Err(shape("counters each amount"));
    };
    Ok(Effect::AddCountersEach { on, counter, count })
}

/// The kind named (CR 122.1). None is named by "its counters", which are `every` one of each
/// kind, and by "a counter", whose kind a player picks.
fn one_kind(a: &Value, every: bool) -> Result<Counter, Refusal> {
    match a.get("kind").unwrap_or(&Value::Null) {
        Value::Null if every => Ok(Counter::EachKind),
        Value::Null => Err(shape("moved counter kind")),
        k => object_kind(k),
    }
}

/// The one object of a set: a reference, or the object the trigger fired for.
fn one_object(v: Option<&Value>) -> Result<ObjRef, Refusal> {
    match set(v.unwrap_or(&Value::Null))? {
        ObjSet::One(o) => Ok(o),
        ObjSet::EventGroup => Ok(ObjRef::EventSubject),
        _ => Err(shape("moved counters' object")),
    }
}

/// The object set of a recipient, `None` for players (CR 122.1f).
fn objects(v: Option<&Value>) -> Option<&Value> {
    v.filter(|v| node_kind(v) == Some("Objects")).map(args)
}

/// `MoveCounters` (CR 122.5).
fn moved(a: &Value) -> Result<Effect, Refusal> {
    let actor = filter::player_set(a.get("actor").unwrap_or(&Value::Null))?;
    if actor != PlayerSet::One(PlayerRef::You) {
        return Err(shape("counter mover"));
    }
    let amount = a.get("amount").unwrap_or(&Value::Null);
    if amount.str() == Some("AnyNumber") {
        let kind = match a.get("kind") {
            None | Some(Value::Null) => None,
            Some(k) => Some(object_kind(k)?),
        };
        return Ok(Effect::PickedCounters(Box::new(PickedCounters {
            from: set(a.get("from").unwrap_or(&Value::Null))?,
            to: Some(set(a.get("to").unwrap_or(&Value::Null))?),
            kind,
            most: None,
        })));
    }
    let count = match (amount.str(), amount.get("Exactly")) {
        // Wrong lowering (CR 122.5): every counter of the kind moves, not one.
        (Some("One"), _) if toggle::on("one-moved-counter-is-all") => None,
        (Some("One"), _) => Some(Num::Fixed(1)),
        (Some("All"), _) => None,
        (_, Some(n)) => Some(number(n)?),
        _ => return Err(shape("moved counter amount")),
    };
    let (from, to) = (one_object(a.get("from"))?, one_object(a.get("to"))?);
    if null(a.get("kind")) && count == Some(Num::Fixed(1)) {
        return Ok(picked::effect(
            CounterHolder::Object(from),
            CounterAct::Move(to),
        ));
    }
    Ok(Effect::MoveCounters {
        from,
        to,
        counter: one_kind(a, count.is_none())?,
        count,
    })
}

/// `DuplicateCounters` of one kind: as many as `from` has, or had as it left (CR 122.8).
fn copied(a: &Value) -> Result<Effect, Refusal> {
    if a.get("copies").and_then(Value::str) != Some("All") {
        return picked::more(a);
    }
    let k = one_kind(a, true)?;
    let named = (k != Counter::EachKind).then_some(k);
    let from_on = a
        .get("from")
        .and_then(|f| f.get("On"))
        .unwrap_or(&Value::Null);
    if node_kind(from_on) == Some("Players") {
        return copied_player(a, k);
    }
    let from = one_object(objects(a.get("from").and_then(|f| f.get("On"))))?;
    let on = set(objects(a.get("to")).unwrap_or(&Value::Null))?;
    let count = if toggle::on("copied-counters-are-one") {
        // Wrong lowering (CR 122.8): one counter, not as many as the object had.
        Num::Fixed(1)
    } else {
        Num::Expr(Box::new(Expr::CountersOn(named, from)))
    };
    Ok(Effect::AddCounters {
        on,
        counter: k,
        count,
    })
}

/// `DuplicateCounters` of counters on a player (CR 122.1f, 122.8, 701.10e): as many as `from`
/// has of the named kind, or of each kind it has onto itself.
fn copied_player(a: &Value, k: Counter) -> Result<Effect, Refusal> {
    let refuse = || shape("counter copies elsewhere");
    if k != Counter::EachKind && !k.on_player() {
        return Err(refuse());
    }
    let from_on = a
        .get("from")
        .and_then(|f| f.get("On"))
        .unwrap_or(&Value::Null);
    let from = filter::player_set(args(from_on))?;
    let to_val = a.get("to").unwrap_or(&Value::Null);
    if node_kind(to_val) != Some("Players") {
        return Err(refuse());
    }
    let to = filter::player_set(args(to_val))?;
    if k == Counter::EachKind && from != to {
        return Err(refuse());
    }
    Ok(Effect::PutPlayerCounters {
        players: to,
        counter: k,
        count: Num::Expr(Box::new(Expr::PlayerCounters(k, from))),
    })
}

/// `ChangeSpell` of one spell to enter with more counters (CR 614.1c, 614.12), or to gain
/// sunburst or bloodthirst, which say the same (CR 702.44a, 702.54a); `None` for any other change.
pub(super) fn spell_enters_with(a: &Value) -> Option<Result<Effect, Refusal>> {
    let [c] = field(a, "changes").arr()? else {
        return None;
    };
    let x = args(c);
    let gains = (node_kind(c) == Some("GrantAbility") && node_kind(x) == Some("Mechanic"))
        .then(|| args(x))
        .filter(|m| ["cost", "filter"].iter().all(|k| null(m.get(k))));
    let burst = gains
        .is_some_and(|m| field(m, "mechanic").str() == Some("Sunburst") && null(m.get("amount")));
    let thirst = gains
        .filter(|m| field(m, "mechanic").str() == Some("Bloodthirst"))
        .and_then(super::mech::kw3::bloodthirst::given);
    if !burst && thirst.is_none() && node_kind(c) != Some("EntersWithCounters") {
        return None;
    }
    let spell = field(a, "subject").get("One")?;
    // The spell the trigger is about, or one a reference names.
    let on = match node_kind(spell) {
        Some("EventSubject") => Ok(ObjRef::EventSubject),
        _ => filter::obj_ref(spell),
    };
    Some(on.and_then(|o| {
        if burst {
            let n = Num::Expr(Box::new(Expr::ManaSpentColours(o)));
            return Ok(Effect::SpellEntersWith(o, Counter::Charge, n));
        }
        if let Some(n) = thirst {
            return Ok(Effect::SpellEntersWith(o, Counter::PlusOne, n));
        }
        let (k, n) = (object_kind(field(x, "kind"))?, field(x, "amount"));
        // The kind's one row that asks what the spell enters as is sunburst's.
        if k == Counter::Charge || !settled(n) {
            return Err(shape("spell enters with"));
        }
        Ok(Effect::SpellEntersWith(o, k, number(n)?))
    }))
}

/// Whether the amount `n` is the same as the ability resolves and as the spell enters: a number,
/// what was paid for a spell, its mana value or X, or what an earlier instruction did. Any other
/// is read as the spell enters (CR 614.12), later than an instruction of the ability could.
fn settled(n: &Value) -> bool {
    let a = args(n);
    match node_kind(n) {
        Some("Constant" | "ManaSpent" | "Earlier" | "Performed") => true,
        Some("ObjectProperty") => {
            matches!(
                node_kind(field(a, "property")).or(field(a, "property").str()),
                Some("ManaValue" | "SpellX")
            )
        }
        Some("Add" | "Subtract" | "Multiply") => a.arr().is_some_and(|v| v.iter().all(settled)),
        Some("CountObjects") => {
            node_kind(a) == Some("Matching")
                && node_kind(field(args(a), "objects")) == Some("Transition")
        }
        // The cards an earlier instruction revealed (`lanes::shown_set`).
        Some("Aggregate") => node_kind(field(a, "objects")) == Some("Observed"),
        _ => false,
    }
}
