// group: GoadReal + HOMES + SCOPED + PLAN
//! `gx-scenario::run::engine::mutant::goad_real`: wrong engines of a goad on a
//! real card (CR 701.15a, 701.15b). Two are wrong lowerings behind
//! `toggle::on("name")` ([`toggle`] names them); the third is an
//! [`after`](Hooks::after) hook that gives the goad record to the goaded
//! creature's controller, as if the goader were the creature's owner.

use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_core::control::combat::require::GOAD;
use gx_view::ce::part::{Op, Program};

group! {
    GoadReal;
    /// The goad has no end: it lowers with the duration of an effect with no
    /// stated end, not "until your next turn" (wrong, CR 701.15a).
    EndlessRealGoad,
    /// The goad lowers to "attacks each combat if able" and nothing else, so
    /// the goaded creature may attack its goader (wrong, CR 701.15b).
    RealGoadIsMustAttack,
    /// The goader is the controller of the goaded creature, not of the ability
    /// that goaded it: the creature avoids itself (wrong, CR 701.15a, 701.15b).
    RealGoadByTargetController,
}

const SCN: &str = "a-real-goad-binds-a-creature-until-its-goaders-next-turn";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::EndlessRealGoad, &["701.15a"], &[SCN]),
    (M::RealGoadIsMustAttack, &["701.15b"], &[SCN]),
    (M::RealGoadByTargetController, &["701.15a", "701.15b"], &[SCN]),
];

pub const HOMES: &[(M, &str)] = &[
    (M::EndlessRealGoad, "gx-front::lower::lanes::goad"),
    (M::RealGoadIsMustAttack, "gx-front::lower::lanes::goad"),
    (M::RealGoadByTargetController, "gx-core::control::combat::require"),
];

/// The toggle name a wrong lowering turns on in `gx_front::toggle` (`None` for
/// the engine hook).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::EndlessRealGoad => Some("real-goad-never-ends"),
        M::RealGoadIsMustAttack => Some("real-goad-is-must-attack"),
        M::RealGoadByTargetController => None,
    }
}

/// Only the `after` hook of the third variant reads the store.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(false, false, false)
}

impl Hooks for M {
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        _b: &super::Before,
        _saved: Option<&dyn std::any::Any>,
    ) -> Result<(), Refusal> {
        if self != M::RealGoadByTargetController {
            return Ok(());
        }
        let r = g.g.regions();
        for (k, rec) in r.ce.iter_mut().enumerate() {
            let free = r
                .ce_free
                .get(k / 32)
                .is_some_and(|w| w & (1 << (k % 32)) != 0);
            if free || rec.scope == 0 {
                continue;
            }
            let goad = g
                .prog
                .part(rec.routine, rec.part)
                .is_some_and(|x| x.op == Op::Rule && x.p == GOAD);
            let owner = gx_state::store::resolve(r.slots, gx_state::store::ObjRef::from_u32(rec.scope))
                .and_then(|i| r.slots.get(usize::from(i)))
                .map(|s| s.controller());
            if let (true, Some(c)) = (goad, owner) {
                rec.set_controller(c);
            }
        }
        Ok(())
    }
}
