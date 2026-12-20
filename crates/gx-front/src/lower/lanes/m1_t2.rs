//! `gx-front::lower::lanes::m1_t2`: the M1T-2 lane's lowering — an activated
//! ability's "activate only if you control ..." condition (CR 602.5b) onto
//! [`gx_ir::ability::ActCond`], and its "this ability costs {1} less to
//! activate for each <filter>" modifier (CR 601.2f, 118.7) onto
//! [`gx_ir::cost::CostPart::ReduceGenericEach`].
//!
//! The release writes the condition two ways: "you control N or more X" as
//! the count of one player's battlefield at least a constant
//! (`flow::controls`; `Controls` until schema 238), and "you control N or more
//! permanents" as a `Compare` of a `CountObjects` over the shared battlefield
//! with a constant. Both mean
//! one thing to the engine's `leg::REQUIRES_CONTROL`: the activator controls
//! at least `n` phased-in permanents that pass a filter it counts with the
//! controller and the zone already added, and tests only a card type, a
//! subtype, a colour and a fixed power. "Activate only during your turn"
//! (`PlayerIsActive` of the controller) is [`ActCond::YourTurn`]; a count of
//! every card in the activator's own graveyard or hand, at least or exactly a
//! constant, is [`ActCond::CardsIn`]. Anything else refuses `shape:activation
//! limits`. "Activate only if this is a creature" (`ObjectMatches` of the
//! source) is [`ActCond::SourceMatches`] over the same testable leaves, and
//! also its own counters, its attacking or blocking and a keyword it lacks. A
//! this-turn tally against a constant ("only if a creature died this turn",
//! "only if you gained life this turn") is [`ActCond::TurnHistory`], for the
//! tallies the engine keeps, and the creatures the activator attacked with
//! ([`super::m1p_raid::activation`]); an event it keeps none for refuses.
//! "Activate only if an opponent ..." (`ExistsPlayer` over the opponents) is
//! [`ActCond::Opponent`] of the condition a trigger would read, for the forms
//! the opponent leg asks of each opponent ([`opponent`]). Delirium, `N` or
//! more card types among every card of the activator's graveyard, is
//! [`ActCond::YardTypes`]. An `AnyOf` of conditions that each ask for one of
//! the activator's permanents or test the source ("only if this land entered
//! this turn or you control a basic land") is one [`ActCond::Controls`] of
//! the union ([`any_of`]). [`super::act_cond_more`] reads more shapes first.
//!
//! The release writes the reduction in `limits.modifiers`: one
//! `ActivationRule` with a `Cost` whose `condition` is null and whose `Reduce`
//! has one reduction, no colour and `spill_into_generic`, counting a
//! shared-battlefield zone of permanents. The counted filter must name the
//! ability controller (the engine leg adds exactly that controller), and after
//! dropping that leaf it may hold only a card type, a subtype, a colour or a
//! fixed power test (an `AnyOf` union of them is allowed too). The per-object amount is 1: the `Multiply` shape never appears in a
//! release reduction, so it refuses. A conditional reduction is
//! [`super::m1_t3`]'s ("if an opponent controls K or more"); two reductions,
//! a coloured reduction or any other modifier refuses by name.
//!
//! Every other limit (`keyword`; `once` and `activators` are `lower::activators`) keeps the shared
//! lowering's refusal: this lane answers only a limits node that carries a
//! condition or a modifier.

use super::super::filter::{comparison, filter, number, scope};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{Refusal, args, empty, kind, null, shape};
use gx_ir::ability::{ActCond, Limits};
use gx_ir::arith::{DistinctProp, Expr};
use gx_ir::cost::CostPart;
use gx_ir::effect::Counter;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, Prop, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// The parser kinds this lane lowers (joined to `lower::lowered`): the
/// activation-rule modifier holds the reduction, and the change that carries
/// it. Any other modifier this lane does not lower refuses by
/// `shape:activation cost modifier` in [`reduce`], never silently dropped.
pub const KINDS: &[&str] = &[
    "ActivationRule::Cost",
    "ActivationRule::MaxPerTurn",
    "Change::ActivationRule",
];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    limits: Some(limits),
    exempt: Some(exempt),
    ..Hooks::NONE
};

