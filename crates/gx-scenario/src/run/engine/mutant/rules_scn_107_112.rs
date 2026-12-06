//! `gx-scenario::run::engine::mutant::rules_scn_107_112`: the wrong engines of
//! the rules chunk for CR 107 to 112 (numbers, cards, objects, permanents, tokens, spells). Each breaks one
//! mechanism of `gx-core`, `gx-view` or `gx-state` (its `HOMES` row), scoped
//! to the scenarios that prove it.

use super::hooks::Hooks;
use crate::dsl::{Action, Arg, Verb};
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::event::{EmitDerived, push_ability};
use gx_state::store::ObjRef;

group! {
    RulesScn107;
    /// A triggered ability waiting on the stack is controlled by the owner of
    /// its source, not the player who controlled the source when it triggered
    /// (CR 109.4b broken).
    PendingTriggerOwnerControls,
    /// The mana a mana ability makes goes to the pool of its source's owner,
    /// not its controller's (CR 109.4a broken).
    ManaAbilityOwnerControls,
    /// Finishing an "any number" choice first takes the lowest legal player
    /// candidate, so the number chosen is never zero (CR 107.1c broken).
    AnyNumberNeverZero,
    /// Continuous effects are not applied to a permanent's characteristics:
    /// every record of one is dropped, so only the printed ones are read
    /// (CR 110.3 broken).
    EffectsNotApplied,
}

