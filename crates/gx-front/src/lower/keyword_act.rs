//! `gx-front::lower::keyword_act`: `KeywordAction`s that lower to
//! [`Effect::KeywordAct`] (CR 701). Design: `docs/hld/02-ir-program-filters.md`.

mod adapt;
mod ascend;
pub(super) mod assimilate;
mod cipher;
pub(super) mod each;
pub(super) mod empower;
mod learn;
mod paradigm;
mod skip;
mod time_travel;

use super::filter::{filter, number, obj_ref, player_ref, player_set, set, set_list};
use super::{Refusal, args, field, kind, shape};
use crate::json::Value;
use gx_ir::ability::{DelayedTrigger, Followed, TriggerEvent};
use gx_ir::effect::{Effect, KeywordAct, ManifestKind};
use gx_ir::filter::{CardType, Designation, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::flow::{Cond, DayNight};
use gx_ir::library::{Chosen, Dest, FaceDown, Library, Turned};

/// Lowers `KeywordAction::Connive` (CR 701.50a): the one permanent named
/// connives, and the actor is that object's controller. A count is a number
/// ("connives 2", CR 701.50e); an actor other than the object's controller
/// refuses by its shape.
pub(super) fn connive(a: &Value, x: &Value) -> Result<Effect, Refusal> {
    if super::statics::check_keys(x, &["amount", "object"]).is_err() {
        return Err(shape("connive"));
    }
    let (actor, object) = (field(a, "actor"), field(x, "object"));
    let by_controller = kind(actor) == Some("One")
        && kind(args(actor)) == Some("ControllerOf")
        && args(args(actor)) == object;
    if !by_controller {
        return Err(shape("connive actor"));
    }
    let n = match x.get("amount") {
        None | Some(Value::Null) => gx_ir::value::Value::Fixed(1),
        Some(v) => number(v)?,
    };
    let since = crate::fields::mark();
    let who = obj_ref(object)?;
    // CR 701.50a: the conniver's controller connives; the actor names the same
    // object, so what its lowering read is the actor's object, read (#3536).
    crate::fields::read_rewritten(since, args(args(actor)), object);
    Ok(Effect::KeywordAct(Box::new(KeywordAct::Connive(who, n))))
}

/// The most times one instruction is written out ("two extra turns", CR 500.7).
const MOST_TIMES: i64 = 4;

/// Whether `actor` is "you", the controller of the ability.
fn is_you(actor: &Value) -> bool {
    kind(actor) == Some("One") && kind(args(actor)) == Some("AbilityController")
}

/// The one player who does the keyword action `what`: the actor its data names, "you" or another (CR 109.5, 608.2c).
/// Every keyword action one player does asks this, wherever it is lowered.
pub(in crate::lower) fn doer(actor: &Value, what: &str) -> Result<PlayerRef, Refusal> {
    match player_set(actor)? {
        // Wrong lowering (scenario mutant): the ability's controller does it, whoever the text names.
        PlayerSet::One(_) if crate::toggle::on("keyword-act-done-by-you") => Ok(PlayerRef::You),
        PlayerSet::One(p) => Ok(p),
        _ => Err(shape(&format!("{what} actor"))),
    }
}

/// [`doer`] of an action that only the ability's controller does.
pub(in crate::lower) fn you_do(actor: &Value, what: &str) -> Result<(), Refusal> {
    match doer(actor, what)? {
        PlayerRef::You => Ok(()),
        _ => Err(shape(&format!("{what} actor"))),
    }
}

/// How often a keyword action is done: `once`, or as many times as its member `times` says, one after the other
/// (CR 608.2c): a constant of up to [`MOST_TIMES`] written out, or a number read as it resolves (CR 608.2h).
pub(in crate::lower) fn times(
    x: &Value,
    what: &str,
    once: Vec<Effect>,
) -> Result<Vec<Effect>, Refusal> {
    match x.get("times") {
        None | Some(Value::Null) => Ok(once),
        // Wrong lowering (scenario mutant): it is done once, whatever the number.
        Some(_) if crate::toggle::on("keyword-act-done-once") => Ok(once),
        Some(t) if kind(t) == Some("Constant") => match args(t).int() {
            Some(n) if (1..=MOST_TIMES).contains(&n) => {
                Ok((0..n).flat_map(|_| once.clone()).collect())
            }
            _ => Err(shape(&format!("{what} times"))),
        },
        Some(t) => Ok(vec![Effect::Repeat(number(t)?, once)]),
    }
}

/// The operation `op` that is a keyword action, or one repeated: "incubate 2 twice", "skips their next X turns" (CR
/// 608.2c). `None` for any other. The number of a repeated one is read once, before the first time (CR 608.2h).
pub(super) fn operation(op: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    let x = args(op);
    if kind(op) == Some("Keyword") {
        return Some(super::tokens::keyword_actions(x));
    }
    let body = field(x, "body");
    if kind(op) != Some("Repeat") || kind(body) != Some("Keyword") {
        return None;
    }
    let list = |once| {
        // Wrong lowering (scenario mutant): it is done once, whatever the number.
        let n = match crate::toggle::on("keyword-act-done-once") {
            true => gx_ir::value::Value::Fixed(1),
            false => number(field(x, "times"))?,
        };
        Ok(vec![Effect::Repeat(n, once)])
    };
    Some(super::tokens::keyword_actions(args(body)).and_then(list))
}

/// `KeywordAction::TakeExtraTurn`, `Monstrosity` and a single object's
/// `PhaseOut` (CR 500.7, 701.37a, 702.26a): `None` for any other action.
pub(super) fn turn_phase(a: &Value, act: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    let actor = field(a, "actor");
    if let Some(x) = act.get("TakeExtraTurn") {
        return Some(extra_turn(actor, x));
    }
    if let Some(x) = act.get("TimeTravel") {
        return Some(time_travel::lower(actor, x));
    }
    if let Some(x) = act.get("Skip") {
        return Some(skip::lower(actor, x));
    }
    if let Some(x) = act.get("Monstrosity") {
        return Some(monstrosity(actor, x));
    }
    if let Some(x) = act.get("Saddle") {
        return Some(become_designated(actor, x, Designation::Saddled));
    }
    if let Some(x) = act.get("Harness") {
        return Some(become_designated(actor, x, Designation::Harnessed));
    }
    if let Some(x) = act.get("Detain") {
        return Some(detain(actor, x));
    }
    let x = act.get("PhaseOut").filter(|x| x.get("object").is_some())?;
    Some(phase_out(actor, x))
}

/// "[Object] becomes saddled" or "harness [object]" (CR 702.171b, 701.64a), by the ability's controller.
fn become_designated(
    actor: &Value,
    x: &Value,
    as_what: Designation,
) -> Result<Vec<Effect>, Refusal> {
    super::statics::check_keys(x, &["object"]).map_err(|_| shape("designation"))?;
    if !is_you(actor) {
        return Err(shape("designation actor"));
    }
    let object = field(x, "object");
    // CR 603.2: the object the trigger fired for is its one-member group.
    let set = match kind(object) {
        Some("EventSubject") => ObjSet::EventGroup,
        _ => super::filter::one(obj_ref(object)?),
    };
    Ok(vec![Effect::KeywordAct(Box::new(KeywordAct::Become(
        as_what, set,
    )))])
}

/// "Detain [object]" (CR 701.35a): until the next turn of the ability's controller, the
/// object can't attack or block and its activated abilities can't be activated; the
/// actor is the ability's controller.
fn detain(actor: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    super::statics::check_keys(x, &["object"]).map_err(|_| shape("detain"))?;
    if !is_you(actor) {
        return Err(shape("detain actor"));
    }
    detain_set(gx_ir::filter::ObjSet::One(obj_ref(field(x, "object"))?))
}

/// The hold of a detain on the objects of one set (CR 701.35a): the continuous
/// effect that bans attacks, blocks and activations until the detainer's next turn.
fn detain_set(set: gx_ir::filter::ObjSet) -> Result<Vec<Effect>, Refusal> {
    use gx_ir::{change::Change, continuous::Continuous, continuous::Duration, rule::Rule};
    // Mutant: a second target of a set is not held.
    if crate::toggle::on("detain-first-target-only")
        && matches!(set, gx_ir::filter::ObjSet::One(gx_ir::filter::ObjRef::Target(i)) if i > 0)
    {
        return Ok(Vec::new());
    }
    let rule = |r| Change::Rule(Box::new(r));
    let mut changes = vec![rule(Rule::CantAttack), rule(Rule::CantBlock)];
    // Mutant: the activated abilities stay usable.
    if !crate::toggle::on("detain-keeps-abilities") {
        changes.push(rule(Rule::CantActivate));
    }
    // Mutant: the hold ends with the turn.
    let duration = if crate::toggle::on("detain-ends-this-turn") {
        Duration::EndOfTurn
    } else {
        Duration::UntilYourNextTurn
    };
    let on = super::effects::recipient(set);
    Ok(vec![Effect::Continuous(Continuous {
        duration,
        changes,
        on,
    })])
}

/// "Take an extra turn": the actor is one player ("you" or a target); a count
/// is a constant of 1 to 4, unrolled into one turn each, or a number read as it resolves (CR 500.7, 608.2h).
fn extra_turn(actor: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    super::statics::check_keys(x, &["times"]).map_err(|_| shape("extra turn"))?;
    let turn = KeywordAct::ExtraTurn(doer(actor, "extra turn")?);
    times(x, "extra turn", vec![Effect::KeywordAct(Box::new(turn))])
}

/// "Monstrosity N": the source permanent's controller is the actor and the
/// subject is the source (CR 701.37a).
fn monstrosity(actor: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    super::statics::check_keys(x, &["amount", "subject"]).map_err(|_| shape("monstrosity"))?;
    if !is_you(actor) || !matches!(x.get("subject"), None | Some(Value::Null)) {
        return Err(shape("monstrosity actor"));
    }
    let n = number(field(x, "amount"))?;
    Ok(vec![Effect::KeywordAct(Box::new(KeywordAct::Monstrosity(
        n,
    )))])
}

/// Whether `word` is one of the three that only a Planechase game gives a meaning: planeswalk, chaos ensues, roll the
/// planar die (CR 701.31a, 901.1, 901.9). No game here is one, so an instruction that is the word does nothing
/// ([`nothing_here`]) and what would replace its event never applies (`replace::abilities`). The words are
/// matched whole: every other word that nothing reads keeps its refusal.
pub(super) fn planechase(word: &Value) -> bool {
    matches!(
        word.str(),
        Some("Planeswalk" | "ChaosEnsues" | "RollPlanarDie")
    )
}

/// The instruction `act` that is such a word, as no effect (CR 101.3); `None` for any other.
pub(super) fn nothing_here(a: &Value, act: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    if !planechase(act) {
        return None;
    }
    // Wrong lowering (scenario mutant): the planar die is a die of six numbers.
    if crate::toggle::on("planar-die-is-a-die") && act.str() == Some("RollPlanarDie") {
        return Some(Ok(vec![Effect::RollDice(Box::new(gx_ir::effect::Dice {
            who: PlayerRef::You,
            sides: 6,
            times: gx_ir::value::Value::Fixed(1),
            keep: Vec::new(),
        }))]));
    }
    Some(player_set(field(a, "actor")).map(|_| Vec::new()))
}

/// "Become the monarch" (CR 726.2), "take the initiative" (CR 727.2) and "venture into the
/// dungeon" (CR 701.49a; naming a dungeon, CR 701.49d, is not in the data): one effect of the actor; `None` for any other action.
pub(super) fn player_action(a: &Value, act: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    // CR 701.66a, 701.63a, 701.70a: earthbend, endure and recruit.
    if let Some(x) = act.get("Paradigm") {
        return Some(paradigm::lower(a, x));
    }
    if let Some(x) = act.get("Awaken") {
        return Some(awaken(a, x));
    }
    if let Some(x) = act.get("Earthbend") {
        return Some(earthbend(a, x));
    }
    if let Some(x) = act.get("Endure") {
        return Some(endure(a, x));
    }
    if let Some(x) = act.get("EmpowerJace") {
        return Some(empower::lower(a, x));
    }
    if let Some(r) = adapt::action(a, act) {
        return Some(r);
    }
    // CR 725.1, 725.2: the same steps whoever ends the turn or the phase.
    if let Some(k @ ("EndTheTurn" | "EndCombat")) = act.str() {
        let end = match k {
            "EndCombat" => KeywordAct::EndCombat,
            _ => KeywordAct::EndTurn,
        };
        return Some(
            player_set(field(a, "actor")).map(|_| vec![Effect::KeywordAct(Box::new(end))]),
        );
    }
    if act.str() == Some("Ascend") {
        return Some(ascend::lower(field(a, "actor")));
    }
    if act.str() == Some("Recruit") {
        return Some(recruit(a));
    }
    if let Some(x) = act.get("Airbend") {
        return Some(airbend(a, x));
    }
    if act.str() == Some("Forage") {
        return Some(forage(a));
    }
    if let Some(x) = act.get("Blight") {
        return Some(blight(a, x));
    }
    if let Some(x) = act.get("CollectEvidence") {
        return Some(collect_evidence(a, x));
    }
    if let Some(x) = act.get("GainEnergy") {
        return Some(gain_energy(a, x));
    }
    // CR 732.1: "it becomes day" and "it becomes night".
    if let Some(d @ ("BecomeDay" | "BecomeNight")) = act.str() {
        let d = if d == "BecomeDay" {
            DayNight::Day
        } else {
            DayNight::Night
        };
        return Some(if is_you(field(a, "actor")) {
            Ok(vec![Effect::KeywordAct(Box::new(
                KeywordAct::BecomeDayNight(d),
            ))])
        } else {
            Err(shape("day or night actor"))
        });
    }
    if let Some(r) = super::attraction::action(field(a, "actor"), act) {
        return Some(r);
    }
    let k @ ("BecomeMonarch" | "Venture" | "Learn" | "TakeInitiative") = act.str()? else {
        return None;
    };
    Some(match (player_set(field(a, "actor")), k) {
        (Ok(PlayerSet::One(p)), "Learn") => Ok(learn::lower(p)),
        (Ok(_), "Learn") => Err(super::shape("learn actor")),
        (Err(e), _) => Err(e),
        (Ok(PlayerSet::One(p)), "Venture") => Ok(vec![Effect::Venture(p)]),
        (Ok(PlayerSet::One(p)), "TakeInitiative") => Ok(vec![Effect::TakeInitiative(p)]),
        (Ok(_), "TakeInitiative") => Err(super::shape("initiative actor")),
        (Ok(PlayerSet::One(p)), _) => Ok(vec![Effect::BecomeMonarch(p)]),
        (Ok(_), "Venture") => Err(super::shape("venture actor")),
        (Ok(_), _) => Err(super::shape("monarch actor")),
    })
}

/// "Airbend" (CR 701.65a): the one permanent named is exiled, and its owner may
/// cast it for {2} while it stays exiled. The actor is the ability's controller.
fn airbend(a: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    super::statics::check_keys(x, &["object"]).map_err(|_| shape("airbend"))?;
    you_do(field(a, "actor"), "airbend")?;
    let act = match super::filter::one(obj_ref(field(x, "object"))?) {
        gx_ir::filter::ObjSet::One(o) => KeywordAct::Airbend(o),
        s => KeywordAct::AirbendEach(s),
    };
    Ok(vec![Effect::KeywordAct(Box::new(act))])
}

/// "Forage" as an instruction (CR 701.61a): one payment of the two ways (CR 118.8).
/// The actor is the ability's controller.
fn forage(a: &Value) -> Result<Vec<Effect>, Refusal> {
    you_do(field(a, "actor"), "forage")?;
    let cost = gx_ir::cost::Cost {
        parts: vec![forage_cost()],
    };
    Ok(vec![Effect::PayMust(Box::new(gx_ir::pay::Pay { cost }))])
}

/// "Blight N" as an instruction (CR 701.68a): one payment of the cost part, by whoever blights.
fn blight(a: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    super::statics::check_keys(x, &["amount"]).map_err(|_| shape("blight"))?;
    let payer = doer(field(a, "actor"), "blight")?;
    let cost = gx_ir::cost::Cost {
        parts: vec![blight_cost(field(x, "amount"))?],
    };
    let pay = gx_ir::pay::Pay { cost };
    Ok(vec![match payer {
        PlayerRef::You => Effect::PayMust(Box::new(pay)),
        payer => Effect::PayBy(Box::new(gx_ir::pay::PayBy {
            payer,
            pay,
            must: true,
        })),
    }])
}

/// The cost part of "blight N" (CR 701.68a): a fixed amount of 1 to 255.
fn blight_cost(amount: &Value) -> Result<gx_ir::cost::CostPart, Refusal> {
    match number(amount)? {
        gx_ir::value::Value::Fixed(n) if (1..=255).contains(&n) => {
            Ok(gx_ir::cost::CostPart::Blight(n as u8))
        }
        _ => Err(shape("blight amount")),
    }
}

/// "Blight N" and "forage" as a part of a cost (CR 701.68a, 701.61a): the
/// `Keyword` cost part; any other action refuses by name.
pub(super) fn cost_part(x: &Value) -> Result<gx_ir::cost::CostPart, Refusal> {
    match field(x, "action").str() {
        Some("Forage") => Ok(forage_cost()),
        Some("Blight") => blight_cost(field(x, "amount")),
        Some("CollectEvidence") => evidence_cost(field(x, "amount")),
        Some(other) => Err(format!("CostPart::Keyword[{other}]")),
        None => Err(shape("keyword cost")),
    }
}

/// Forage as one cost part (CR 701.61a): exile three cards from your graveyard
/// or sacrifice a Food you control.
pub(in crate::lower) fn forage_cost() -> gx_ir::cost::CostPart {
    use gx_ir::cost::{Cost, CostPart};
    use gx_ir::filter::{Filter, ObjSet, Relation, Zone};
    let yard = ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(gx_ir::filter::PlayerRef::You)),
        filter: Filter::Any,
    };
    let food = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        // Mutant: any permanent you control.
        filter: Filter::AllOf(if crate::toggle::on("forage-sacrifices-any") {
            vec![Filter::Controller(Relation::You)]
        } else {
            vec![
                Filter::Subtype("Food".into()),
                Filter::Controller(Relation::You),
            ]
        }),
    };
    let exile = CostPart::Move {
        set: yard,
        // Mutant: two cards, not three.
        count: if crate::toggle::on("forage-exiles-two") {
            2
        } else {
            3
        },
        to: gx_ir::effect::Destination::Exile,
    };
    let sac = CostPart::Sacrifice {
        set: food,
        count: 1,
    };
    let one = |p| Cost { parts: vec![p] };
    // Mutant: the exile is the only way.
    let ways = if crate::toggle::on("forage-exile-only") {
        vec![one(exile.clone()), one(exile)]
    } else {
        vec![one(exile), one(sac)]
    };
    CostPart::OneOf(ways)
}

