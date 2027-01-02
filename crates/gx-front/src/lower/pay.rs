//! `gx-front::lower::pay`: the pay lowering family: "you may pay [cost]; if you do, [effect]" and "pay [cost]; if you do, [effect]" (CR 118.1, 118.12, 608.2c).
//!
//! A `PayCost` operation whose payer is the ability's controller lowers to
//! [`Effect::Pay`] when the payment is optional and [`Effect::PayMust`] when
//! it is not (CR 118.12): no yes-or-no is posed for a must, but `Cond::Paid`
//! says whether the cost could be paid. The cost is the activation cost
//! lowering's (`super::ability::cost`: mana, sacrifice, discard, life).
//! A `PaymentChosen` condition lowers to [`Cond::Paid`] with the payment's
//! number. The numbers are the instruction results the parser gives in
//! order of appearance in an ability, which is the order `gx-compile` lays
//! its payments out in.
//!
//! A payer other than the controller (the controller of a target, a target
//! player, the triggering event's player, a bound player) lowers to
//! [`Effect::PayBy`] (CR 118.12): "counter target spell unless its
//! controller pays {2}".
//!
//! Refused by name, so each is counted: a payer the player lowering does
//! not take (`shape:pay other player`), a payment that does not say whether it is
//! optional (`shape:pay mandatory`: nothing is optional unless the release
//! says so). A cost part the activation cost lowering does not take refuses
//! by its `CostPart::` kind as an activation's does.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

mod counted;
pub(super) mod moved;
pub(super) mod number;

use super::{Refusal, args, field, holds, kind, node, shape};
use crate::json::Value;
use gx_ir::change::Change;
use gx_ir::continuous::Continuous;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::pay::{Pay, PayBy};

/// Whether the family takes an operation of kind `kind` with arguments
/// `a`. [`effect`] answers `None` for every other op, so those keep today's
/// arm; an op added here lowers through [`effect`] only.
pub fn takes(kind: &str, a: &Value) -> bool {
    kind == "PayCost" || (kind == "PayAnyAmount" && any_of(a, "Energy")) || times(kind, a).is_some()
}

/// Whether operation `op` is a payment that a "when you do" may wait for (CR 118.12, 603.12), evidence X too.
pub(super) fn is_payment(op: &Value) -> bool {
    let pays = ["PayCost", "PayAnyAmount", "PayRepeatedly"];
    kind(op).is_some_and(|k| pays.contains(&k)) || evidence_x(op)
}

/// Whether `op` collects evidence X (CR 701.59a): its player picks the X as they do it (CR 107.3f).
fn evidence_x(op: &Value) -> bool {
    let of = args(op)
        .get("action")
        .and_then(|k| k.get("CollectEvidence"));
    of.and_then(|x| x.get("amount")).and_then(kind) == Some("AnnouncedX")
}

/// The trigger `op` that waits for result `r` of `ins`: where that is evidence X, its X is the one picked then
/// (CR 107.3f, 603.12).
pub(super) fn x_collected(ins: &[Value], op: &Value, r: i64) -> Value {
    let of = super::results::alone(ins, r).is_some_and(|m| evidence_x(m.op));
    super::replace_nodes(op, &mut |v| {
        (of && kind(v) == Some("AnnouncedX")).then(|| node("BoundValue", Value::Int(r)))
    })
}

/// The most times the controller may pay the cost of `a`, a `PayRepeatedly` with a printed bound (CR 603.12a).
fn times(op: &str, a: &Value) -> Option<u8> {
    let yours = op == "PayRepeatedly" && kind(field(a, "player")) == Some("AbilityController");
    let most = super::constant(field(a, "at_most")).filter(|_| yours)?;
    u8::try_from(most).ok()
}

/// Whether `a`, a `PayAnyAmount`, is the controller's payment of `resource`.
pub(super) fn any_of(a: &Value, resource: &str) -> bool {
    let actor = field(a, "actor");
    field(a, "resource").str() == Some(resource)
        && kind(actor) == Some("One")
        && kind(args(actor)) == Some("AbilityController")
}