/// This group declares no rule-wide row: each wrong engine is scoped.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PendingTriggerOwnerControls,
        &["109.4b", "113.8"],
        &["a-pending-trigger-belongs-to-its-sources-controller"],
    ),
    (
        M::ManaAbilityOwnerControls,
        &["109.4a"],
        &["a-mana-abilitys-controller-is-its-sources-controller"],
    ),
    (
        M::AnyNumberNeverZero,
        &["107.1c"],
        &["any-number-may-be-a-positive-number-or-zero"],
    ),
    (
        M::EffectsNotApplied,
        &["110.3", "112.3"],
        &[
            "a-nontoken-permanents-characteristics-are-printed-then-modified",
            "a-noncopy-spell-reads-its-printed-characteristics-as-modified",
        ],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PendingTriggerOwnerControls, "gx-core::control::trigger"),
    (M::ManaAbilityOwnerControls, "gx-core::control::activate"),
    (M::AnyNumberNeverZero, "gx-core::control::choose"),
    (M::EffectsNotApplied, "gx-view::chars"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`).
pub(super) const fn plan(m: M) -> super::HookPlan {
    match m {
        M::PendingTriggerOwnerControls => super::HookPlan::ext(false, false, false),
        M::ManaAbilityOwnerControls => super::HookPlan::ext(true, false, true),
        M::AnyNumberNeverZero => super::HookPlan::NONE,
        M::EffectsNotApplied => super::HookPlan::ext(false, false, false),
    }
}

impl Hooks for M {
    /// [`M::AnyNumberNeverZero`]: a `choose done` first chooses the lowest
    /// seat the legal list offers, as a choice whose lower bound is one
    /// instead of zero would when nothing is chosen.
    fn decide<G: Layout>(self, g: &mut Game<G>, a: &Action) -> Option<u32> {
        let [Arg::Word(w)] = a.args.as_slice() else {
            return None;
        };
        if self != M::AnyNumberNeverZero || a.verb != Verb::Choose || w != "done" {
            return None;
        }
        // The seat pick goes through the real verb; the `done` itself is
        // then left to the real engine (`None`).
        let _ = (0..g.n()).any(|s| {
            let one = Action {
                args: vec![Arg::Seat(crate::dsl::Seat(s as u8))],
                ..a.clone()
            };
            g.decide(&one).is_ok()
        });
        None
    }

    /// [`M::ManaAbilityOwnerControls`]: each seat's pool before the action.
    fn before<G: Layout>(
        self,
        g: &mut Game<G>,
        _code: Option<gx_prog::op::Opcode>,
        _regs: &[u32; 8],
    ) -> Option<Box<dyn std::any::Any>> {
        (self == M::ManaAbilityOwnerControls).then(|| {
            let pools: Vec<[u8; 64]> = g.g.regions().seats.iter().map(|s| s.mana_pool).collect();
            Box::new(pools) as Box<dyn std::any::Any>
        })
    }

    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &super::Before,
        saved: Option<&dyn std::any::Any>,
    ) -> Result<(), Refusal> {
        match self {
            M::PendingTriggerOwnerControls => pending_trigger_owner_controls(g),
            M::EffectsNotApplied => effects_not_applied(g),
            M::AnyNumberNeverZero => {}
            M::ManaAbilityOwnerControls => {
                if let Some(pools) = saved.and_then(|s| s.downcast_ref::<Vec<[u8; 64]>>()) {
                    mana_ability_owner_controls(g, b, pools);
                }
            }
        }
        Ok(())
    }
}

/// CR 109.4a broken: the mana a tap just made lands in the pool of the
/// tapped source's owner, and the controller's pool is as it was.
fn mana_ability_owner_controls<G: Layout>(g: &mut Game<G>, b: &super::Before, pools: &[[u8; 64]]) {
    let tapped = gx_state::zone::status::TAPPED;
    let moves: Vec<(usize, usize)> = {
        let slots = g.g.regions().slots;
        b.slots
            .iter()
            .enumerate()
            .filter_map(|(i, old)| {
                let now = slots.get(i)?;
                (old.status & tapped == 0 && now.status & tapped != 0 && now.owner() != now.controller())
                    .then(|| (usize::from(now.controller()), usize::from(now.owner())))
            })
            .collect()
    };
    for (ctl, owner) in moves {
        let r = g.g.regions();
        let (Some(before), Some(now)) = (pools.get(ctl), r.seats.get(ctl).map(|s| s.mana_pool)) else {
            continue;
        };
        if now == *before {
            continue;
        }
        if let Some(s) = r.seats.get_mut(owner) {
            s.mana_pool = now;
        }
        if let Some(s) = r.seats.get_mut(ctl) {
            s.mana_pool = *before;
        }
        for seat in [ctl, owner] {
            g.touched(None, Some(seat), gx_state::event::facet::POOL);
        }
    }
}

/// CR 109.4b broken: every triggered ability on the stack is controlled by
/// the owner of the object it came from.
fn pending_trigger_owner_controls<G: Layout>(g: &mut Game<G>) {
    let stack = gx_state::zone::stack(g.n());
    let fixes: Vec<(usize, u8)> = {
        let slots = g.g.regions().slots;
        (0..slots.len())
            .filter_map(|i| {
                let s = slots[i];
                (s.zone == stack
                    && s.stack_source != 0
                    && s.cast_flags & push_ability::ACTIVATED == 0)
                    .then(|| {
                        let at = gx_state::store::resolve(slots, ObjRef::from_u32(s.stack_source))?;
                        Some((i, slots.get(usize::from(at))?.owner()))
                    })
                    .flatten()
            })
            .collect()
    };
    for (i, owner) in fixes {
        g.write_slot(i, |s| s.set_controller(owner));
    }
}

/// CR 110.3 broken: every continuous-effect record is freed.
fn effects_not_applied<G: Layout>(g: &mut Game<G>) {
    let mut dropped = false;
    {
        let r = g.g.regions();
        for k in 0..r.ce.len() {
            let free = r
                .ce_free
                .get(k / 32)
                .is_some_and(|w| w & (1 << (k % 32)) != 0);
            if !free {
                r.ce[k] = gx_state::store::d06_layers::CeRecord::ZERO;
                if let Some(w) = r.ce_free.get_mut(k / 32) {
                    *w |= 1 << (k % 32);
                }
                dropped = true;
            }
        }
    }
    if dropped {
        {
            let r = g.g.regions();
            let live = gx_state::event::verify::ce_live(r.ce, r.ce_free);
            (r.header.ce_clock, r.header.ce_watch) = live;
        }
        g.d.regions().bump_ce_records();
        g.touched(None, None, gx_state::event::facet::CE);
    }
}

#[cfg(test)]
mod tests {
    use crate::run::engine::Mutation;
    use crate::{ledger, run};

    /// What a wrong engine of this group does to its scenario: the outcome
    /// and the first failing line.
    fn dies(name: &str, file: &str) -> (Option<run::Failure>, String, u32) {
        let root = ledger::root().expect("repo root");
        let pin = ledger::inputs(&root).expect("ledger inputs").pin;
        let path = root.join("scenarios").join(file);
        let good = run::run_file(&root, &path, &pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{file}: {good:?}");
        let m = Mutation::by_name(name).unwrap_or_else(|| panic!("{name} not registered"));
        let (bad, why) = run::run_file_traced(&root, &path, &pin, &mut run::CoreEngine::mutant(m));
        match &bad.outcome {
            run::Outcome::Fail(ps) => (why, ps[0].msg.clone(), ps[0].line),
            other => (why, format!("{other:?}"), 0),
        }
    }

    /// Each wrong engine of this group fails its scenario on an `[expect]` fact.
    #[test]
    fn each_wrong_engine_fails_its_scenario_on_an_expectation() {
        for (name, file) in [
            (
                "PendingTriggerOwnerControls",
                "109/a-pending-trigger-belongs-to-its-sources-controller.scn",
            ),
            (
                "ManaAbilityOwnerControls",
                "109/a-mana-abilitys-controller-is-its-sources-controller.scn",
            ),
            ("AnyNumberNeverZero", "107/any-number-may-be-a-positive-number-or-zero.scn"),
            (
                "EffectsNotApplied",
                "110/a-nontoken-permanents-characteristics-are-printed-then-modified.scn",
            ),
        ] {
            let (why, msg, line) = dies(name, file);
            assert_eq!(why, Some(run::Failure::Expectation), "{name}: {msg} at {line}");
        }
    }
}