/// "Collect evidence N" as an instruction (CR 701.59a): one payment of graveyard cards of
/// total mana value N or more, by the ability's controller.
fn collect_evidence(a: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    use gx_ir::cost::Cost;
    super::statics::check_keys(x, &["amount"]).map_err(|_| shape("collect evidence"))?;
    you_do(field(a, "actor"), "collect evidence")?;
    let cost = Cost {
        parts: vec![evidence_cost(field(x, "amount"))?],
    };
    Ok(vec![Effect::PayMust(Box::new(gx_ir::pay::Pay { cost }))])
}

/// "Collect evidence `amount`" as one cost part (CR 701.59a): a number that is printed, or the X its player picks
/// as they do it (CR 107.3f).
fn evidence_cost(amount: &Value) -> Result<gx_ir::cost::CostPart, Refusal> {
    let n = match number(amount)? {
        gx_ir::value::Value::Fixed(n) => n,
        gx_ir::value::Value::X => return Ok(gx_ir::cost::CostPart::CollectEvidenceX),
        _ => return Err(shape("collect evidence amount")),
    };
    // Mutant: the evidence totals one less than printed.
    let n = n - i32::from(crate::toggle::on("evidence-short-by-one"));
    let n = u8::try_from(n).ok().filter(|&n| n >= 1);
    n.map(gx_ir::cost::CostPart::CollectEvidence)
        .ok_or_else(|| shape("collect evidence amount"))
}

