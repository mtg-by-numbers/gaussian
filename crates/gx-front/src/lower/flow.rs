//! `gx-front::lower::flow`: the flow lowering family: conditions, "if" and "you may" instructions and intervening "if" (CR 608.2c, 608.2d, 603.4).
//!
//! An `If` instruction lowers to `Effect::If` (its condition, then its
//! `then` and `otherwise` bodies, CR 608.2c), an `Optional` one whose
//! decider is the ability's controller to `Effect::May` (608.2d), a `ChooseOne` of two lists to `Effect::ChooseOne` (608.2d), and a
//! triggered ability's intervening "if" to a leading `Effect::Intervening` (603.4). A trigger event with a condition (`EventSpec::Filtered`) lowers
//! its event as any other and its condition to the same leading effect, wrapped in [`Cond::OnEvent`]: tested when the event occurs, never again
//! on resolution (603.2). A condition is one of [`condition`]'s kinds;
//! every other refuses by its `Condition::` kind.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{and, comparison, filter, number, obj_ref};
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::{Step, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::casting::Pips;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, Prop, Relation, Zone};
use gx_ir::flow::{Cond, DayNight};
use gx_ir::value::{Cmp, Value as Num};
use std::cell::{Cell, RefCell};

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "Instruction::If",
    "Instruction::Optional",
    "Instruction::ChooseOne",
    "Condition::Compare",
    "Condition::ObjectMatches",
    "Condition::Not",
    "Condition::AllOf",
    "Condition::AnyOf",
    "Condition::GiftPromised",
    "Condition::ItsNeitherDayNorNight",
    "Condition::ItsNight",
    "EventSpec::Filtered",
    "ObjectFilter::State",
    "ObjectState::Kicked",
    "ObjectState::Bargained",
    "ObjectState::CostPaid",
    "ObjectState::TributeNotPaid",
    "ObjectState::CastDuringOwnMainPhase",
    "CastCost::Spectacle",
    "CastCost::Surge",
    "ObjectFilter::KickedWith",
    "ObjectFilter::Cast",
    // CR 702.105a, 508.1: the attacked player has the most life (`mostlife`).
    "ObjectFilter::AttackingDefender",
    "Expr::AmongPlayers",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "flow/19";

/// A source state "kicked", "bargained" (CR 702.166a), "alternative cost paid"
/// (CR 702.137a) or "tribute wasn't paid" (CR 702.104b).
fn paid_state(f: &Value) -> Option<Cond> {
    if args(f).str() == Some("Bargained") && toggle::on("bargain-always-bargained") {
        return Some(Cond::All(Vec::new()));
    }
    match args(f).str() {
        Some("Kicked" | "Bargained") => return Some(Cond::Kicked),
        Some("TributeNotPaid") => return Some(Cond::TributeNotPaid),
        _ => {}
    }
    let paid = args(f).get("CostPaid").and_then(Value::str);
    matches!(paid, Some("Spectacle" | "Surge")).then_some(Cond::AltCostPaid)
}

std::thread_local! {
    /// The kicker costs of the face being lowered, in card order (CR
    /// 702.33b); set by [`with_kickers`], read by [`kicked_with`].
    static KICKERS: RefCell<Vec<Pips>> = const { RefCell::new(Vec::new()) };
}

/// Runs `f` with `kickers` as the kicker costs of the face it lowers, so a
/// "kicked with its {cost} kicker" condition names its kicker's index (CR
/// 702.33f); the previous costs come back afterwards.
pub(crate) fn with_kickers<R>(kickers: Vec<Pips>, f: impl FnOnce() -> R) -> R {
    struct Restore(Vec<Pips>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let old = std::mem::take(&mut self.0);
            KICKERS.with(|k| *k.borrow_mut() = old);
        }
    }
    let _restore = Restore(KICKERS.with(|k| k.replace(kickers)));
    f()
}

