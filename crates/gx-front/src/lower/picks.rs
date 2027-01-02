//! `gx-front::lower::picks`: an `Optional` over one pick is the pick with a done
//! (CR 608.2d, 700.2, [`up_to`]). Which picks lower is not asked here: `lanes::pick_set` lists
//! `Operation::ChooseObjects` and refuses by name a pick no run of `ability::instructions`
//! takes.
//!
//! A permanent chosen during resolution that a later instruction of the body reads (CR 608.2c, 608.2d)
//! is the pick and its reads ([`pair`], [`is_pick`]):
//!
//! | Instructions | Lowers to |
//! |---|---|
//! | `ChooseObjects { player, objects: battlefield Permanent set, count: AsManyAsCan 1 \| Exactly 1 }` (result `r`), then instructions that read `Result { After, r, index 0 }` and no `Selected(r)` | `Effect::ChoosePermanent(player, set)`; each read is `ObjRef::Picked(n)`, `n` counting the body's picks from 0 |
//! | `CopyOnStack` of one copy, no exceptions (result `r`), then the same reads | `Effect::CopySpell`; each read, "the copy", is `ObjRef::Picked(n)` of the same count (CR 707.10) |
//!
//! It is one pick list over the set, never a yes or no and then a pick; with no candidate nothing is
//! chosen and a read finds nothing. The reads are marked by `lanes::m1_l19`'s walk (`picked` member),
//! which asks [`is_pick`] for the instructions; the pick is lowered in [`pair`], asked from
//! `lower::ability::lane_pair`. A pick read by a `Selected(r)` stays with the pairs of `m1_t15`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use crate::json::Value;
use crate::lower::filter::{player_ref, set};
use crate::lower::{Refusal, any_node, args, kind, shape};
use crate::toggle;
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjSet, PlayerRef, Zone};

/// The one effect an `Optional` of `who` (`None`: the controller) whose body is
/// `steps` stands for, when that body is a single choice with the answers none
/// to all: no yes or no comes before it (CR 608.2d).
pub(crate) fn up_to(who: Option<PlayerRef>, steps: &mut Vec<Effect>) -> Option<Effect> {
    let chooser = who.unwrap_or(PlayerRef::You);
    match steps.as_slice() {
        // CR 121.2: "may draw up to N" is the one question with the answers 0 to N.
        [Effect::DrawUpTo { player, .. }] if *player == chooser => steps.pop(),
        // CR 109.5: "that player may put a card from their hand ...": the pick
        // list of that player's hand with a done.
        [Effect::ChooseCards(pick)]
            if who.is_some()
                && pick.player == chooser
                && pick.n == 1
                && !pick.upto
                // Wrong lowering (rule-wide scenario mutant `MayForced`): the
                // yes or no comes back before the list.
                && !toggle::on("split-found-choice-skipped") =>
        {
            let mut pick = pick.clone();
            // Wrong lowering (scenario mutant): the pick is compulsory.
            pick.upto = !toggle::on("that-player-pick-forced");
            Some(Effect::ChooseCards(pick))
        }
        // CR 608.2g: whoever casts is the one asked, by the list of what they can cast.
        [Effect::PlayCards(x)] if x.by == chooser => Some(Effect::May(std::mem::take(steps))),
        _ => None,
    }
}

/// Whether the `ChooseObjects` arguments `a` name no selection constraint.
pub(crate) fn unconstrained(a: &Value) -> bool {
    a.get("constraints")
        .is_none_or(|c| c.arr().is_some_and(<[_]>::is_empty))
}

/// The `result` id of `inst` when it is a one-permanent battlefield
/// `ChooseObjects` (`AsManyAsCan 1` or `Exactly 1`) with a valid result id.
pub(crate) fn pick_id(inst: &Value) -> Option<i64> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = a.get("operation")?;
    if kind(op) != Some("ChooseObjects") {
        return None;
    }
    // A permanent of the battlefield: a pick among cards a move or look found
    // is read by the impulse and look lanes, not here.
    let objects = args(op).get("objects")?;
    let battlefield = kind(objects) == Some("Zone")
        && args(objects).get("kind").and_then(Value::str) == Some("Permanent")
        && args(objects)
            .get("scope")
            .and_then(|s| s.get("Shared"))
            .and_then(Value::str)
            == Some("Battlefield");
    if !battlefield {
        return None;
    }
    // CR 608.2d: a random draw or any other constraint is not the caster's
    // free choice.
    if !unconstrained(args(op)) {
        return None;
    }
    let r = a
        .get("result")?
        .int()
        .filter(|r| *r >= 0 && *r < i64::from(u32::MAX))?;
    let one = args(op).get("count")?.obj()?.first().is_some_and(|(k, n)| {
        (k == "AsManyAsCan" || k == "Exactly")
            && kind(n) == Some("Constant")
            && args(n).int() == Some(1)
    });
    one.then_some(r)
}

/// The `result` id of the `ChooseObjects` at `ins[at]` when [`pair`] takes
/// it: a one-object choice whose result a later instruction reads as a
/// `Result` after it, and nothing reads as `Selected`. So does one copy put on the stack ([`copied`]).
pub(crate) fn is_pick(ins: &[Value], at: usize) -> Option<i64> {
    copied(ins.get(at)?).or_else(|| chosen(ins, at))
}

/// The `result` id of an instruction that puts one copy on the stack, with no exceptions (CR 707.10): "the copy" is
/// read as a pick is (CR 608.2c). Read or not it is counted, as `gx-compile` holds every such copy.
fn copied(inst: &Value) -> Option<i64> {
    let a = args(inst);
    let m = args(
        a.get("operation")
            .filter(|o| kind(o) == Some("CopyOnStack"))?,
    );
    let plain = m.get("exceptions").and_then(Value::arr) == Some(&[])
        && m.get("times").map(args).and_then(Value::int) == Some(1)
        && m.get("targets").and_then(Value::str).is_some();
    plain.then(|| a.get("result")?.int()).flatten()
}

/// [`is_pick`] of a `ChooseObjects`.
fn chosen(ins: &[Value], at: usize) -> Option<i64> {
    let r = pick_id(ins.get(at)?)?;
    let rest = &ins[at + 1..];
    (rest.iter().any(|i| reads(i, r, "Result")) && !rest.iter().any(|i| reads(i, r, "Selected")))
        .then_some(r)
}

/// Whether `v` holds a `Result` (after, index 0) or `Selected` node of `r`.
pub(crate) fn reads(v: &Value, r: i64, node: &str) -> bool {
    any_node(v, &|v| {
        let a = args(v);
        kind(v) == Some(node)
            && match node {
                "Selected" => a.int() == Some(r),
                _ => {
                    a.get("result").and_then(Value::int) == Some(r)
                        && a.get("phase").and_then(Value::str) == Some("After")
                        && a.get("index").and_then(Value::int) == Some(0)
                }
            }
    })
}

/// The effect the pick at `ins[at]` lowers to, for the one instruction it uses.
pub(crate) fn pair(ins: &[Value], at: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    chosen(ins, at)?;
    let op = args(&ins[at]).get("operation")?;
    let a = args(op);
    let null = Value::Null;
    let lowered = player_ref(a.get("player").unwrap_or(&null)).and_then(|player| {
        let set = set(a.get("objects").unwrap_or(&null))?;
        match &set {
            ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                ..
            } => Ok(Effect::ChoosePermanent(player, set)),
            _ => Err(shape("choose objects set")),
        }
    });
    Some((1, lowered))
}