/// "Get {E}..." (CR 107.14): the actors each put that many energy counters on
/// themselves, as one player-counter placement (CR 122.1, 122.6).
fn gain_energy(a: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    super::statics::check_keys(x, &["amount"]).map_err(|_| shape("gain energy"))?;
    let count = number(field(x, "amount"))?;
    // Mutant: one energy whatever the amount.
    let count = if crate::toggle::on("energy-gain-is-one") {
        gx_ir::value::Value::Fixed(1)
    } else {
        count
    };
    Ok(vec![Effect::PutPlayerCounters {
        players: player_set(field(a, "actor"))?,
        counter: gx_ir::effect::Counter::Energy,
        count,
    }])
}

/// "[Object] phases out": one object by reference, for its controller.
fn phase_out(actor: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    super::statics::check_keys(x, &["object"]).map_err(|_| shape("phase out"))?;
    if !is_you(actor) {
        return Err(shape("phase out actor"));
    }
    let o = obj_ref(field(x, "object"))?;
    // CR 603.7c: the one object a delayed trigger holds is the set it holds.
    let held = o == gx_ir::filter::ObjRef::EventSubject && super::evsubj::in_held_body();
    let s = if !held {
        super::filter::one(o)
    } else if crate::toggle::on("held-phase-out-is-the-source") {
        // Wrong engine (scenario mutant): the source phases out in its place.
        gx_ir::filter::ObjSet::One(gx_ir::filter::ObjRef::Source)
    } else {
        gx_ir::filter::ObjSet::Held
    };
    Ok(vec![Effect::KeywordAct(Box::new(KeywordAct::PhaseOut(s)))])
}