/// The index of the face's kicker whose cost the `KickedWith` filter `f`
/// names (CR 702.33b, 702.33f: 0 for the first kicker cost, 1 for the
/// second); a cost no single kicker of the first two has, or a symbol that
/// is not a fixed W, U, B, R, G, C or generic pip, refuses by its kind.
fn kicked_with(f: &Value) -> Result<u8, Refusal> {
    const FORMS: [&str; 6] = [
        "ManaCostW",
        "ManaCostU",
        "ManaCostB",
        "ManaCostR",
        "ManaCostG",
        "ManaCostC",
    ];
    let refuse = || "ObjectFilter::KickedWith".to_owned();
    let (mut pips, mut generic) = ([0u8; 6], 0u8);
    for t in args(f).arr().ok_or_else(refuse)? {
        let a = args(t);
        if kind(t) != Some("Term") || field(a, "family").str() != Some("ManaSymbol") {
            return Err(refuse());
        }
        let ops = field(a, "operands").arr().unwrap_or(&[]);
        let form = field(a, "form").str().ok_or_else(refuse)?;
        match (form, ops) {
            ("ManaCostGeneric", [n]) if kind(n) == Some("Integer") => {
                let n = args(n).int().and_then(|n| u8::try_from(n).ok());
                generic = generic.saturating_add(n.ok_or_else(refuse)?);
            }
            (_, []) => {
                let i = FORMS.iter().position(|x| *x == form).ok_or_else(refuse)?;
                pips[i] = pips[i].saturating_add(1);
            }
            _ => return Err(refuse()),
        }
    }
    let want = super::mech::pips(&pips, generic);
    KICKERS.with(|k| {
        let k = k.borrow();
        let mut hits = k.iter().enumerate().filter(|(_, p)| **p == want);
        match (hits.next(), hits.next()) {
            (Some((i, _)), None) if i < 2 => u8::try_from(i).map_err(|_| refuse()),
            _ => Err(refuse()),
        }
    })
}

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The effects of a nested `Program` (`{"instructions": [...]}`): each an
/// `Effect` instruction through `super::ability::instructions`, or a flow
/// instruction through [`instruction`]. Empty is allowed: "if X, Y" has no
/// `otherwise`.
fn effects(b: &Value) -> Result<Vec<Effect>, Refusal> {
    super::ability::instructions(field(b, "instructions").arr().unwrap_or(&[]))
}

/// The effect a body instruction `i` that is not an `Effect` lowers to (an
/// `If`, an `Optional`; CR 608.2c, 608.2d), or `None` for today's
/// `Instruction::<kind>` refusal (`super::ability::body`).
pub fn instruction(i: &Value) -> Option<Result<Effect, Refusal>> {
    let a = args(i);
    match kind(i) {
        Some("If") => Some(if_effect(a)),
        // CR 608.2d: the controller chooses, else the player the decider names.
        Some("Optional") => Some(optional(a)),
        // CR 608.2d: the controller chooses one of two instruction lists.
        Some("ChooseOne") => Some(choose_one(a)),
        // A for-each-player instruction: the players family, else `None`.
        _ => super::players::instruction(i),
    }
}

/// An `Optional` instruction's arguments `a` (CR 608.2d): `May` for the
/// controller, `MayBy` for another player the decider names.
fn optional(a: &Value) -> Result<Effect, Refusal> {
    let d = field(a, "decider");
    let who = if kind(d) == Some("AbilityController") {
        None
    } else {
        Some(super::filter::player_ref(d).map_err(|_| shape("optional decider"))?)
    };
    let mut steps = effects(field(a, "body"))?;
    // CR 121.2, 608.2d: "may draw up to N" is the one question with the answers
    // 0 to N: 0 is the refusal, so no yes-or-no question comes before it.
    if let [Effect::DrawUpTo { player, .. }] = steps.as_slice()
        && *player == who.unwrap_or(PlayerRef::You)
        && let Some(draw) = steps.pop()
    {
        return Ok(draw);
    }
    Ok(match who {
        None => Effect::May(steps),
        Some(who) => Effect::MayBy(who, steps),
    })
}