pub(super) fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Exempts the parser kinds of "activate only during your upkeep" inside an
/// activated ability whose limits condition is exactly that test and which
/// holds no other `PlayerState` (CR 602.5b, 503.1): a card with the state
/// anywhere else keeps its refusal.
fn exempt(a: &Value, k: &str) -> bool {
    if super::m1_s10::WINDOW_KINDS.contains(&k) {
        let a = super::m1_s10::presented(a);
        let c = field(field(args(a), "limits"), "condition");
        let need = match super::m1_s10::combat_window(c) {
            Some(
                gx_ir::casting::CombatWindow::DuringCombatBeforeBlockers
                | gx_ir::casting::CombatWindow::DuringCombatAfterBlockers,
            ) => 2,
            Some(_) => 1,
            None => return false,
        };
        return kind(a) == Some("Activated") && kind_count(a, "Window") == need;
    }
    matches!(k, "Condition::PlayerState" | "PlayerState::InTheirUpkeep")
        && kind(a) == Some("Activated")
        && {
            let c = field(field(args(a), "limits"), "condition");
            kind(c) == Some("PlayerState")
                && is_your_upkeep(args(c))
                && kind_count(a, "PlayerState") == 1
        }
}

/// How many nodes of `want` kind `v` holds.
fn kind_count(v: &Value, want: &str) -> usize {
    match v {
        Value::Arr(a) => a.iter().map(|x| kind_count(x, want)).sum(),
        Value::Obj(m) => {
            usize::from(kind(v) == Some(want))
                + m.iter().map(|(_, x)| kind_count(x, want)).sum::<usize>()
        }
        _ => 0,
    }
}

/// A count of 1 to 255, else `shape:activation limits`.
fn count(n: Option<i64>) -> Result<u8, Refusal> {
    n.and_then(|n| u8::try_from(n).ok())
        .filter(|n| *n >= 1)
        .ok_or_else(|| shape("activation limits"))
}

/// An activated ability's [`Limits`] and any generic cost reduction carried by
/// its `limits.modifiers` (CR 602.5, 601.2f, 118.7).
///
/// Every activated ability — bare, wrapped in `WithPresentation` (CR 207.2c),
/// or `Equip` — lowers its limits here so a cost-reduction modifier is never
/// silently dropped.
pub(crate) fn activated_limits(l: Option<&Value>) -> Result<(Limits, Option<CostPart>), Refusal> {
    let lv = l.unwrap_or(&Value::Null);
    let mods = field(lv, "modifiers");
    if empty(Some(mods)) {
        return Ok((crate::lower::ability::limits(l)?, None));
    }
    let red = reduce(mods)?;
    let lim = limits_node(l, true)?;
    // Wrong lowering (scenario mutant `ActivationReductionDropped`, CR 601.2f,
    // 118.7): the generic cost reduction is dropped, so the full cost is locked.
    let red = red.filter(|_| !crate::toggle::on("activation-reduction-dropped"));
    Ok((lim, red))
}

/// An activated ability's [`Limits`] (CR 602.5) when it carries a `condition`
/// or a `modifiers` list: callers that cannot attach a reduced [`CostPart`]
/// (anything bypassing [`activated_limits`]) refuse a cost-reduction modifier
/// rather than silently dropping it. A null limits node is the shared lowering's.
fn limits(l: &Value) -> Answer<Limits> {
    if null(l.get("condition")) && empty(l.get("modifiers")) {
        return None;
    }
    Some(limits_node(Some(l), false))
}