/// The objects of `objects` phase out until the source leaves the battlefield (CR 610.4), and are
/// `tapped` as they phase in that way.
pub(super) fn phase_out_until(objects: gx_ir::filter::ObjSet, tapped: bool) -> Effect {
    Effect::KeywordAct(Box::new(KeywordAct::PhaseOutUntilLeaves {
        objects,
        tapped,
    }))
}

/// `Operation::KeywordEach` of `PhaseOut` (CR 702.26a), `Airbend` (CR 701.65a), `Detain` (CR 701.35a) or of `Goad`: one act per set
/// of the objects (a union of targets is several sets), for the caller to
/// join in one batch (CR 608.2f). A phase-out until the source leaves the battlefield is one act for the
/// whole set (CR 610.4); one until anything else refuses by its shape.
pub(super) fn keyword_each(a: &Value) -> Result<Vec<Effect>, Refusal> {
    // A goad of a set or target union (CR 701.15a) (`lanes::goad`).
    if field(field(a, "action"), "Goad").obj().is_some() {
        return super::lanes::goad::each(a);
    }
    if let Some(r) = each::lower(a, true) {
        return r;
    }
    let action = field(a, "action");
    let name = action.str().or_else(|| match action.obj() {
        Some([(k, _)]) => Some(k.as_str()),
        _ => None,
    });
    // What each set of the objects gets; an action not named here refuses by its own name.
    let made: fn(gx_ir::filter::ObjSet) -> Result<Vec<Effect>, Refusal> = match name {
        Some("PhaseOut") => |s| Ok(vec![Effect::KeywordAct(Box::new(KeywordAct::PhaseOut(s)))]),
        Some("Airbend") => |s| {
            Ok(vec![Effect::KeywordAct(Box::new(KeywordAct::AirbendEach(
                s,
            )))])
        },
        Some("Detain") => detain_set,
        _ => return Err(format!("ObjectKeywordAction::{}", name.unwrap_or("?"))),
    };
    let until = field(field(action, "PhaseOut"), "until");
    let whole = matches!(until, Value::Null);
    if !is_you(field(a, "actor")) || !whole && !super::effects::while_source(until) {
        return Err(shape("phase out each"));
    }
    if super::statics::check_keys(a, &["action", "actor", "objects"]).is_err() {
        return Err(shape("keyword each"));
    }
    // A word of five or more targets stays one set (`total_word::big_word`).
    let objects = field(a, "objects");
    if !whole {
        return Ok(vec![phase_out_until(set(objects)?, false)]);
    }
    let mut sets = Vec::new();
    if super::total_word::big_word(objects) {
        sets.push(set(objects)?);
    } else {
        set_list(objects, &mut sets)?;
    }
    let mut out = Vec::new();
    for s in sets {
        out.extend(made(s)?);
    }
    Ok(out)
}