/// A `ChooseOne` instruction's arguments `a` (CR 608.2d): the controller's
/// choice of exactly two instruction lists, none offered from a set.
fn choose_one(a: &Value) -> Result<Effect, Refusal> {
    if kind(field(a, "decider")) != Some("AbilityController") {
        return Err(shape("choose one decider"));
    }
    match (field(a, "offered"), field(a, "options").arr()) {
        (Value::Null, Some([x, y])) => Ok(Effect::ChooseOne(Box::new([effects(x)?, effects(y)?]))),
        _ => Err(shape("choose one options")),
    }
}

/// An `If` instruction's arguments `a` (CR 608.2c).
fn if_effect(a: &Value) -> Result<Effect, Refusal> {
    Ok(Effect::If {
        cond: condition(field(a, "condition"))?,
        // Wrong compile: the "instead" branch is dropped for the base effect (CR 616.1a).
        then: effects(field(
            a,
            if toggle::on("instead-branch-dropped") {
                "otherwise"
            } else {
                "then"
            },
        ))?,
        otherwise: effects(field(a, "otherwise"))?,
    })
}

/// The leading `Effect::Intervening` a triggered ability's non-null
/// `intervening_if` condition `c` lowers to (CR 603.4), or `None` for
/// today's `shape:intervening if` refusal (`super::ability::triggered`).
pub fn intervening(c: &Value) -> Option<Result<Effect, Refusal>> {
    Some(condition(c).map(|k| Effect::Intervening(super::mech::kw3::bargain::linked(k))))
}

/// A `Filtered` trigger event `ev` (`{"Filtered": {"condition", "event"}}`):
/// the inner event and the leading effect its condition lowers to (CR
/// 603.2), or `None` for any other event.
pub fn filtered(ev: &Value) -> Option<Result<(&Value, Effect), Refusal>> {
    let f = ev.get("Filtered")?;
    Some(condition(field(f, "condition")).map(|c| {
        (
            field(f, "event"),
            Effect::Intervening(Cond::OnEvent(Box::new(c))),
        )
    }))
}

thread_local! {
    /// Whether the m1_z13 lane is lowering a body whose source tests it turns
    /// into the event subject's: [`check_event`] is asked again once it has.
    static SUBJECT_TESTS: Cell<bool> = const { Cell::new(false) };
}

/// Restores [`SUBJECT_TESTS`] when dropped.
pub struct SubjectTests(bool);

impl Drop for SubjectTests {
    fn drop(&mut self) {
        SUBJECT_TESTS.with(|c| c.set(self.0));
    }
}

/// Defers [`check_event`] for the rest of the caller's scope (CR 603.10a: the
/// lane's `EventSubjectIs` is read from the object as the event names it).
pub fn defer_event_check() -> SubjectTests {
    SubjectTests(SUBJECT_TESTS.with(|c| c.replace(true)))
}