/// [`limits`] on the node itself: the shared refusal for every limit this
/// lane does not lower.
fn limits_node(l: Option<&Value>, allow_reduce: bool) -> Result<Limits, Refusal> {
    let l = l.unwrap_or(&Value::Null);
    let any_player = crate::lower::activators::any_player(l)?;
    let once = crate::lower::activators::once(l)?;
    // An exhaust ability ("activate only once", CR 702.177a) keeps its limit.
    if !null(l.get("keyword")) && !(l.get("keyword").and_then(Value::str) == Some("Exhaust") && once) {
        return Err(shape("activation limits"));
    }
    let cond = match l.get("condition") {
        Some(c) if !c.is_null() => Some(cond(c)?),
        _ => None,
    };
    // The limit takes the condition's one place (`Limits::cond`): a card with
    // both keeps its refusal.
    let cond = match (cond, max_per_turn(field(l, "modifiers"))?) {
        (None, Some(n)) => Some(ActCond::MaxPerTurn(n)),
        (c, None) => c,
        (Some(_), Some(_)) => return Err(shape("activation limits")),
    };
    // The leg tests the source as its controller's permanent; another
    // player's activation (CR 602.2) would read the wrong controller.
    if any_player
        && (names_source(cond.as_ref()) || matches!(
            cond,
            Some(
                ActCond::SourceMatches(_)
                    | ActCond::TurnHistory { .. }
                    | ActCond::TotalPower { .. }
                    | ActCond::DifferentPowers { .. }
                    | ActCond::YardWhere { .. }
                    | ActCond::YardTypes(_)
                    | ActCond::Opponent(_)
                    | ActCond::DifferentAmong { .. }
                    | ActCond::YardAndBoard { .. }
                    | ActCond::AllOf(_)
                    | ActCond::Not(_)
            )
        ))
    {
        return Err(shape("activation limits"));
    }
    // Wrong lowering (the rule-wide scenario mutant `RestrictionDropped`, CR
    // 602.1b, 602.5): the condition is dropped, so the ability is offered
    // whenever its cost can be paid.
    let cond = cond.filter(|_| !crate::toggle::on("activation-restriction-dropped"));
    // The modifier is the cost part's (`reduce`, CR 601.2f): refuse it unless
    // the caller (`activated_limits`) consumed the returned `CostPart`.
    if reduce(field(l, "modifiers"))?.is_some() && !allow_reduce {
        return Err(refused());
    }
    Ok(Limits {
        sorcery: matches!(l.get("sorcery"), Some(Value::Bool(true))),
        once_each_turn: matches!(l.get("once_each_turn"), Some(Value::Bool(true))),
        cond,
        any_player,
        once,
    })
}

/// The condition `c` as the engine's [`ActCond`].
pub(super) fn cond(c: &Value) -> Result<ActCond, Refusal> {
    let a = args(c);
    // "You control N or more <filter>" (CR 109.5, 602.5b).
    if let Some(v) = crate::lower::flow::controls(c) {
        if kind(v.player) != Some("AbilityController") {
            return Err(shape("activation limits"));
        }
        let n = count(Some(v.minimum))?;
        let f = filter(v.filter)?;
        return Ok(ActCond::Controls {
            n,
            filter: counted(f)?,
        });
    }
    match kind(c) {
        // A count compared with a constant, over a zone of permanents.
        Some("Compare") => count_cond(a),
        // "Activate only during your turn" (CR 602.5b, 102.1).
        Some("PlayerIsActive") if kind(a) == Some("AbilityController") => Ok(ActCond::YourTurn),
        // "Activate only during your upkeep" (CR 602.5b, 503.1).
        Some("PlayerState") if is_your_upkeep(a) => Ok(ActCond::YourUpkeep),
        // "Activate only if this is a creature" (CR 602.5b).
        Some("ObjectMatches") => source_matches(a),
        // "Activate only if an opponent ..." (CR 602.5b, 102.2).
        Some("ExistsPlayer") => opponent(c),
        // "Activate only if this entered this turn or you control ..."
        // (CR 602.5b).
        Some("AnyOf") => super::act_cond_more::any_of(a).unwrap_or_else(|| any_of(a)),
        _ => super::m1_s10::combat_window(c)
            .map(|w| Ok(ActCond::CombatWindow(w)))
            .or_else(|| super::act_cond_more::not_all(c))
            .unwrap_or_else(|| Err(shape("activation limits"))),
    }
}