/// `Operation::Manifest` of cards an earlier instruction chose (CR 701.40a, 701.58a): the face-down
/// put, under the control of the one player who does it, whoever owns the card.
fn manifest_cards(a: &Value, cards: &Value) -> Result<Effect, Refusal> {
    let (to, tapped) = manifested(a).ok_or_else(|| shape("manifest entry"))?;
    let PlayerSet::One(controller) = player_set(field(a, "actor"))? else {
        return Err(shape("manifest actor"));
    };
    Ok(Effect::Library(Box::new(Library::Put {
        from: Chosen::Set(set(cards)?),
        to,
        tapped,
        controller,
    })))
}

/// The face the manifest `a` gives its cards, and whether they enter tapped. `None`: they enter with
/// something else.
fn manifested(a: &Value) -> Option<(Dest, bool)> {
    let entry = field(a, "entry");
    if !matches!(field(entry, "controller"), Value::Null)
        || !super::empty(entry.get("counters"))
        || !super::empty(entry.get("states"))
    {
        return None;
    }
    let down = match field(a, "cloak") {
        Value::Bool(true) if !crate::toggle::on("cloaked-cards-are-manifested") => {
            FaceDown::Cloaked
        }
        Value::Bool(_) => FaceDown::Manifested,
        _ => return None,
    };
    let tapped = match field(entry, "tapped") {
        Value::Null | Value::Bool(false) => false,
        Value::Bool(true) => true,
        _ => return None,
    };
    Some((Dest::BattlefieldTurned(Turned::FaceDown(down)), tapped))
}

/// `Operation::Manifest` from the top of the actor's own library, and
/// `KeywordAction::ManifestDread` (CR 701.40a, 701.58a, 701.62a): one
/// `KeywordAct::Manifest`. The actor is one player, and so is the library's; a new
/// permanent that enters with anything but the default, a pile or hand of cards and a dread with a
/// count refuse by their shapes.
pub(super) fn manifest(a: &Value) -> Result<Effect, Refusal> {
    super::statics::check_keys(a, &["actor", "cloak", "entry", "source"])
        .map_err(|_| shape("manifest"))?;
    if let Some(cards) = field(a, "source").get("Cards") {
        return manifest_cards(a, cards);
    }
    let entry = field(a, "entry");
    let inert = matches!(field(entry, "controller"), Value::Null)
        && field(entry, "counters")
            .arr()
            .is_some_and(<[Value]>::is_empty)
        && field(entry, "states")
            .arr()
            .is_some_and(<[Value]>::is_empty)
        && matches!(field(entry, "tapped"), Value::Bool(false));
    if !inert {
        return Err(shape("manifest entry"));
    }
    let Some(top) = field(a, "source").get("TopOfLibrary") else {
        return Err(shape("manifest source"));
    };
    let PlayerSet::One(who) = player_set(field(a, "actor"))? else {
        return Err(shape("manifest actor"));
    };
    let of = player_ref(field(top, "player"))?;
    let kind = match field(a, "cloak") {
        Value::Bool(true) => ManifestKind::Cloak,
        _ => ManifestKind::Manifest,
    };
    let count = number(field(top, "count"))?;
    Ok(Effect::KeywordAct(Box::new(KeywordAct::Manifest {
        who,
        library: (of != who).then_some(of),
        kind,
        count,
    })))
}