/// The effect an operation of kind `kind` with arguments `a` lowers to, or
/// `None` for today's arm and refusal (`super::ability::effect` asks for
/// every op): `None` for an op the family does not [`takes`].
pub fn effect(kind: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    if !takes(kind, a) {
        return None;
    }
    if kind == "PayAnyAmount" {
        // CR 107.14, 118.12: the pick of a number, energy a unit.
        let cost = Cost {
            parts: vec![CostPart::PayEnergyAnyAmount],
        };
        return Some(Ok(Effect::Pay(Box::new(Pay { cost }))));
    }
    if let Some(most) = times(kind, a) {
        return Some(cost(field(a, "cost")).and_then(|mut cost| {
            let [CostPart::Mana(m)] = &cost.parts[..] else {
                return Err(shape("pay several times"));
            };
            cost.parts = vec![CostPart::ManaUpToTimes(*m, most)];
            Ok(Effect::Pay(Box::new(Pay { cost })))
        }));
    }
    Some(pay(a))
}

/// The cost `c` of an instruction or a rule, with a number that is counted as it is paid (CR 118.12, 508.1h).
pub(super) fn cost(c: &Value) -> Result<Cost, Refusal> {
    counted::cost(c).unwrap_or_else(|| super::ability::cost(c))
}

/// One `PayCost` (CR 118.12): the payer's payment, optional or not. A
/// payer other than the ability's controller ("unless its controller
/// pays") lowers to [`Effect::PayBy`]; a payer the player lowering does not
/// take, or a set of players ("any player may pay"), keeps
/// `shape:pay other player`.
fn pay(a: &Value) -> Result<Effect, Refusal> {
    let payer = match super::kind(field(a, "player")) {
        Some("AbilityController") => None,
        _ => match super::filter::player_ref(field(a, "player")) {
            Ok(PlayerRef::You) => None,
            Ok(p) => Some(p),
            Err(_) => return Err(shape("pay other player")),
        },
    };
    // A payment that does not say it is optional is not optional (CR 118.12).
    let optional = match a.get("optional") {
        Some(Value::Bool(optional)) => *optional,
        _ => return Err(shape("pay mandatory")),
    };
    let c = field(a, "cost");
    let cost = match chosen_x(c).or_else(|| any_energy(c)) {
        Some(cost) => cost?,
        None => cost(c)?,
    };
    if cost.parts.is_empty() {
        return Err(shape("pay empty cost"));
    }
    if let Some(payer) = payer {
        // Wrong lowering (scenario mutant): the controller pays instead.
        if crate::toggle::on("pay-other-player-is-you") {
            let pay = Box::new(Pay { cost });
            return Ok(if optional {
                Effect::Pay(pay)
            } else {
                Effect::PayMust(pay)
            });
        }
        return Ok(Effect::PayBy(Box::new(PayBy {
            payer,
            pay: Pay { cost },
            must: !optional,
        })));
    }
    let pay = Box::new(Pay { cost });
    // Wrong lowering (scenario mutant): the forage is forced, never asked.
    let forced = crate::toggle::on("pay-by-doing-forage-forced")
        && matches!(field(a, "cost").get("parts").and_then(Value::arr), Some([p]) if p.get("PlayerAction").is_some());
    Ok(if optional && !forced {
        Effect::Pay(pay)
    } else {
        Effect::PayMust(pay)
    })
}

/// An act of a player inside an effect that the card data spells as a payment, with what follows
/// "if they do" and "if they don't".
struct Act<'a> {
    /// The player asked, when it is not the controller.
    who: Option<&'a Value>,
    asked: bool,
    /// The instructions the act is.
    steps: Vec<Value>,
    then: &'a [Value],
    declined: &'a [Value],
}