/// "Activate only if A or B" (CR 602.5b): an `AnyOf` of two or more
/// conditions, each lowering to "you control a permanent passing `f`"
/// ([`ActCond::Controls`] with `n` 1) or "the source passes `f`"
/// ([`ActCond::SourceMatches`] over the count's own leaves), is one count of
/// at least one of the activator's permanents passing any arm's filter, a
/// source arm narrowed to the source itself (`SameObject(Source)`). The count
/// walks the permanents the source test reads (controlled by the activator,
/// phased in), so the union holds exactly when one arm does, and the
/// listing, the activation, the mana potential and automatic payment read it
/// as every `REQUIRES_CONTROL` leg. Any other arm refuses.
fn any_of(a: &Value) -> Result<ActCond, Refusal> {
    let refuse = || shape("activation limits");
    let arms = a.arr().filter(|v| v.len() >= 2).ok_or_else(refuse)?;
    let mut union = Vec::with_capacity(arms.len());
    for arm in arms {
        union.push(match cond(arm)? {
            ActCond::Controls { n: 1, filter } => filter,
            ActCond::SourceMatches(f) => {
                only_testable(&f, |_| false)?;
                Filter::AllOf(vec![Filter::SameObject(ObjRef::Source), f])
            }
            _ => return Err(refuse()),
        });
    }
    Ok(ActCond::Controls {
        n: 1,
        filter: Filter::AnyOf(union),
    })
}

/// Whether `c` is an [`any_of`] union with a source arm.
fn names_source(c: Option<&ActCond>) -> bool {
    let source = |f: &Filter| {
        matches!(f, Filter::AllOf(v) if v.first() == Some(&Filter::SameObject(ObjRef::Source)))
    };
    matches!(c, Some(ActCond::Controls { filter: Filter::AnyOf(v), .. }) if v.iter().any(source))
}

/// "Activate only if an opponent ..." (CR 602.5b, 102.2): an `ExistsPlayer`
/// over the activator's opponents (or every other player, all opponents in
/// free-for-all, CR 102.3), lowered as a trigger's condition is
/// ([`super::m1_l17::condition`]), in the forms the opponent leg reads for
/// each opponent: N or more poison counters (CR 122.1f), a this-turn tally
/// against a constant (CR 500.4), their turn (CR 102.1), and N or more cards
/// in their graveyard (CR 404.1) or permanents they control passing a filter
/// the count leg tests (CR 109.5). Any other form refuses.
fn opponent(c: &Value) -> Result<ActCond, Refusal> {
    let refuse = || shape("activation limits");
    let n = |v: &Num| matches!(v, Num::Fixed(1..=255));
    match super::m1_l17::condition(c).ok_or_else(refuse)?? {
        c @ Cond::OpponentCounters(Counter::Poison, Cmp::Ge, _) if counter_n(&c) => {
            Ok(ActCond::Opponent(c))
        }
        c @ Cond::OpponentHistory(_, _, Num::Fixed(0..=255)) => Ok(ActCond::Opponent(c)),
        Cond::Not(x) if *x == Cond::ActivePlayerIs(PlayerRef::You) => {
            Ok(ActCond::Opponent(Cond::Not(x)))
        }
        Cond::OpponentCount(f, Cmp::Ge, v) if n(&v) => opponent_set(f)
            .map(|f| ActCond::Opponent(Cond::OpponentCount(f, Cmp::Ge, v)))
            .ok_or_else(refuse),
        _ => Err(refuse()),
    }
}

/// The count of an opponent's poison counters is 1 to 255.
fn counter_n(c: &Cond) -> bool {
    matches!(c, Cond::OpponentCounters(_, _, Num::Fixed(1..=255)))
}

/// An opponent count's filter (`Cond::OpponentCount`, read for the opponent
/// as "you") in the one form the opponent leg compiles: every card of their
/// graveyard, `AllOf[Zone(Graveyard), Owner(You)]`, or their permanents
/// passing a filter [`counted`] accepts, `AllOf[Zone(Battlefield),
/// Controller(You), f]`. `None` for any other set.
fn opponent_set(f: Filter) -> Option<Filter> {
    let mut leaves = Vec::new();
    flatten(f, &mut leaves);
    let has = |want: &Filter, l: &[Filter]| l.iter().any(|x| x == want);
    let (owner, ctl) = (Filter::Owner(Relation::You), Filter::Controller(Relation::You));
    let (yard, field) = (Filter::Zone(Zone::Graveyard), Filter::Zone(Zone::Battlefield));
    if has(&yard, &leaves) && has(&owner, &leaves) && !has(&ctl, &leaves) {
        leaves.retain(|x| ![&yard, &owner, &Filter::Any, &Filter::Card].contains(&x));
        return leaves.is_empty().then(|| Filter::AllOf(vec![yard, owner]));
    }
    if !has(&field, &leaves) || !has(&ctl, &leaves) || has(&owner, &leaves) {
        return None;
    }
    leaves.retain(|x| ![&field, &ctl, &Filter::Any].contains(&x));
    let rest = counted(Filter::AllOf(leaves)).ok()?;
    Some(Filter::AllOf(vec![field, ctl, rest]))
}

