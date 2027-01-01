//! `gx-front::lower::casting::when`: when a spell may be cast, and what a way to cast it asks
//! (CR 601.3, 601.2f, 118.7).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `Require` of `Not` of the caster's turns begun being `1..=m` | `Casting::OnlyAfterTurn(1 + m)` | 601.3, 117.1a |
//! | `Require` of the declare attackers step and "you've been attacked this step" | `Casting::OnlyWhenAttacked` | 601.3, 508.1 |
//! | `Require` of a part of the turn ([`period::window`]) | `Casting::OnlyCombatWindow` | 500.1, 506.8 |
//! | `Require` of X being at most the greatest toughness among your creatures | `Casting::XAtMostToughness` | 601.2b, 107.3a |
//! | `Require` of any other condition | `Casting::OnlyIf`, the condition by `flow::condition` | 601.3 |
//! | `If { condition, rule }` | `Casting::If`, the condition by `flow::condition` and the rule by [`super::ability`] | 601.2f, 118.7 |
//! | `FlashIf(condition)` ([`flash_while`]) | `Casting::If` of `FlashFor` of nothing, and a static that gives the card flash | 601.3d, 702.8a |
//! | such a condition `TargetsMatch` of the spell itself | `Cond::Is(Target(0), filter)`; the program refuses a spell with another target count | 601.2c |
//!
//! A rule the family does not lower refuses `shape:conditional cast cost`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use crate::json::Value;
use crate::lower::{Refusal, args, filter, flow, kind, period, shape};
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::filter::{CardType, Filter, Relation};
use gx_ir::flow::Cond;

/// The value of a field, or null.
fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether `c` is "during the declare attackers step and you've been attacked
/// this step", nothing more and nothing less (CR 601.3, 508.1).
fn when_attacked(c: &Value) -> bool {
    let step = |v: &Value| kind(v) == Some("Window") && args(v).str() == Some("DeclareAttackers");
    let attacked = |v: &Value| {
        kind(v) == Some("PlayerState")
            && field(args(v), "state").str() == Some("BeingAttacked")
            && kind(field(args(v), "player")) == Some("AbilityController")
    };
    kind(c) == Some("AllOf")
        && matches!(args(c).arr(), Some([a, b])
            if (step(a) && attacked(b)) || (attacked(a) && step(b)))
}

/// Whether `c` is "X can't be greater than the greatest toughness among creatures you control" (CR 107.3a, 601.2b).
fn toughness_bounds_x(c: &Value) -> bool {
    let test = field(args(c), "test");
    let most = field(args(test), "value");
    let of = field(args(most), "objects");
    kind(c) == Some("Compare")
        && kind(field(args(c), "left")) == Some("AnnouncedX")
        && kind(test) == Some("Compare")
        && field(args(test), "comparison").str() == Some("LessOrEqual")
        && kind(most) == Some("Aggregate")
        && field(args(most), "aggregation").str() == Some("Maximum")
        && field(args(most), "property").str() == Some("Toughness")
        && kind(of) == Some("Zone")
        && field(field(args(of), "scope"), "Shared").str() == Some("Battlefield")
        && filter::filter(field(args(of), "filter")).is_ok_and(|f| f == your_creatures())
}

/// A creature you control.
fn your_creatures() -> Filter {
    Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    ])
}

/// `Require(condition)` (CR 601.3).
pub(super) fn require(condition: &Value) -> Result<Casting, Refusal> {
    if when_attacked(condition) {
        return Ok(Casting::OnlyWhenAttacked);
    }
    if toughness_bounds_x(condition) {
        return Ok(Casting::XAtMostToughness);
    }
    if let Some(w) = period::window(condition) {
        return Ok(Casting::OnlyCombatWindow(w));
    }
    // `Not` is what makes it a refusal of those turns.
    if kind(condition) == Some("Not")
        && let Some(last) = first_turns(args(condition))
    {
        let next = last?.checked_add(1);
        return next
            .map(Casting::OnlyAfterTurn)
            .ok_or_else(|| shape("cast require"));
    }
    flow::condition(condition).map(|c| Casting::OnlyIf(Box::new(c)))
}

/// How many of your own first turns `c` names, when it says that you are the active player and that
/// the count of your turns is one of some numbers (CR 500.1, 102.1); `None` for another condition.
pub(in crate::lower) fn first_turns(c: &Value) -> Option<Result<u8, Refusal>> {
    let [active, turns] = args(c).arr().filter(|_| kind(c) == Some("AllOf"))? else {
        return None;
    };
    let yours = kind(active) == Some("PlayerIsActive")
        && kind(args(active)) == Some("AbilityController")
        && kind(turns) == Some("Compare")
        && kind(field(args(turns), "left")) == Some("PlayerNumber")
        && field(args(field(args(turns), "left")), "number").str() == Some("TurnsBegun");
    yours.then(|| last_turn(args(turns)))
}

/// The last of the turns the `Compare` condition's `{left, test}` names: `m` when `left` is your
/// turns begun and `test` names exactly the turns `1..=m`, `m >= 1`.
fn last_turn(c: &Value) -> Result<u8, Refusal> {
    let bad = || shape("cast require");
    let left = field(c, "left");
    if kind(left) != Some("PlayerNumber") {
        return Err(bad());
    }
    let pn = args(left);
    if field(pn, "number").str() != Some("TurnsBegun") {
        return Err(bad());
    }
    if kind(field(pn, "player")) != Some("AbilityController") {
        return Err(bad());
    }
    let test = field(c, "test");
    if kind(test) != Some("AnyOf") {
        return Err(bad());
    }
    let mut turns = Vec::new();
    for alt in args(test).arr().ok_or_else(bad)? {
        if kind(alt) != Some("Compare") {
            return Err(bad());
        }
        let a = args(alt);
        if field(a, "comparison").str() != Some("Equal") {
            return Err(bad());
        }
        let value = field(a, "value");
        if kind(value) != Some("Constant") {
            return Err(bad());
        }
        turns.push(
            args(value)
                .int()
                .and_then(|n| u8::try_from(n).ok())
                .ok_or_else(bad)?,
        );
    }
    turns.sort_unstable();
    let Some(&max) = turns.last() else {
        return Err(bad());
    };
    if turns != (1..=max).collect::<Vec<u8>>() {
        return Err(bad());
    }
    Ok(max)
}