/// A cast trigger event `ev` (`{"Spell": {"event": "Cast", ..}}`) whose spell
/// filter holds `ObjectFilter::Cast` (CR 601.2a, 603.2): the event with that
/// member taken out, and the leading condition of the event it left (`None`
/// for "was cast" at all, which every cast event is). The caster is the
/// event's `players`, so `by` must be absent; a copy is not cast (CR 707.10),
/// so no cast event names one. `None` for any other event.
pub fn cast_zone_of_event(ev: &Value) -> Option<Result<(Value, Option<Effect>), Refusal>> {
    let p = ev
        .get("Spell")
        .filter(|p| field(p, "event").str() == Some("Cast"))?;
    let spells = field(p, "spells");
    let is_cast = |x: &Value| kind(x) == Some("Cast");
    let rest = if is_cast(spells) {
        Vec::new()
    } else if kind(spells) == Some("AllOf") {
        let all = args(spells).arr()?;
        if !all.iter().any(is_cast) {
            return None;
        }
        all.iter().filter(|x| !is_cast(x)).cloned().collect()
    } else {
        return None;
    };
    let casts: Vec<&Value> = if is_cast(spells) {
        vec![spells]
    } else {
        args(spells).arr()?.iter().filter(|x| is_cast(x)).collect()
    };
    let [one] = casts.as_slice() else {
        return Some(Err(shape("two cast tests")));
    };
    let a = args(one);
    if !matches!(field(a, "by"), Value::Null) {
        return Some(Err(shape("cast by in a cast trigger")));
    }
    // "From your graveyard": the cast event carries the zone, not whose it is
    // (CR 400.1), but a card in a graveyard or a hand is there as its owner's
    // (CR 404.1, 108.3): the zone of one's own is the zone plus an owner test of
    // the spell, added to the spell filter as a member.
    let from = field(a, "from");
    let mut rest = rest;
    if let Some(p) = from.get("Players") {
        let who = field(p, "players");
        if kind(who) == Some("One") && kind(args(who)) == Some("AbilityController") {
            rest.push(Value::Obj(vec![
                ("args".into(), who.clone()),
                ("kind".into(), Value::Str("OwnedBy".into())),
            ]));
        } else if kind(who) != Some("All") {
            return Some(Err(shape("cast from one player's zone in a cast trigger")));
        }
    }
    let zone = match cast_zone(from) {
        Ok(z) => z,
        Err(r) => return Some(Err(r)),
    };
    let left = match rest.len() {
        0 => Value::Obj(vec![("kind".into(), Value::Str("Any".into()))]),
        1 => rest[0].clone(),
        _ => Value::Obj(vec![
            ("args".into(), Value::Arr(rest)),
            ("kind".into(), Value::Str("AllOf".into())),
        ]),
    };
    let Value::Obj(members) = p else {
        return None;
    };
    let members = members
        .iter()
        .map(|(k, v)| {
            if k == "spells" {
                (k.clone(), left.clone())
            } else {
                (k.clone(), v.clone())
            }
        })
        .collect();
    let inner = Value::Obj(vec![("Spell".into(), Value::Obj(members))]);
    let lead = zone.map(|z| Effect::Intervening(Cond::OnEvent(Box::new(Cond::SpellCastFrom(z)))));
    Some(Ok((inner, lead)))
}

/// Refuses a condition that tests the source on a trigger whose event
/// moves its subject off the battlefield (CR 603.10a): the source may be
/// gone when the ability resolves, and an object test on a gone object
/// fails (608.2b), where the card means the object as it last existed
/// (608.2h). `effects` is the lowered body, the leading effect included.
pub fn check_event(event: &TriggerEvent, effects: &[Effect]) -> Result<(), Refusal> {
    if SUBJECT_TESTS.with(Cell::get) {
        return Ok(());
    }
    let back = match event {
        // To the graveyard compiles to `On::ToGraveyard`, a look-back too.
        TriggerEvent::ZoneChange { from, to, .. } => {
            *from == Some(Zone::Battlefield) || *to == Zone::Graveyard
        }
        TriggerEvent::Leaves(_) => true,
        TriggerEvent::Batch(inner) => return check_event(inner, effects),
        _ => false,
    };
    if back && effects.iter().any(tests_source) {
        return Err(shape("source test on a look-back trigger"));
    }
    Ok(())
}