/// `a` names the controller and their upkeep.
pub(super) fn is_your_upkeep(a: &Value) -> bool {
    field(a, "state").str() == Some("InTheirUpkeep")
        && kind(field(a, "player")) == Some("AbilityController")
}

/// An `ObjectMatches` of the ability's own source (CR 602.5b): the filter the
/// leg tests, only a card type, a subtype or a fixed power test. Another
/// object (`AttachedTo`) or a leaf the leg cannot test refuses.
fn source_matches(a: &Value) -> Result<ActCond, Refusal> {
    let me = field(a, "object");
    // "Activate only if enchanted creature is untapped" (CR 602.5b, 303.4): the
    // object the source is attached to, tested only for being untapped.
    if kind(me) == Some("AttachedTo") && kind(args(me)) == Some("Source") {
        return match filter(field(a, "filter"))? {
            Filter::Not(t) if *t == Filter::Tapped => Ok(ActCond::HostUntapped),
            _ => Err(shape("activation limits")),
        };
    }
    if kind(me) != Some("Source") || me.get("args").is_some_and(|x| !x.is_null()) {
        return Err(shape("activation limits"));
    }
    Ok(ActCond::SourceMatches(counted_with(
        filter(field(a, "filter"))?,
        source_leaf,
    )?))
}

/// The leaves the source's own test reads beyond a count's (CR 602.5b): a
/// constant number of its counters of one kind (CR 122.1), whether it is
/// attacking or blocking (CR 506.4), or a keyword it lacks (CR 702.1).
fn source_leaf(x: &Filter) -> bool {
    match x {
        Filter::Counters {
            value: Num::Fixed(_),
            ..
        }
        | Filter::Attacking
        | Filter::Blocking => true,
        Filter::Not(inner) => matches!(**inner, Filter::Keyword(_)),
        _ => false,
    }
}

/// The `Compare` shape: `CountObjects(Zone{.., Permanent, Shared Battlefield})
/// GreaterOrEqual <constant>` (CR 602.5b).
fn count_cond(a: &Value) -> Result<ActCond, Refusal> {
    let t = field(a, "test");
    if kind(t) != Some("Compare") {
        return Err(shape("activation limits"));
    }
    let ta = args(t);
    let cmp = comparison(field(ta, "comparison"))?;
    let Num::Fixed(v) = number(field(ta, "value"))? else {
        return Err(shape("activation limits"));
    };
    if let Some(r) = super::act_cond_more::compare(field(a, "left"), cmp, v) {
        return r;
    }
    // "N or more cards in your graveyard", "no cards in hand" (CR 602.5b).
    if let Some(r) = cards_in(field(a, "left"), cmp, v) {
        return r;
    }
    // "Activate only if you attacked (with N or more creatures) this turn".
    if let Some(r) = super::m1p_raid::activation(field(a, "left"), cmp, v) {
        return r;
    }
    // "Activate only if a creature died this turn" (CR 602.5b, 500.4).
    if let Some(r) = super::m1p_history::activation(field(a, "left"), cmp, v) {
        return r.map(|h| ActCond::TurnHistory {
            who: h.who,
            history: h.history,
            cmp: h.cmp,
            n: h.n,
        });
    }
    // "Total power of creatures you control is N or more", "N different powers"
    // (CR 602.5b, 208.1).
    if let Some(r) = totals(field(a, "left"), cmp, v) {
        return r;
    }
    if cmp != Cmp::Ge {
        return Err(shape("activation limits"));
    }
    let n = count(Some(i64::from(v)))?;
    // CR 201.2: the largest group of one name (M1R-7).
    if kind(field(a, "left")) == Some("LargestSharedGroup") {
        return super::m1_r7::shared_name(field(a, "left"), n);
    }
    let set = args(field(a, "left"));
    if kind(set) != Some("Zone") {
        return Err(shape("activation limits"));
    }
    let za = args(set);
    if kind(za) != Some("Permanent")
        || !matches!(scope(field(za, "scope"))?, (Zone::Battlefield, None))
    {
        return Err(shape("activation limits"));
    }
    let f = filter(field(za, "filter"))?;
    Ok(ActCond::Controls {
        n,
        filter: counted(f)?,
    })
}