/// `KeywordAction::ManifestDread` and `KeywordAction::RingTempts` (CR 701.62a,
/// 701.54a); `None` for any other action.
pub(super) fn dread_or_ring(a: &Value, act: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    manifest_dread(a, act).or_else(|| ring_tempts(a, act))
}

/// "Manifest dread": once or a number of times, by the actor (CR 701.62a); `None` for any other action.
pub(super) fn manifest_dread(a: &Value, act: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    let x = act.get("ManifestDread")?;
    let count = match x.get("times") {
        None | Some(Value::Null) => gx_ir::value::Value::Fixed(1),
        Some(v) => match number(v) {
            Ok(n) => n,
            Err(e) => return Some(Err(e)),
        },
    };
    let actor = field(a, "actor");
    if let Some(each) = super::players::each_owner(actor, |one| {
        let of = |k: &str, args: Value| {
            Value::Obj(vec![
                ("kind".into(), Value::Str(k.into())),
                ("args".into(), args),
            ])
        };
        of(
            "Keyword",
            Value::Obj(vec![("action".into(), act.clone()), ("actor".into(), one)]),
        )
    }) {
        return Some(each.map(|e| vec![e]));
    }
    Some(match player_set(field(a, "actor")) {
        Ok(PlayerSet::One(who)) => Ok(vec![Effect::KeywordAct(Box::new(KeywordAct::Manifest {
            who,
            library: None,
            kind: ManifestKind::Dread,
            count,
        }))]),
        Ok(_) => Err(shape("manifest dread actor")),
        Err(e) => Err(e),
    })
}

/// `KeywordAction::RingTempts` (CR 701.54a): the Ring tempts the ability's
/// controller; `None` for any other action. Any other actor refuses by its
/// shape.
pub(super) fn ring_tempts(a: &Value, act: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    act.str().filter(|s| *s == "RingTempts")?;
    Some(if is_you(field(a, "actor")) {
        Ok(vec![Effect::KeywordAct(Box::new(KeywordAct::RingTempts(
            gx_ir::filter::PlayerRef::You,
        )))])
    } else {
        Err(shape("ring tempts actor"))
    })
}

/// A condition of the controller's Ring-bearer (CR 701.54); `None` for any other.
pub(super) fn bearer(c: &Value) -> Option<Result<Cond, Refusal>> {
    match kind(c) {
        Some("RingBearerChosen") => Some(chose_another(args(c))),
        _ => have_bearer(c).map(Ok),
    }
}

/// The test that another creature than the source became the Ring-bearer (CR 701.54a), of an ability that
/// hears the Ring tempting its controller: it is asked as that happens and never again (CR 603.4: what
/// was chosen does not change). A player who controls a creature has to choose one, so the bearer is
/// the one chosen just now; one who controls none chose nobody, and then an earlier bearer of theirs
/// is no creature. Any other test of the creature refuses.
fn chose_another(f: &Value) -> Result<Cond, Refusal> {
    let another = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    let chosen = Filter::AllOf(vec![Filter::Type(CardType::Creature), another]);
    if filter(f)? != chosen {
        return Err(shape("Ring-bearer chosen"));
    }
    Ok(Cond::OnEvent(Box::new(Cond::Is(
        ObjRef::RingBearer,
        chosen,
    ))))
}

/// "You control a Ring-bearer" of the condition `c` (CR 701.54b, 701.54e): a player's Ring-bearer is
/// theirs until another player gains control of it, so it is that player's one. `None` for any other.
fn have_bearer(c: &Value) -> Option<Cond> {
    let a = (kind(c) == Some("Compare")).then(|| args(c))?;
    let (left, test) = (field(a, "left"), field(a, "test"));
    let zone = args(left);
    let of = args(zone);
    let own = field(field(of, "scope"), "Players");
    let bearer = field(of, "filter");
    let least = kind(test) == Some("Compare")
        && field(args(test), "comparison").str() == Some("GreaterOrEqual")
        && kind(field(args(test), "value")) == Some("Constant")
        && args(field(args(test), "value")).int() == Some(1);
    (kind(left) == Some("CountObjects")
        && kind(zone) == Some("Zone")
        && kind(bearer) == Some("State")
        && args(bearer).str() == Some("RingBearer")
        && field(of, "kind").str() == Some("Permanent")
        && is_you(field(own, "players"))
        && field(own, "zone").str() == Some("Battlefield")
        && least)
        .then_some(Cond::Is(ObjRef::RingBearer, Filter::Any))
}

/// What awaken's cost adds (CR 702.113a): N +1/+1 counters on the target land, which becomes a
/// 0/0 Elemental creature with haste beside its other types, with no end.
fn awaken(a: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    use gx_ir::cda::{CdaChange, Mode, Types};
    let (i, mut changes) = land_creature(a, x, "awaken")?;
    let set = Types::Listed(vec!["Elemental".to_owned()]);
    let mode = Mode::Add;
    changes.push(cda_change(CdaChange::CreatureTypes { mode, set }));
    let mut out = awakened(i, changes, number(field(x, "amount"))?)?;
    // CR 702.113a: the counters are put first, on a land that need be no creature yet; earthbend
    // is the other way round (CR 701.66a). Mutant: awaken takes earthbend's order.
    if !crate::toggle::on("awaken-counters-late") {
        out.reverse();
    }
    Ok(out)
}