/// "You may tap it. If you do, ...", "remove a counter from it. If you do, ...": the instruction pair at
/// `at` in `ins` as the steps it is, where the cost lowering has no part for the act (CR 118.12, 608.2c).
/// Whether it was done is whether it could be and was chosen, whatever became of it (CR 118.3, 118.11):
/// the pair is an `If` of [`Cond::Can`] of the act, with the question of a "you may" inside it, and what "if
/// they don't" says is told on a no and where the act can't be done. Called by `lanes::pay_by_doing`.
pub(in crate::lower) fn act(ins: &[Value], at: usize) -> Option<Result<Vec<Effect>, Refusal>> {
    let x = act_of(ins, at)?;
    let since = crate::fields::mark();
    let mut done = x.steps.clone();
    done.extend(x.then.iter().cloned());
    let res = act_effects(&x, &done, looked(ins, at, &x.steps));
    if res.is_ok() && crate::fields::is_armed() {
        let steps = &done[x.steps.len()..];
        (x.then.iter().zip(steps)).for_each(|(o, n)| crate::fields::read_rewritten(since, o, n));
    }
    Some(res)
}

/// Whether the act `steps` begins with the look at a hand that the instruction before `at` is: the card data says it
/// twice, and it is one look (CR 701.20e).
fn looked(ins: &[Value], at: usize, steps: &[Value]) -> bool {
    let of = |x: &Value| field(args(x), "operation").clone();
    let before = at.checked_sub(1).and_then(|i| ins.get(i)).map(of);
    before.is_some_and(|b| kind(&b) == Some("LookAt") && steps.first().map(of) == Some(b))
}

/// The act `then` as one choice of up to one card, where it is one card picked and moved and nothing after it is about
/// anything but that card: "you may exile a card from it" asks for the card and not for a yes first (CR 608.2d).
fn one_list(then: &mut [Effect]) -> bool {
    let [Effect::Pick(x), Effect::Kept(k, put), rest @ ..] = then else {
        return false;
    };
    let of = matches!(&**put, Effect::Move(ObjSet::Moved(p), _) if *p == x.keep);
    let about = |e: &Effect| {
        matches!(e, Effect::PlayGrant(g)
            if matches!(&g.cards, ObjSet::Moved(r) | ObjSet::MovedWhere(r, _) if r == k))
    };
    let one = of && !x.up_to && x.n == Some(gx_ir::value::Value::Fixed(1));
    if !one || rest.is_empty() || !rest.iter().all(about) {
        return false;
    }
    x.up_to = true;
    true
}

/// `seen`: its first step was done before it ([`looked`]).
fn act_effects(x: &Act<'_>, done: &[Value], seen: bool) -> Result<Vec<Effect>, Refusal> {
    use super::ability::instructions;
    use crate::toggle::on;
    let mut then = instructions(done)?;
    if seen && matches!(then.first(), Some(Effect::LookAtHand(_))) {
        then.remove(0);
    }
    // Wrong lowerings (scenario mutants): what "if they don't" says is lost, nobody is asked, or the
    // controller is asked in place of the player.
    let declined = match on("pay-by-doing-else-dropped") {
        true => vec![],
        false => instructions(x.declined)?,
    };
    let asked = x.asked && !on("pay-by-doing-not-asked");
    let who = x.who.filter(|_| !on("pay-by-doing-asks-controller"));
    if asked && who.is_none() && declined.is_empty() && one_list(&mut then) {
        return Ok(then);
    }
    let first = then.first().ok_or_else(|| shape("act of nothing"))?;
    // A transfer of control, or a payment with more beside it, stays refused: no card has one, so no board
    // plays it.
    let control = |c: &Continuous| c.changes.contains(&Change::Control);
    let transfer = match first {
        Effect::GainControlThen(..) => true,
        Effect::Continuous(c) => control(c),
        _ => false,
    };
    if transfer || x.asked && matches!(first, Effect::PayMust(..)) {
        return Err(shape("act of a transfer or a payment"));
    }
    let cond = Cond::Can(Box::new(first.clone()));
    let who = match who {
        Some(p) => Some(super::filter::player_ref(p)?),
        None => None,
    };
    let then = match (asked, who) {
        (false, _) => then,
        (true, None) if declined.is_empty() => vec![Effect::May(then)],
        (true, None) => vec![Effect::MayElse(Box::new([then, declined.clone()]))],
        (true, Some(who)) => vec![Effect::MayByElse(who, Box::new([then, declined.clone()]))],
    };
    Ok(vec![Effect::If {
        cond,
        then,
        otherwise: declined,
    }])
}