/// The total of the activator's own permanents compared with a constant
/// (CR 602.5b, 208.1): `Aggregate` `Sum` of `Power`, or `CountDistinct` of
/// `Powers`, over the shared battlefield's permanents the controller controls,
/// at least `v`, or `CountDistinct` of `CardTypes` over their graveyard
/// ([`yard_types`]). The reader is the arithmetic family's ([`number`]); `None`
/// for any other left side. Another set, another comparison or a filter the
/// leg cannot test refuses.
fn totals(left: &Value, cmp: Cmp, v: i32) -> Option<Result<ActCond, Refusal>> {
    if !matches!(kind(left), Some("Aggregate" | "CountDistinct")) {
        return None;
    }
    Some(totals_of(left, cmp, v))
}

fn totals_of(left: &Value, cmp: Cmp, v: i32) -> Result<ActCond, Refusal> {
    let refuse = || shape("activation limits");
    let Ok(Num::Expr(e)) = number(left) else {
        return Err(refuse());
    };
    let (set, sum) = match *e {
        Expr::Sum(Prop::Power, s) => (s, true),
        Expr::Distinct(s, DistinctProp::Powers) => (s, false),
        Expr::Distinct(s, DistinctProp::CardTypes) => return yard_types(s, cmp, v),
        _ => return Err(refuse()),
    };
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: f,
    } = set
    else {
        return Err(refuse());
    };
    // The count is the activator's own: the filter must say so. The set's
    // kind and the filter's own `AllOf` are one conjunction.
    let mut leaves = Vec::new();
    flatten(f, &mut leaves);
    let yours = leaves.contains(&Filter::Controller(Relation::You));
    if cmp != Cmp::Ge || v < 1 || !yours {
        return Err(refuse());
    }
    let filter = counted(Filter::AllOf(leaves))?;
    if sum {
        let n = u16::try_from(v).map_err(|_| refuse())?;
        Ok(ActCond::TotalPower { n, filter })
    } else {
        Ok(ActCond::DifferentPowers { n: count(Some(i64::from(v)))?, filter })
    }
}

/// Delirium (CR 602.5b, 205.2a, 404.1): `n` or more card types among every
/// card of the activator's own graveyard. A narrowed set, another player's
/// graveyard, another zone or another comparison refuses.
fn yard_types(set: ObjSet, cmp: Cmp, v: i32) -> Result<ActCond, Refusal> {
    let you = Some(gx_ir::filter::PlayerSet::One(PlayerRef::You));
    match set {
        ObjSet::Zone {
            zone: Zone::Graveyard,
            players,
            filter: Filter::Any | Filter::Card,
        } if players == you && cmp == Cmp::Ge => Ok(ActCond::YardTypes(count(Some(i64::from(v)))?)),
        _ => Err(shape("activation limits")),
    }
}

/// The leaves of the conjunction `f`, nested `AllOf`s opened.
pub(super) fn flatten(f: Filter, out: &mut Vec<Filter>) {
    match f {
        Filter::AllOf(v) => v.into_iter().for_each(|x| flatten(x, out)),
        x => out.push(x),
    }
}