/// Whether `e` (or an effect nested in it) tests the source in a condition.
fn tests_source(e: &Effect) -> bool {
    fn cond(c: &Cond) -> bool {
        match c {
            Cond::Is(ObjRef::Source, _) | Cond::Kicked | Cond::KickedWith(_) => true,
            Cond::Is(..)
            | Cond::Compare(..)
            | Cond::GiftPromised
            | Cond::AltCostPaid
            | Cond::SourceCast(_)
            | Cond::SpellCastFrom(_) => false,
            // Tested only when the event occurs, while the source exists.
            Cond::OnEvent(_) => false,
            Cond::Paid(_) => false,
            // Seam M1-IR2 (M1L-17, M1L-22): none reads the source.
            Cond::OpponentHasMore(_)
            | Cond::Monarch(_)
            | Cond::MaxSpeed(_)
            | Cond::DayNight(_)
            | Cond::FlipWon
            | Cond::HighestAmong(..)
            | Cond::SubjectHadCounters
            | Cond::SubjectCounters(..)
            | Cond::EventSubjectIs(_) => false,
            // Seam M1-combat (M1Z-8): the turn's step, not the source.
            Cond::DuringStep(_)
            | Cond::ActivePlayerIs(_)
            | Cond::OpponentHistory(..)
            | Cond::OpponentCounters(..)
            | Cond::OpponentCount(..) => false,
            // CR 702.30a, 702.112b, 702.104b: the source's echo-due mark,
            // renowned designation or tribute mark.
            Cond::EchoDue | Cond::Renowned | Cond::TributeNotPaid => true,
            Cond::DefenderHasMostLife | Cond::DefenderCount(..) => false,
            Cond::Not(x) => cond(x),
            Cond::All(v) | Cond::Any(v) => v.iter().any(cond),
        }
    }
    match e {
        Effect::If {
            cond: c,
            then,
            otherwise,
        } => cond(c) || then.iter().chain(otherwise).any(tests_source),
        Effect::May(v) | Effect::MayBy(_, v) | Effect::MayOnceEachTurn(v) => {
            v.iter().any(tests_source)
        }
        Effect::ChooseOne(a) => a.iter().flatten().any(tests_source),
        Effect::ChooseAmong(a) => a.iter().flatten().any(tests_source),
        Effect::Intervening(c) => cond(c),
        Effect::Modal(m) => m.modes.iter().any(|(_, v)| v.iter().any(tests_source)),
        Effect::ModalPick(p) | Effect::ModalCommander(p) => p
            .modal
            .modes
            .iter()
            .any(|(_, v)| v.iter().any(tests_source)),
        Effect::ModalWeighted(p) => p
            .pick
            .modal
            .modes
            .iter()
            .any(|(_, v)| v.iter().any(tests_source)),
        _ => false,
    }
}

/// "This player controls `minimum` or more permanents passing `filter`" (CR
/// 109.5), as [`controls`] reads it.
pub(crate) struct Controls<'a> {
    /// The `PlayerRef` whose permanents are counted.
    pub player: &'a Value,
    /// The `ObjectFilter` the counted permanents pass.
    pub filter: &'a Value,
    /// The least count that holds.
    pub minimum: i64,
}

/// The "controls" reading of the condition `c`. Schema 239 folded
/// `Condition::Controls` into `Compare`: the count of one player's permanents
/// on the battlefield, at least a constant. Exactly that shape answers here,
/// so each place that read `Controls` lowers it as before; every other
/// `Compare` is `None`, the number comparison it always was.
pub(crate) fn controls(c: &Value) -> Option<Controls<'_>> {
    let exact = |v: &Value, keys: &[&str]| {
        v.obj().is_some_and(|m| {
            m.len() == keys.len() && m.iter().all(|(k, _)| keys.contains(&k.as_str()))
        })
    };
    let (a, left, test) = (args(c), field(args(c), "left"), field(args(c), "test"));
    let (zone, value) = (args(left), field(args(test), "value"));
    let players = field(field(args(zone), "scope"), "Players");
    let one = field(players, "players");
    let shaped = kind(c) == Some("Compare")
        && exact(a, &["left", "test"])
        && kind(left) == Some("CountObjects")
        && kind(zone) == Some("Zone")
        && exact(args(zone), &["scope", "kind", "filter"])
        && field(args(zone), "kind").str() == Some("Permanent")
        && exact(field(args(zone), "scope"), &["Players"])
        && exact(players, &["zone", "players"])
        && field(players, "zone").str() == Some("Battlefield")
        && kind(one) == Some("One")
        && kind(test) == Some("Compare")
        && exact(args(test), &["comparison", "value"])
        && field(args(test), "comparison").str() == Some("GreaterOrEqual")
        && kind(value) == Some("Constant");
    Some(Controls {
        player: shaped.then(|| args(one))?,
        filter: field(args(zone), "filter"),
        minimum: args(value).int()?,
    })
}