/// The pair at `at`, when its payment is one act no cost part is read for.
fn act_of(ins: &[Value], at: usize) -> Option<Act<'_>> {
    use super::lanes::m1p_implied::UNREAD;
    use super::lanes::pay_by_doing::instrs;
    let (paid, iff) = (ins.get(at)?, ins.get(at + 1)?);
    let op = field(args(paid), "operation");
    if kind(paid) != Some("Effect") || kind(iff) != Some("If") || kind(op) != Some("PayCost") {
        return None;
    }
    let a = args(op);
    let Value::Bool(asked) = field(a, "optional") else {
        return None;
    };
    let payer = field(a, "player");
    let [part] = field(field(a, "cost"), "parts").arr()? else {
        return None;
    };
    // A part the cost lowering reads is a cost.
    if pay(a).is_ok() {
        return None;
    }
    let cond = field(args(iff), "condition");
    let chosen =
        |c: &Value| kind(c) == Some("PaymentChosen") && args(c) == field(args(paid), "result");
    let (then, declined) = match kind(cond) {
        Some("Not") if chosen(args(cond)) => ("otherwise", "then"),
        _ if chosen(cond) => ("then", "otherwise"),
        _ => return None,
    };
    let [then, declined] = [then, declined].map(|k| instrs(field(args(iff), k)));
    // A payment's number counts the payments in order, and this one no longer is.
    let pays = |x: &Value| {
        ["PayCost", "PaymentChosen", "CostObjects"]
            .iter()
            .any(|k| holds(x, k))
    };
    let beside = ins
        .iter()
        .enumerate()
        .any(|(i, x)| i != at && i != at + 1 && pays(x));
    if beside || then.iter().chain(declined).any(pays) {
        return None;
    }
    let steps = Value::Arr(act_steps(
        part,
        (payer, field(args(paid), "result").int()?),
    )?);
    // The act and what follows are one effect, and what it moved is named by its place: an offer to
    // play what a step after the act found would offer what the act moved (CR 608.2c).
    let does = |x: &Value, k: &str| kind(field(args(x), "operation")) == Some(k);
    let read = |x: &Value| matches!(field(args(x), "result"), Value::Int(n) if *n < UNREAD);
    let offered = then.iter().any(read) && then.iter().any(|x| does(x, "PlayCards"));
    if offered && steps.arr()?.iter().any(|x| does(x, "Move")) {
        return None;
    }
    let found = super::lanes::m1_thisway::map_node(&steps, &mut |x| Ok(where_it_went(x))).ok()?;
    let steps = found.as_ref().unwrap_or(&steps).arr()?.to_vec();
    // What an earlier step moved, of the body or of the act, is named by that step's place, the act
    // being the "you may" it stands for (CR 608.2c).
    let body = object(vec![("instructions", Value::Arr(steps))]);
    let may = object(vec![("body", body.clone()), ("decider", payer.clone())]);
    let mut placed = ins[..at].to_vec();
    placed.push(node("Optional", may));
    let named = super::lanes::m1_thisway::body_arm(&placed, at, &body).ok()?;
    let steps = instrs(named.as_ref().unwrap_or(&body)).to_vec();
    Some(Act {
        who: (kind(payer) != Some("AbilityController")).then_some(payer),
        asked: *asked,
        steps,
        then,
        declined,
    })
}