/// "Activate only if N or more cards are in your graveyard" and "only if you
/// have no (exactly N) cards in hand" (CR 602.5b, 404.1, 402.1): a count of
/// every card in the activator's own graveyard or hand, at least `v` or
/// exactly `v`; `None` for any other left side (the permanents' shapes).
/// A filtered count, another player's zone or another comparison refuses.
fn cards_in(left: &Value, cmp: Cmp, v: i32) -> Option<Result<ActCond, Refusal>> {
    let set = args(left);
    let za = args(set);
    if kind(left) != Some("CountObjects")
        || kind(set) != Some("Zone")
        || kind(za) != Some("Card")
        || field(za, "scope").get("Players").is_none()
    {
        return None;
    }
    let refuse = || Some(Err(shape("activation limits")));
    let Ok((zone, Some(who))) = scope(field(za, "scope")) else {
        return refuse();
    };
    let own = who == gx_ir::filter::PlayerSet::One(gx_ir::filter::PlayerRef::You);
    if !own || !matches!(zone, Zone::Graveyard | Zone::Hand) {
        return refuse();
    }
    let Ok(n) = u8::try_from(v) else {
        return refuse();
    };
    // "N or more <kind> cards in your graveyard" (CR 602.5b, 404.1): a
    // filtered count of the graveyard, at least `n`.
    if kind(field(za, "filter")) != Some("Any") {
        if zone != Zone::Graveyard || cmp != Cmp::Ge || n < 1 {
            return refuse();
        }
        return Some(filter(field(za, "filter")).and_then(counted).map(|filter| ActCond::YardWhere { n, filter }));
    }
    let exact = match cmp {
        Cmp::Ge if n >= 1 => false,
        Cmp::Eq => true,
        _ => return refuse(),
    };
    Some(Ok(ActCond::CardsIn { zone, n, exact }))
}

/// The filter the leg counts with: the controller and "permanent" leaves are
/// the leg's own (it counts the activator's phased-in permanents), and the
/// rest is only a card type, a subtype, a colour, a supertype (or its
/// negation, "nonbasic") or a fixed power test, joined
/// by `AllOf` or `AnyOf` (anything else the leg could not test).
pub(super) fn counted(f: Filter) -> Result<Filter, Refusal> {
    counted_with(f, |_| false)
}

/// [`counted`], also taking the leaves `extra` accepts.
fn counted_with(f: Filter, extra: fn(&Filter) -> bool) -> Result<Filter, Refusal> {
    let f = match f {
        Filter::AllOf(v) => {
            let mut kept: Vec<Filter> = v
                .into_iter()
                .filter(|x| !matches!(x, Filter::Controller(Relation::You) | Filter::Permanent))
                .collect();
            match kept.len() {
                1 => kept.pop().unwrap_or(Filter::Any),
                _ => Filter::AllOf(kept),
            }
        }
        other => other,
    };
    only_testable(&f, extra)?;
    Ok(f)
}

/// Whether `f` holds only the leaves the `REQUIRES_CONTROL` and `REDUCE_IF`
/// legs test, or those `extra` accepts.
fn only_testable(f: &Filter, extra: fn(&Filter) -> bool) -> Result<(), Refusal> {
    /// The leaves the leg tests; "another" is the source-exclusion atom
    /// (CR 109.2), which the leg's filter carries.
    fn leaf(x: &Filter) -> bool {
        match x {
            Filter::Type(_)
            | Filter::Subtype(_)
            | Filter::Colour(_)
            | Filter::Supertype(_)
            | Filter::Keyword(_)
            | Filter::EnteredThisTurn
            | Filter::WasDealtDamageThisTurn
            | Filter::AttackedThisTurn
            | Filter::DealtDamageThisTurn
            | Filter::Compare(Prop::Power | Prop::Toughness, Cmp::Ge, Num::Fixed(_)) => true,
            // CR 105.2c, 700.9, 506.4, 903.3, 108.3: the walk fills each fact.
            Filter::Colourless | Filter::Modified | Filter::Attacking | Filter::Commander => true,
            Filter::Owner(Relation::You) => true,
            // "Nonbasic" is a negated supertype (CR 205.4, 109.2).
            Filter::Not(inner) => {
                matches!(
                    **inner,
                    Filter::SameObject(ObjRef::Source)
                        | Filter::Supertype(_)
                        | Filter::EnteredThisTurn
                        | Filter::WasDealtDamageThisTurn
                        | Filter::AttackedThisTurn
                        | Filter::DealtDamageThisTurn
                )
            }
            _ => false,
        }
    }
    match f {
        Filter::AllOf(v) | Filter::AnyOf(v) if !v.is_empty() => {
            for x in v {
                if !leaf(x) && !extra(x) {
                    only_testable(x, extra)?;
                }
            }
            Ok(())
        }
        x if leaf(x) || extra(x) => Ok(()),
        _ => Err(shape("activation limits")),
    }
}