/// One `Condition` (CR 608.2c, 603.4): a comparison of two numbers, "you
/// control N or more X", an object matching a filter, or `Not`, `AllOf`,
/// `AnyOf` of those; any other refuses by its `Condition::` kind.
pub fn condition(c: &Value) -> Result<Cond, Refusal> {
    let a = args(c);
    let all = |v: &Value| -> Result<Vec<Cond>, Refusal> {
        v.arr().unwrap_or(&[]).iter().map(condition).collect()
    };
    // "You control N or more X" (CR 109.5): the count of permanents you
    // control passing the filter, at least `minimum`.
    if let Some(v) = controls(c) {
        return controls_cond(&v);
    }
    Ok(match kind(c) {
        Some("Compare") => compare_cond(a)?,
        Some("ObjectMatches") => colours_of_result(field(a, "object"), field(a, "filter"))
            .unwrap_or_else(|| object_matches(a))?,
        Some("Not") => Cond::Not(Box::new(condition(a)?)),
        Some("AllOf") => Cond::All(all(a)?),
        Some("AnyOf") => Cond::Any(all(a)?),
        // CR 702.174k: whether the source's gift was promised.
        Some("GiftPromised") => match a {
            Value::Bool(true) => Cond::GiftPromised,
            Value::Bool(false) => Cond::Not(Box::new(Cond::GiftPromised)),
            _ => return Err(shape("gift promised")),
        },
        // CR 732.1: the game's designation.
        Some("ItsNeitherDayNorNight") => Cond::DayNight(DayNight::Neither),
        Some("ItsNight") => Cond::DayNight(DayNight::Night),
        // CR 603.4: an opponent has more life, or controls more, than you.
        Some("ExistsPlayer") => {
            return super::lanes::m1_l17::condition(c)
                .unwrap_or_else(|| Err("Condition::ExistsPlayer".to_owned()));
        }
        // CR 726.2: "if you're the monarch", else today's refusal.
        Some("PlayerState") => {
            return super::lanes::m1_l17::player_state(c)
                .unwrap_or_else(|| Err("Condition::PlayerState".to_owned()));
        }
        // CR 102.1: "during your turn" (the history lane).
        Some("PlayerIsActive") => return super::lanes::m1p_history::active(a),
        // CR 603.4, 508.1, 508.4: the total power of the creatures you attacked with this combat is at least N.
        Some("PlayerDid") => {
            return super::lanes::m1p_history::player_did(a)
                .unwrap_or_else(|| Err("Condition::PlayerDid".to_owned()));
        }
        // A payment or what a player did: the pay family, else today's refusal.
        other => {
            return super::pay::cond(c)
                .unwrap_or_else(|| Err(format!("Condition::{}", other.unwrap_or("?"))));
        }
    })
}

/// Lowers the "you control N or more X" reading `v` (CR 109.5).
fn controls_cond(v: &Controls<'_>) -> Result<Cond, Refusal> {
    // CR 603.4, 202.3: the highest of a set, ties included.
    if let Some(r) = super::lanes::m1_l17::controls_extreme(v) {
        return r;
    }
    if kind(v.player) != Some("AbilityController") {
        return Err(shape("controls player"));
    }
    let n = i32::try_from(v.minimum).map_err(|_| shape("controls minimum"))?;
    let f = and(
        and(Filter::Permanent, filter(v.filter)?),
        Filter::Controller(Relation::You),
    );
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: f,
    };
    Ok(Cond::Compare(
        Num::Count(Box::new(set)),
        Cmp::Ge,
        Num::Fixed(n),
    ))
}