fn object(members: Vec<(&str, Value)>) -> Value {
    Value::Obj(members.into_iter().map(|(k, v)| (k.into(), v)).collect())
}

fn step(k: &str, a: Value, r: i64) -> Value {
    node(
        "Effect",
        object(vec![("operation", node(k, a)), ("result", Value::Int(r))]),
    )
}

/// The choice by `player` of `n` of `objects`.
fn pick_of(n: &Value, objects: Value, player: &Value) -> Value {
    object(vec![
        ("constraints", Value::Arr(vec![])),
        ("count", object(vec![("Exactly", n.clone())])),
        ("objects", objects),
        ("player", player.clone()),
    ])
}

/// "Put two cards your opponents own from exile into their owners' graveyards": the choice among the
/// exiled cards and the move of what was chosen, all at once (CR 118.3, 406.6, 608.2d). `r`, the payment's
/// result, names the choice.
fn act_of_exiled(part: &Value, (payer, r): (&Value, i64)) -> Option<Vec<Value>> {
    let one = node("Constant", Value::Int(1));
    let (part, n) = match part.get("Repeated") {
        // Wrong lowering (scenario mutant): one card is put, however many the act names.
        Some(x) if crate::toggle::on("pay-by-doing-exiled-puts-one") => (field(x, "part"), &one),
        Some(x) => (field(x, "part"), field(x, "times")),
        None => (part, &one),
    };
    let from = part.get("ExiledToGraveyard")?;
    if kind(from) != Some("Zone")
        || field(args(from), "scope").get("Shared")?.str() != Some("Exile")
    {
        return None;
    }
    let as_it_is = ["counters", "states"].map(|k| (k, Value::Arr(vec![])));
    let to = object(vec![("OwnersGraveyard", object(as_it_is.into()))]);
    let put = object(vec![
        ("destination", to),
        ("objects", node("Selected", Value::Int(r))),
        ("qualifiers", Value::Arr(vec![])),
    ]);
    Some(vec![
        step("ChooseObjects", pick_of(n, from.clone(), payer), r),
        step("Move", put, u32::MAX.into()),
    ])
}

/// "Put two cards from your graveyard on the bottom of your library": the choice of that many cards of a zone of
/// the payer's and the move of them, all at once (CR 118.3, 401.4, 608.2d). One card is `pay::moved`'s.
fn act_of_moved(part: &Value, (payer, r): (&Value, i64)) -> Option<Vec<Value>> {
    let mv = part.get("Move")?;
    let [sel] = field(mv, "selections").arr()? else {
        return None;
    };
    let (n, from) = (field(sel, "choose").get("Exactly")?, field(sel, "objects"));
    if kind(from) != Some("Zone") || kind(n) != Some("Constant") {
        return None;
    }
    // Wrong lowering (scenario mutant): one card is put, however many the act names.
    let one = node("Constant", Value::Int(1));
    let n = if crate::toggle::on("pay-by-doing-exiled-puts-one") {
        &one
    } else {
        n
    };
    let put = object(vec![
        ("destination", field(mv, "destination").clone()),
        ("objects", node("Selected", Value::Int(r))),
        ("qualifiers", Value::Arr(vec![])),
    ]);
    Some(vec![
        step("ChooseObjects", pick_of(n, from.clone(), payer), r),
        step("Move", put, u32::MAX.into()),
    ])
}