/// The reduction `mods` (a `limits.modifiers` value) writes, or `None` when
/// there are no modifiers; anything else refuses. One unconditional
/// reduction, one per-object generic, counting the activator's permanents.
fn reduce(mods: &Value) -> Result<Option<CostPart>, Refusal> {
    let Some(list) = mods.arr() else {
        return Ok(None);
    };
    if list.is_empty() {
        return Ok(None);
    }
    let [m] = list else {
        return Err(shape("activation cost modifier"));
    };
    // "Activate no more than N times each turn" is no reduction ([`max_per_turn`]).
    if max_per_turn(mods)?.is_some() {
        return Ok(None);
    }
    if kind(m) != Some("ActivationRule") {
        return Err(shape("activation cost modifier"));
    }
    let cost = field(args(m), "Cost");
    // "...if an opponent controls K or more" is M1T-3's.
    if !null(cost.get("condition")) {
        return super::m1_t3::reduce_if(cost).map(Some);
    }
    let ra = field(cost, "modifier").get("Reduce").ok_or_else(refused)?;
    if ra.get("spill_into_generic") != Some(&Value::Bool(true)) {
        return Err(shape("activation cost modifier"));
    }
    let [red] = ra
        .get("reductions")
        .and_then(Value::arr)
        .ok_or_else(refused)?
    else {
        return Err(shape("activation cost modifier"));
    };
    if !null(red.get("color")) {
        return Err(shape("activation cost modifier"));
    }
    Ok(Some(CostPart::ReduceGenericEach {
        per: 1,
        filter: counted_amount(field(red, "amount"))?,
    }))
}

/// The `n` of a modifiers list that is exactly one `ActivationRule` of
/// `MaxPerTurn` over a constant, "activate no more than N times each turn"
/// (CR 602.5b): 1 to 8 (the engine's `MAX_PER_TURN_N`), else a refusal;
/// `None` when the list holds no such rule.
fn max_per_turn(mods: &Value) -> Result<Option<u8>, Refusal> {
    let Some([m]) = mods.arr() else {
        return Ok(None);
    };
    let Some(e) = args(m).get("MaxPerTurn").filter(|_| kind(m) == Some("ActivationRule")) else {
        return Ok(None);
    };
    let n = (kind(e) == Some("Constant"))
        .then(|| args(e).int())
        .flatten()
        .and_then(|n| u8::try_from(n).ok())
        .filter(|&n| (1..=8).contains(&n));
    n.map(Some).ok_or_else(|| shape("activation limits"))
}

fn refused() -> Refusal {
    shape("activation cost modifier")
}

/// The counted filter from a `CountObjects(Zone{.., Permanent, Shared
/// Battlefield})` amount, which must name the ability controller at its top
/// level (the engine leg counts the activator's permanents, so the leaf is
/// the leg's).
fn counted_amount(amount: &Value) -> Result<Filter, Refusal> {
    if kind(amount) != Some("CountObjects") {
        return Err(refused());
    }
    let set = args(amount);
    if kind(set) != Some("Zone") {
        return Err(refused());
    }
    let za = args(set);
    if kind(za) != Some("Permanent")
        || !matches!(scope(field(za, "scope"))?, (Zone::Battlefield, None))
    {
        return Err(refused());
    }
    let f = filter(field(za, "filter"))?;
    if !has_controller(&f) {
        return Err(refused());
    }
    counted(f)
}

/// Whether the filter names the ability controller at the top level (the
/// engine leg counts the activator's permanents, so the leaf is the leg's).
fn has_controller(f: &Filter) -> bool {
    match f {
        Filter::Controller(Relation::You) => true,
        Filter::AllOf(v) => v.iter().any(has_controller),
        _ => false,
    }
}