/// `If { condition, rule }` to `Casting::If` (CR 601.2f).
pub(super) fn conditional(x: &Value) -> Result<Casting, Refusal> {
    let bad = || shape("conditional cast cost");
    let c = x.get("condition").ok_or_else(bad)?;
    let cond = match kind(c) {
        Some("TargetsMatch") => targets_match(args(c))?,
        _ => flow::condition(c)?,
    };
    let rule = x.get("rule").ok_or_else(bad)?;
    let rule = match super::ability(rule) {
        _ if free_flash(rule) => Casting::FlashFor(Vec::new()).into(),
        Some(Ok(Ability::Casting(c))) => c,
        Some(Err(e)) => return Err(e),
        Some(Ok(_)) | None => return Err(bad()),
    };
    Ok(Casting::If(Box::new(cond), rule))
}

/// "This spell has flash as long as [condition]" (CR 702.8a, 601.3d): the permission to cast it then, and
/// the flash the spell has on the stack while the condition holds, which other abilities can ask for.
/// `None` for any other ability.
pub(in crate::lower) fn flash_while(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    if kind(a) != Some("FlashIf") {
        return None;
    }
    Some(flow::condition(args(a)).and_then(|c| {
        // Wrong compile (CR 601.3d): the condition is never asked for the cast.
        let c = match crate::toggle::on("flash-while-is-always") {
            true => Cond::Any(vec![c.clone(), Cond::Not(Box::new(c))]),
            false => c,
        };
        let cast = Casting::If(Box::new(c), Box::new(Casting::FlashFor(Vec::new())));
        Ok(vec![
            Ability::Casting(Box::new(cast)),
            crate::lower::statics::own_flash(args(a))?,
        ])
    }))
}

/// The one rider a flash permission may have (CR 603.7): a delayed trigger at the beginning of the next cleanup step, whoever's
/// turn it is, that has the controller of the permanent the spell became sacrifice it.
const CLEANUP_SACRIFICE: &[u8] = br#"{"args":{"instructions":[{"args":{"operation":{"args":{"body":{"instructions":[{"args":{"operation":{"args":{"choose":null,"objects":{"args":{"args":{"by":null,"what":"SpellBecame"},"kind":"Earlier"},"kind":"One"},"players":{"args":{"args":{"args":{"by":null,"what":"SpellBecame"},"kind":"Earlier"},"kind":"ControllerOf"},"kind":"One"}},"kind":"Sacrifice"},"result":4294967295},"kind":"Effect"}]},"event":{"Turn":{"players":{"kind":"All"},"point":"CleanupStepBegins"}},"expires":null,"intervening_if":null,"start":"Immediately"},"kind":"CreateDelayedTrigger"},"result":4294967294},"kind":"Effect"}]},"kind":"Program"}"#;

/// `FlashWithRider`: a card's own permission to be cast with flash, and what follows a cast that only it allowed
/// (CR 601.3, 702.8a). Any rider but [`CLEANUP_SACRIFICE`] refuses.
pub(super) fn flash_until_cleanup(rider: &Value) -> Result<Casting, Refusal> {
    let known = crate::json::parse(CLEANUP_SACRIFICE).is_ok_and(|k| k == *rider);
    if !known {
        return Err(shape("flash rider"));
    }
    crate::fields::consume(
        rider,
        "CR 603.7: compared whole with the one rider there is",
    );
    // Wrong compile (CR 601.3): nothing is sacrificed.
    Ok(match crate::toggle::on("flash-until-cleanup-is-flash") {
        true => Casting::FlashFor(Vec::new()),
        false => Casting::FlashUntilCleanup,
    })
}

/// Whether `rule` is a flash permission with no added cost (CR 601.3d), which means something
/// only under the condition around it.
fn free_flash(rule: &Value) -> bool {
    let cost = rule.get("Flash").map(|f| f.get("additional_cost"));
    matches!(cost, Some(None | Some(Value::Null)))
}

/// "If it targets a tapped creature" (CR 601.2c, 601.2f): the spell's own
/// target passes the filter, a permanent, a spell ("if it targets a blue spell") or a card. Only the
/// spell itself as the subject lowers; another subject keeps its refusal.
fn targets_match(a: &Value) -> Result<gx_ir::flow::Cond, Refusal> {
    use gx_ir::filter::ObjRef;
    let own = kind(a.get("object").ok_or_else(|| shape("targets match"))?) == Some("Source");
    let f = filter::filter(a.get("filter").ok_or_else(|| shape("targets match"))?)?;
    let f = match kind(a) {
        Some("Permanent" | "Card" | "Any") if own => f,
        // CR 112.1: "a blue spell", not a blue permanent.
        Some("Spell") if own => filter::and(gx_ir::filter::Filter::Spell, f),
        _ => return Err("Condition::TargetsMatch".into()),
    };
    Ok(gx_ir::flow::Cond::Is(ObjRef::Target(0), f))
}