/// "Remove a counter from each of two creatures you control": the choice among those that have one and
/// the removal from what was chosen (CR 118.3, 122.1, 608.2d). `r`, the payment's result, names the choice.
fn act_of_picks(removals: &Value, r: i64) -> Option<Vec<Value>> {
    use super::lanes::m1_thisway::with;
    let [one] = removals.arr()? else {
        return None;
    };
    let (sel, rec) = (field(one, "selection"), field(one, "recipients"));
    let from = args(rec);
    let n = field(sel, "count").get("Exactly")?;
    let each = field(field(one, "amount"), "Count").get("Exactly")?;
    if kind(rec) != Some("Objects")
        || kind(from) != Some("Zone")
        || kind(field(sel, "player")) != Some("AbilityController")
    {
        return None;
    }
    let has = object(vec![
        ("comparison", Value::Str("GreaterOrEqual".into())),
        ("kind", field(one, "kind").clone()),
        ("value", each.clone()),
    ]);
    let both = vec![field(args(from), "filter").clone(), node("Counters", has)];
    let from = with(args(from), "filter", node("AllOf", Value::Arr(both)));
    let pick = pick_of(n, node("Zone", from), field(sel, "player"));
    let chosen = node("Objects", node("Selected", Value::Int(r)));
    let off = with(&with(one, "selection", Value::Null), "recipients", chosen);
    let off = object(vec![("removals", Value::Arr(vec![off]))]);
    Some(vec![
        step("ChooseObjects", pick, r),
        step("RemoveCounters", off, u32::MAX.into()),
    ])
}

/// The card an event's object became, spelled as the first of the graveyard's that is that card: the card
/// itself, which is one object only while it is there (CR 400.7e).
fn where_it_went(x: &Value) -> Option<Value> {
    let from = field(args(x), "objects");
    let inside = field(args(from), "objects");
    let one = kind(x) == Some("Query")
        && kind(from) == Some("InZone")
        && field(args(from), "zone").str() == Some("Graveyard")
        && kind(inside) == Some("One")
        && kind(args(inside)) == Some("EventDestination");
    one.then(|| args(inside).clone())
}

/// The instructions a cost part of `payer` is when it is an act: a tap or an untap, counters taken off,
/// a move, exiled cards put into graveyards, a sacrifice, a draw, counters put, or the action of a player.
fn act_steps(part: &Value, (payer, r): (&Value, i64)) -> Option<Vec<Value>> {
    let whole = |x: &Value| {
        let [sel] = field(x, "selections").arr()? else {
            return None;
        };
        let all = matches!(field(sel, "choose"), Value::Null);
        all.then(|| field(sel, "objects").clone())
    };
    let who = || node("One", payer.clone());
    let chosen = act_of_exiled(part, (payer, r)).or_else(|| act_of_moved(part, (payer, r)));
    if chosen.is_some() {
        return chosen;
    }
    let (k, a) = if let Some(x) = part.get("ChangeTapState") {
        let objects = whole(x).filter(|_| matches!(field(x, "symbol"), Value::Bool(false)))?;
        let tapped = field(x, "tapped").clone();
        ("SetTapped", vec![("objects", objects), ("tapped", tapped)])
    } else if let Some(steps) =
        (part.get("RemoveCounters")).and_then(|x| act_of_picks(field(x, "removals"), r))
    {
        return Some(steps);
    } else if let Some(x) = part.get("RemoveCounters") {
        (
            "RemoveCounters",
            vec![("removals", field(x, "removals").clone())],
        )
    } else if let Some(x) = part.get("Move") {
        let to = ("destination", field(x, "destination").clone());
        let none = ("qualifiers", Value::Arr(vec![]));
        ("Move", vec![to, ("objects", whole(x)?), none])
    } else if let Some(x) = part.get("Sacrifice") {
        let objects = field(x, "objects").clone();
        if !matches!(field(x, "choose"), Value::Null) || kind(&objects) != Some("One") {
            return None;
        }
        ("Sacrifice", vec![("objects", objects), ("players", who())])
    } else if let Some(x) = part.get("Draw") {
        (
            "Draw",
            vec![("amount", field(x, "count").clone()), ("players", who())],
        )
    } else if let Some(x) = part.get("PutCounters") {
        ("PutCounters", vec![("placements", x.clone())])
    } else {
        let act = part
            .get("PlayerAction")
            .filter(|x| field(x, "player") == payer)?;
        let steps = field(field(act, "body"), "instructions").arr()?;
        // The one card that chooses a colour so is `pay_by_doing`'s; no board plays another player's choice.
        let chooses = |x: &Value| kind(field(args(x), "operation")) == Some("ChooseValue");
        return (!steps.iter().any(chooses)).then(|| steps.to_vec());
    };
    Some(vec![step(k, object(a), u32::MAX.into())])
}