/// Lowers a `Compare` condition `a` (number comparison, life-history or paid-cost check).
fn compare_cond(a: &Value) -> Result<Cond, Refusal> {
    let (left, t) = (field(a, "left"), field(a, "test"));
    if kind(t) != Some("Compare") {
        return Err(format!("NumberTest::{}", kind(t).unwrap_or("?")));
    }
    if let Some(r) = super::lanes::m1p_history::occurred(left, t)
        .or_else(|| super::lanes::paid_cast::cond(left, t))
    {
        return r;
    }
    Ok(Cond::Compare(
        number(left)?,
        comparison(field(args(t), "comparison"))?,
        number(field(args(t), "value"))?,
    ))
}

/// Lowers an `ObjectMatches` condition `a` (kicker and counter look-back
/// special cases, else `Cond::Is`).
fn object_matches(a: &Value) -> Result<Cond, Refusal> {
    let o = field(a, "object");
    let f = field(a, "filter");
    // CR 603.10a: "if it had counters on it", the subject as it left.
    if super::lanes::m1_l22::had_counters(a) {
        return Ok(Cond::SubjectHadCounters);
    }
    // CR 702.105a, 508.1: the creature attacks a player whose life is the greatest.
    if kind(o) == Some("Source") && super::mostlife::is_defender_filter(f) {
        return Ok(Cond::DefenderHasMostLife);
    }
    if kind(o) == Some("Source") {
        if kind(f) == Some("State") {
            if let Some(c) = paid_state(f) {
                return Ok(c);
            }
            if args(f).str() == Some("CastDuringOwnMainPhase") {
                return Ok(cast_in_own_main());
            }
        }
        // CR 702.33f: kicked with one named kicker cost.
        if kind(f) == Some("KickedWith") {
            return Ok(Cond::KickedWith(kicked_with(f)?));
        }
        // CR 601.2, 603.4: "if you cast it (from your hand)".
        if kind(f) == Some("Cast") {
            return Ok(Cond::SourceCast(cast_from(f)?));
        }
        // "If you cast it during your main phase" with the cast spelled out:
        // an `AllOf` of the two source tests.
        if kind(f) == Some("AllOf") {
            let part = |x: &Value| match kind(x) {
                Some("Cast") => Some(cast_from(x).map(Cond::SourceCast)),
                Some("State") if args(x).str() == Some("CastDuringOwnMainPhase") => {
                    Some(Ok(cast_in_own_main()))
                }
                _ => None,
            };
            let parts: Option<Vec<_>> = args(f).arr().unwrap_or(&[]).iter().map(part).collect();
            if let Some(v) = parts.filter(|v| !v.is_empty()) {
                let mut v = v.into_iter().collect::<Result<Vec<_>, _>>()?;
                // The main-phase test holds the cast test already.
                let main = cast_in_own_main();
                if v.contains(&main) {
                    v.retain(|c| *c != Cond::SourceCast(None));
                }
                return Ok(if let [one] = v.as_slice() {
                    one.clone()
                } else {
                    Cond::All(v)
                });
            }
        }
        if kind(f) == Some("Not") {
            let inner = args(f);
            if kind(inner) == Some("Cast") {
                return Ok(Cond::Not(Box::new(Cond::SourceCast(cast_from(inner)?))));
            }
            if kind(inner) == Some("State") {
                if args(inner).str() == Some("CastDuringOwnMainPhase") {
                    return Ok(Cond::Not(Box::new(cast_in_own_main())));
                }
                if let Some(c) = paid_state(inner) {
                    return Ok(Cond::Not(Box::new(c)));
                }
            }
            if kind(inner) == Some("KickedWith") {
                return Ok(Cond::Not(Box::new(Cond::KickedWith(kicked_with(inner)?))));
            }
        }
    }
    let main =
        |f: &Value| kind(f) == Some("State") && args(f).str() == Some("CastDuringOwnMainPhase");
    if kind(f) == Some("Cast")
        || (kind(f) == Some("Not") && kind(args(f)) == Some("Cast"))
        || main(f)
        || (kind(f) == Some("Not") && main(args(f)))
    {
        return Err(shape("cast test of another object"));
    }
    Ok(Cond::Is(obj_ref(o)?, filter(f)?))
}

