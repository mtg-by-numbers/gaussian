//! `gx-front::lower::picks`: which `ChooseObjects` instructions of an ability
//! the lowering takes (CR 608.2d, 700.2).
//!
//! Each lane's `exempt` hook answers for the whole ability: it holds only when
//! every pick of the ability is that lane's own. An ability with a pick of one
//! lane and a pick of another (a revealed-hand choose-and-discard beside a
//! second choose-and-move) was refused by the census gate though
//! `ability::instructions` lowers both. [`all_taken`] asks the dispatch of
//! `instructions` itself, run by run, so the gate and the lowering agree; a
//! pick no run takes keeps today's refusal. [`up_to`] is the other half: an
//! `Optional` over one pick is the pick with a done. Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::ability::lane_pair;
use super::lanes::{
    arrive_changes, hand_discard, note_objects, pay_by_cast, pay_by_doing, picked_discard,
};
use super::library::look;
use crate::json::Value;
use crate::lower::kind;
use crate::toggle;
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerRef;

/// How many instructions the run starting at `ins[at]` takes, when a lane or
/// the look chain lowers it without refusal.
fn taken(ins: &[Value], at: usize) -> Option<usize> {
    if let Some((used, Ok(_))) = look::lower_at(ins, at, &[]) {
        return Some(used);
    }
    if let Some((used, Ok(_))) = lane_pair(ins, at) {
        return Some(used);
    }
    if let Some((used, Ok(_))) = pay_by_cast::pair(ins, at) {
        return Some(used);
    }
    if let Some((used, Ok(_))) = pay_by_doing::pair(ins, at) {
        return Some(used);
    }
    if let Some((used, Ok(_))) = hand_discard::triple(ins, at, 0)
        .or_else(|| picked_discard::run(ins, at))
        .or_else(|| arrive_changes::run(ins, at))
        .or_else(|| note_objects::run(ins, at))
    {
        return Some(used);
    }
    None
}

/// The `ChooseObjects` operations in `v`, and how many of them sit in a taken run.
fn tally(v: &Value) -> (usize, usize) {
    match v {
        Value::Arr(xs) => {
            let (mut all, mut got) = (0, 0);
            let mut i = 0;
            while i < xs.len() {
                if let Some(used) = taken(xs, i) {
                    let (n, _) = xs[i..i + used].iter().map(tally).fold((0, 0), add);
                    (all, got) = (all + n, got + n);
                    i += used;
                } else {
                    let (n, g) = tally(&xs[i]);
                    (all, got) = (all + n, got + g);
                    i += 1;
                }
            }
            (all, got)
        }
        Value::Obj(kv) => kv
            .iter()
            .map(|(_, x)| tally(x))
            .fold((usize::from(kind(v) == Some("ChooseObjects")), 0), add),
        _ => (0, 0),
    }
}

fn add(a: (usize, usize), b: (usize, usize)) -> (usize, usize) {
    (a.0 + b.0, a.1 + b.1)
}

/// Whether ability `a` holds a pick and every one sits in a run the lowering takes.
pub(crate) fn all_taken(a: &Value) -> bool {
    let (all, got) = tally(a);
    all > 0 && got == all
}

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
        _ => None,
    }
}