/// "That player" after another player's payment (CR 118.12): the parser reads
/// the damage a payment's consequence deals to "that player" as the source's
/// controller, but the payer is the player the text names. After a
/// [`Effect::PayBy`] whose payer is a target or a target's controller (a
/// player the payment does not move), that recipient names the payer.
pub fn that_player(effects: &mut [Effect]) {
    let mut payer = None;
    for e in effects {
        match e {
            Effect::PayBy(x) => {
                payer = matches!(
                    x.payer,
                    PlayerRef::Target(_) | PlayerRef::ControllerOf(ObjRef::Target(_))
                )
                .then_some(x.payer);
            }
            e => {
                if let Some(p) = payer {
                    retarget(e, p);
                }
            }
        }
    }
}

/// `e` (and the arms of an `If`) with damage to the source's controller dealt to `p`.
fn retarget(e: &mut Effect, p: PlayerRef) {
    match e {
        Effect::Damage {
            to: Recipient::Players(set @ PlayerSet::One(PlayerRef::ControllerOf(ObjRef::Source))),
            ..
        } => *set = PlayerSet::One(p),
        Effect::If {
            then, otherwise, ..
        } => then
            .iter_mut()
            .chain(otherwise)
            .for_each(|e| retarget(e, p)),
        _ => {}
    }
}

/// The two energy costs whose amount the payer picks (CR 107.14, 118.12), each
/// the one cost part: "one or more {E}" (`EnergyOneOrMore`, no 0) is
/// `CostPart::PayEnergyOneOrMore`; a player action by the controller whose body
/// is the pick of any amount of energy (0 too, CR 107.1c) is
/// `CostPart::PayEnergyAnyAmount`, the cost of the bare `PayAnyAmount`
/// instruction. `None` for any other cost.
fn any_energy(c: &Value) -> Option<Result<Cost, Refusal>> {
    let [part] = c.get("parts")?.arr()? else {
        return None;
    };
    if part.str() == Some("EnergyOneOrMore") {
        return Some(Ok(Cost {
            parts: vec![CostPart::PayEnergyOneOrMore],
        }));
    }
    let act = part.get("PlayerAction")?;
    if kind(field(act, "player")) != Some("AbilityController") {
        return None;
    }
    let [ins] = field(field(act, "body"), "instructions").arr()? else {
        return None;
    };
    let op = field(args(ins), "operation");
    (kind(ins) == Some("Effect") && kind(op) == Some("PayAnyAmount") && any_of(args(op), "Energy"))
        .then(|| {
            Ok(Cost {
                parts: vec![CostPart::PayEnergyAnyAmount],
            })
        })
}

/// The cost "{X}{R}" whose X is the payer's to pick as it is paid (CR 107.3f,
/// 118.12): one `ManaWithX` part with no defined value (`x` null), by the
/// controller. `None` for any other cost; a defined X (`x` set) is
/// [`counted::cost`]'s.
fn chosen_x(c: &Value) -> Option<Result<Cost, Refusal>> {
    let [part] = c.get("parts")?.arr()? else {
        return None;
    };
    let w = part.get("ManaWithX")?;
    if !w.get("x").is_none_or(|x| matches!(x, Value::Null)) {
        return None;
    }
    Some(
        super::ability::mana_cost(w.get("mana").unwrap_or(&Value::Null)).and_then(|m| {
            if m.x == 0 || !m.flex.is_empty() {
                return Err("CostPart::ManaWithX".into());
            }
            Ok(Cost {
                parts: vec![CostPart::ManaChosenX(m)],
            })
        }),
    )
}