/// One printed change of a characteristic (CR 613.1).
fn cda_change(change: gx_ir::cda::CdaChange) -> gx_ir::change::Change {
    gx_ir::change::Change::Cda(Box::new(gx_ir::cda::Cda { change, cda: false }))
}

/// The target of the keyword action `x` that makes a land a 0/0 creature with haste, and those
/// changes (CR 701.66a, 702.113a); only "you" do it, to a target of the ability.
fn land_creature(
    a: &Value,
    x: &Value,
    name: &str,
) -> Result<(u8, Vec<gx_ir::change::Change>), Refusal> {
    use gx_ir::cda::CdaChange;
    use gx_ir::filter::{CardType, ObjRef};
    super::statics::check_keys(x, &["amount", "object"]).map_err(|_| shape(name))?;
    if !is_you(field(a, "actor")) {
        return Err(shape(&format!("{name} actor")));
    }
    let ObjRef::Target(i) = obj_ref(field(x, "object"))? else {
        return Err(shape(&format!("{name} object")));
    };
    let mut changes = vec![
        cda_change(CdaChange::AddTypes(vec![CardType::Creature])),
        cda_change(CdaChange::SetBasePt(0, 0)),
    ];
    // Mutant: the land is not given haste.
    if !crate::toggle::on("earthbend-no-haste") {
        changes.push(gx_ir::change::Change::GrantKeyword(
            gx_ir::keyword::Keyword::Haste,
        ));
    }
    Ok((i, changes))
}

/// `changes` on target `i` with no end, and then `n` +1/+1 counters on it: one resolution, so a
/// 0/0 has them before it could die, in either order (CR 704.3).
fn awakened(
    i: u8,
    changes: Vec<gx_ir::change::Change>,
    n: gx_ir::value::Value,
) -> Result<Vec<Effect>, Refusal> {
    use gx_ir::continuous::{Continuous, Duration};
    use gx_ir::filter::{ObjRef, ObjSet};
    Ok(vec![
        Effect::Continuous(Continuous {
            duration: Duration::Indefinite,
            changes,
            on: gx_ir::effect::Recipient::Target(i),
        }),
        Effect::AddCounters {
            on: ObjSet::One(ObjRef::Target(i)),
            counter: gx_ir::effect::Counter::PlusOne,
            count: n,
        },
    ])
}

/// "Earthbend N" (CR 701.66a): the target land becomes a 0/0 land creature with
/// haste in addition to its other types, with no end; N +1/+1 counters go on
/// it; and when that land dies or is put into exile, it returns to the
/// battlefield tapped under its controller's control. The two returns are two
/// delayed triggers naming the target, each firing once (CR 603.7c); a land
/// that went elsewhere (hand, library) is not returned. Only "you" earthbends a
/// target of the ability (CR 701.66a: "target land you control").
pub(super) fn earthbend(a: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    use gx_ir::effect::Body;
    use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, Zone};
    use gx_ir::value::Value as Num;
    let (i, changes) = land_creature(a, x, "earthbend")?;
    let mut out = awakened(i, changes, number(field(x, "amount"))?)?;
    // Mutant: the land is never returned.
    if crate::toggle::on("earthbend-no-return") {
        return Ok(out);
    }
    let tapped = !crate::toggle::on("earthbend-returns-untapped");
    for to in [Zone::Graveyard, Zone::Exile] {
        out.push(Effect::DelayedTrigger(Box::new(DelayedTrigger {
            event: TriggerEvent::ZoneChange {
                from: Some(Zone::Battlefield),
                to,
                objects: Filter::Any,
            },
            body: Body {
                effects: vec![Effect::PutOntoBattlefieldWithCounters {
                    set: ObjSet::One(ObjRef::EventDestination),
                    controller: PlayerRef::You,
                    tapped,
                    counter: gx_ir::effect::Counter::PlusOne,
                    count: Num::Fixed(0),
                }],
                ..Default::default()
            },
            subject: Some(Followed::Target(i)),
            once: true,
            next: true,
            hold: None,
            player: None,
            number: None,
            first: false,
            waits: None,
            until: None,
        })));
    }
    Ok(out)
}

/// Moves the effect indices a keyword action's effects read (`ObjSet::Moved`,
/// `ObjSet::MovedWhere` in an `If`'s test) from "in this list" to "in the body"
/// (CR 608.2c): `at(i)` is the index the list's effect `i` has. The compile
/// numbers the top-level effects of a body, and an effect inside a nested one
/// takes its enclosing top-level effect's number. Called where the list is
/// appended to a body, so every keyword action that reads its own earlier effect
/// writes the index within its list and none holds a fixed body index.
pub(super) fn rebase(list: &mut [Effect], at: &dyn Fn(u8) -> usize) -> Result<(), Refusal> {
    use gx_ir::filter::ObjSet;
    use gx_ir::flow::Cond;
    use gx_ir::value::Value as Num;
    for e in list {
        if let Effect::If {
            cond,
            then,
            otherwise,
        } = e
        {
            if let Cond::Compare(Num::Count(set), _, _) = cond
                && let ObjSet::Moved(i) | ObjSet::MovedWhere(i, _) = &mut **set
            {
                *i = u8::try_from(at(*i)).map_err(|_| shape("effect index"))?;
            }
            rebase(then, at)?;
            rebase(otherwise, at)?;
        }
    }
    Ok(())
}