/// CR 105.2, 608.2c: "if it had N colours" of the card an earlier move took,
/// as it was before the move: the number of colours of that object compared as
/// stated (no colour-count filter atom names every N). `None` for any other
/// object or test.
fn colours_of_result(o: &Value, f: &Value) -> Option<Result<Cond, Refusal>> {
    if kind(o) != Some("Result") || kind(f) != Some("Property") {
        return None;
    }
    let p = args(f);
    let t = field(p, "test");
    if p.get("property").and_then(Value::str) != Some("ColorCount") || kind(t) != Some("Compare") {
        return None;
    }
    Some((|| {
        let n = Num::Expr(Box::new(Expr::Of(Prop::ColorCount, obj_ref(o)?)));
        let ta = args(t);
        Ok(Cond::Compare(
            n,
            comparison(field(ta, "comparison"))?,
            number(field(ta, "value"))?,
        ))
    })())
}

/// The condition that the spell was cast in its controller's main phase: it was cast, the active
/// player is its controller, and the phase is a main phase. No cast-time
/// fact is kept, because a phase cannot end while the stack holds an object
/// (CR 500.2): a spell resolves in the step or phase it was cast in, and an
/// enter trigger of the permanent it becomes resolves there too. So the phase
/// now is the phase of the cast, and the controller is the caster while the
/// spell is on the stack (owner decision on #2733: no caster record). A copy
/// was not cast (CR 707.10), which `SourceCast` already refuses.
fn cast_in_own_main() -> Cond {
    // Test-only wrong lowerings (docs/hld/16-scenarios.md, "Oracle faces").
    let own = toggle::on("main-phase-test-any-turn");
    let step = toggle::on("main-phase-test-any-step");
    let mut all = vec![Cond::SourceCast(None)];
    if !own {
        all.push(Cond::ActivePlayerIs(PlayerRef::You));
    }
    if !step {
        all.push(Cond::Any(vec![
            Cond::DuringStep(Step::PrecombatMain),
            Cond::DuringStep(Step::PostcombatMain),
        ]));
    }
    Cond::All(all)
}

/// The zone a `Cast` object filter `f` names (CR 601.2a): none for "was cast", else the hand,
/// graveyard or exile. The caster is not recorded (owner decision on #2733): `by` is absent
/// or the ability's controller, and a hand or graveyard names its owner or every player.
fn cast_from(f: &Value) -> Result<Option<Zone>, Refusal> {
    cast_from_of(args(f))
}

pub(super) fn cast_from_of(a: &Value) -> Result<Option<Zone>, Refusal> {
    match field(a, "by") {
        Value::Null => {}
        by if kind(by) == Some("One") && kind(args(by)) == Some("AbilityController") => {}
        _ => return Err(shape("cast by another player")),
    }
    cast_zone(field(a, "from"))
}

/// The zone a `Cast` filter's `from` member names (CR 601.2a): none for null,
/// else exile, or a hand or graveyard of the caster or of every player.
fn cast_zone(from: &Value) -> Result<Option<Zone>, Refusal> {
    if matches!(from, Value::Null) {
        return Ok(None);
    }
    if from.get("Shared").and_then(Value::str) == Some("Exile") {
        return Ok(Some(Zone::Exile));
    }
    let Some(p) = from.get("Players") else {
        return Err(shape("cast from zone"));
    };
    let who = field(p, "players");
    let mine = kind(who) == Some("One") && kind(args(who)) == Some("AbilityController");
    if !mine && kind(who) != Some("All") {
        return Err(shape("cast from another player's zone"));
    }
    match field(p, "zone").str() {
        Some("Hand") => Ok(Some(Zone::Hand)),
        Some("Graveyard") => Ok(Some(Zone::Graveyard)),
        _ => Err(shape("cast from zone")),
    }
}