/// The condition a `Condition` `c` that no other arm takes lowers to (a payment chosen or a player who did something, CR 608.2c), or `None` for today's `Condition::` refusal (`super::flow::condition`).
pub fn cond(c: &Value) -> Option<Result<Cond, Refusal>> {
    if kind(c) != Some("PaymentChosen") {
        return None;
    }
    // A malformed number keeps today's `Condition::PaymentChosen` refusal.
    let n = args(c).int().and_then(number::of)?;
    // Wrong lowering (scenario mutant): the step after a forage follows a no too.
    if crate::toggle::on("pay-by-doing-forage-rest-unconditional") {
        use gx_ir::value::{Cmp, Value as V};
        return Some(Ok(Cond::Compare(V::Fixed(0), Cmp::Eq, V::Fixed(0))));
    }
    Some(Ok(Cond::Paid(n)))
}

#[cfg(test)]
mod chosen_x_tests {
    use super::*;
    use crate::json::parse;

    fn cost(x: &str) -> Value {
        parse(
            format!(r#"{{"parts":[{{"ManaWithX":{{"mana":["X",{{"Color":"Red"}}],"x":{x}}}}}]}}"#)
                .as_bytes(),
        )
        .expect("sample JSON parses")
    }

    /// CR 107.3f, 118.12: an X with no defined value is picked as the cost is
    /// paid; a defined value is no pick.
    #[test]
    fn an_undefined_x_is_chosen_as_paid_and_a_defined_one_is_not() {
        let got = chosen_x(&cost("null")).expect("a ManaWithX cost");
        assert!(matches!(
            got.expect("lowers").parts.as_slice(),
            [CostPart::ManaChosenX(_)]
        ));
        assert!(chosen_x(&cost(r#"{"args":2,"kind":"Constant"}"#)).is_none());
    }
}

#[cfg(test)]
mod that_player_tests {
    use super::*;
    use gx_ir::flow::Cond;
    use gx_ir::value::Value;

    fn hit(to: PlayerRef) -> Effect {
        Effect::Damage {
            to: Recipient::Players(PlayerSet::One(to)),
            amount: Value::Fixed(5),
        }
    }

    fn after(payer: PlayerRef, to: PlayerRef) -> Vec<Effect> {
        let mut e = vec![
            Effect::PayBy(Box::new(PayBy {
                payer,
                pay: Pay {
                    cost: Cost {
                        parts: vec![CostPart::Tap],
                    },
                },
                must: false,
            })),
            Effect::If {
                cond: Cond::Not(Box::new(Cond::Paid(0))),
                then: vec![hit(to)],
                otherwise: Vec::new(),
            },
        ];
        that_player(&mut e);
        e
    }

    /// CR 118.12: "that player" after a payment by the controller of a target
    /// is that controller, where the parser named the source's controller.
    #[test]
    fn the_payer_is_that_player_after_its_payment() {
        let payer = PlayerRef::ControllerOf(ObjRef::Target(0));
        let e = after(payer, PlayerRef::ControllerOf(ObjRef::Source));
        let Effect::If { then, .. } = &e[1] else {
            panic!("{e:?}")
        };
        assert_eq!(then, &vec![hit(payer)]);
    }

    /// Other recipients, and a payer that is no target's player, are left as lowered.
    #[test]
    fn other_recipients_and_payers_stay() {
        let payer = PlayerRef::ControllerOf(ObjRef::Target(0));
        let e = after(payer, PlayerRef::You);
        let Effect::If { then, .. } = &e[1] else {
            panic!("{e:?}")
        };
        assert_eq!(then, &vec![hit(PlayerRef::You)]);
        let e = after(
            PlayerRef::EventSubject,
            PlayerRef::ControllerOf(ObjRef::Source),
        );
        let Effect::If { then, .. } = &e[1] else {
            panic!("{e:?}")
        };
        assert_eq!(then, &vec![hit(PlayerRef::ControllerOf(ObjRef::Source))]);
    }
}