/// "Recruit" (CR 701.70a): draw a card, then discard a card; if the card
/// discarded is not a land, create a 1/1 white Human Soldier creature token.
/// The discard reads what this instruction discarded (`ObjSet::MovedWhere` of
/// its index in this list, CR 608.2c; `rebase` moves it to the body): with an empty hand nothing is discarded and no token
/// is made. Only "you" recruits.
pub(super) fn recruit(a: &Value) -> Result<Vec<Effect>, Refusal> {
    use gx_ir::discard::Discard;
    use gx_ir::filter::{CardType, Colour, Filter, ObjSet, PlayerRef};
    use gx_ir::flow::Cond;
    use gx_ir::tokens::{CreateTokens, TokenFace};
    use gx_ir::value::{Cmp, Value as Num};
    if !is_you(field(a, "actor")) {
        return Err(shape("recruit actor"));
    }
    let who = PlayerRef::You;
    let face = TokenFace {
        types: vec![CardType::Creature],
        supertypes: Vec::new(),
        subtypes: vec!["Human".to_owned(), "Soldier".to_owned()],
        colours: vec![Colour::W],
        pt: Some((1, 1)),
        abilities: Vec::new(),
        name: None,
        back: None,
        tapped: false,
    };
    let token = Effect::CreateTokens(Box::new(CreateTokens {
        count: Num::Fixed(1),
        who,
        face,
    }));
    // Mutant: the token is made whatever was discarded.
    let nonland = if crate::toggle::on("recruit-any-discard") {
        Filter::Any
    } else {
        Filter::Not(Box::new(Filter::Type(CardType::Land)))
    };
    Ok(vec![
        Effect::Draw(PlayerSet::One(who), Num::Fixed(1)),
        Effect::Discard(Box::new(Discard::Cards {
            players: PlayerSet::One(who),
            count: Num::Fixed(1),
            random: false,
        })),
        Effect::If {
            cond: Cond::Compare(
                Num::Count(Box::new(ObjSet::MovedWhere(1, Box::new(nonland)))),
                Cmp::Ge,
                Num::Fixed(1),
            ),
            // Mutant: the token is never made.
            then: if crate::toggle::on("recruit-no-token") {
                Vec::new()
            } else {
                vec![token]
            },
            otherwise: Vec::new(),
        },
    ])
}

/// "Endure N" (CR 701.63a): the permanent's controller puts N +1/+1 counters on
/// it or creates an N/N white Spirit creature token, their choice: the controller
/// as the ability resolves, or its last one if it left (CR 608.2h), who need not be
/// the ability's. Endure 0
/// does nothing (CR 701.63b). A number the game gives is the size of a token
/// made by the number (`CreateTokensSized`), and is asked first whether it is
/// above 0. The permanent is the source or the trigger event's object.
pub(super) fn endure(a: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    use gx_ir::filter::Colour;
    use gx_ir::tokens::{CreateTokens, TokenFace};
    use gx_ir::value::{Cmp, Value as Num};
    super::statics::check_keys(x, &["amount", "object"]).map_err(|_| shape("endure"))?;
    you_do(field(a, "actor"), "endure")?;
    let obj = obj_ref(field(x, "object"))?;
    // Whether it is still there is tested for these two (`gx-compile::routine::flow::may`).
    if !matches!(obj, ObjRef::Source | ObjRef::EventSubject) {
        return Err(shape("endure object"));
    }
    let n = number(field(x, "amount"))?;
    let size = match n {
        Num::Fixed(0) => return Ok(Vec::new()),
        Num::Fixed(n) => Some(i16::try_from(n).map_err(|_| shape("endure amount"))?),
        _ => None,
    };
    // Mutant: the counter branch puts no counter on the permanent.
    let put = if crate::toggle::on("endure-no-counters") {
        Num::Fixed(0)
    } else {
        n.clone()
    };
    let counters = vec![Effect::AddCounters {
        on: super::filter::one(obj),
        counter: gx_ir::effect::Counter::PlusOne,
        count: put,
    }];
    // Mutant: the controller gets no choice, only the counters.
    if crate::toggle::on("endure-counters-only") {
        return Ok(counters);
    }
    let face = TokenFace {
        types: vec![CardType::Creature],
        supertypes: Vec::new(),
        subtypes: vec!["Spirit".to_owned()],
        colours: vec![Colour::W],
        pt: size.map(|n| (n, n)).or(Some((0, 0))),
        abilities: Vec::new(),
        name: None,
        back: None,
        tapped: false,
    };
    // Mutant: the ability's controller decides and gets the token.
    let who = if crate::toggle::on("endure-ability-controller") {
        PlayerRef::You
    } else {
        PlayerRef::ControllerOf(obj)
    };
    let made = Box::new(CreateTokens {
        count: Num::Fixed(1),
        who,
        face,
    });
    let token = vec![match size {
        Some(_) => Effect::CreateTokens(made),
        None => Effect::CreateTokensSized(made, (n.clone(), n.clone())),
    }];
    let choice = Effect::MayByElse(who, Box::new([counters, token]));
    // With the permanent gone the counters can't be put, so nothing is asked and the token is made
    // (CR 701.63a, 608.2d): `gx-compile::routine::flow::may` tests that.
    // Wrong lowering (scenario mutant, CR 701.63b): endure 0 is asked as any other.
    let size = size.or(crate::toggle::on("endure-zero-is-asked").then_some(0));
    Ok(vec![match size {
        Some(_) => choice,
        // CR 701.63b: a number of 0 is nothing at all.
        None => Effect::If {
            cond: Cond::Compare(n, Cmp::Ge, Num::Fixed(1)),
            then: vec![choice],
            otherwise: Vec::new(),
        },
    }])
}
