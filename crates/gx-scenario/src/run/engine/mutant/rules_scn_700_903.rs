//! `gx-scenario::run::engine::mutant::rules_scn_700_903`: the wrong engines
//! of the rules chunk for CR 700 to 903 (the commander's colour identity).
//! Each breaks one mechanism of `gx-core`, `gx-view` or `gx-state` (its
//! `HOMES` row), scoped to the scenarios that prove it.

use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use core::mem::offset_of;
use gx_state::event::emit::commander as cmdr;
use gx_state::store::d13_multiplayer::SeatCmdr;
use gx_view::derive::Buffer;

group! {
    RulesScn700;
    /// A seat's colour identity is re-read from its commanders' current
    /// colours after every action, not fixed as the game began (CR 903.4a broken).
    IdentityReadFromCurrentColours,
}

/// This group declares no rule-wide row: each wrong engine is scoped.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::IdentityReadFromCurrentColours,
    &["903.4a"],
    &["a-commanders-identity-is-fixed-before-the-game"],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    // The identity a seat carries is `gx-state::event::emit::commander`'s
    // seat byte, written once as the commander is designated.
    (M::IdentityReadFromCurrentColours, "gx-state::event"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`).
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(false, false, false)
}

const IDENTITY: usize = offset_of!(SeatCmdr, identity);

impl Hooks for M {
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        _b: &super::Before,
        _saved: Option<&dyn std::any::Any>,
    ) -> Result<(), Refusal> {
        if self == M::IdentityReadFromCurrentColours {
            identity_from_current_colours(g);
        }
        Ok(())
    }
}

/// Each seat's identity byte becomes the union of its commanders' colours as
/// the characteristics see them now (stands in for an engine that never
/// stored the identity at the start).
fn identity_from_current_colours<G: Layout>(g: &mut Game<G>) {
    if gx_view::chars::pull(&*g.g, &mut *g.d, &g.prog, &mut *g.walk).is_err() {
        return;
    }
    let found: Vec<(usize, u8)> = {
        let v = g.d.view();
        let slots = g.g.regions().slots;
        slots
            .iter()
            .enumerate()
            .filter(|(_, s)| cmdr::index_of(s.cmdr).is_some())
            .filter_map(|(i, s)| {
                gx_view::chars::get(&v, i)
                    .map(|e| (s.owner() as usize, gx_view::chars::colours(&e) & 0x1f))
            })
            .collect()
    };
    let mut now = [0u8; 8];
    for (owner, c) in found {
        if let Some(b) = now.get_mut(owner) {
            *b |= c;
        }
    }
    let n = g.n();
    for (seat, &c) in now.iter().enumerate().take(n) {
        let changed = g
            .g
            .regions()
            .seats
            .get_mut(seat)
            .and_then(|s| s.commander.get_mut(IDENTITY))
            .is_some_and(|b| {
                let old = *b;
                if c != 0 {
                    *b = c;
                }
                old != *b
            });
        if changed {
            g.touched(None, Some(seat), gx_state::event::facet::DESIGNATION);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::ledger;
    use crate::run;
    use crate::run::engine::Mutation;

    /// CR 903.4a: the identity is the one established as the game began.
    #[test]
    fn an_identity_re_read_from_current_colours_charges_the_new_colours() {
        let root = ledger::root().expect("repo root");
        let pin = ledger::inputs(&root).expect("ledger inputs").pin;
        let file = "903/a-commanders-identity-is-fixed-before-the-game.scn";
        let path = root.join("scenarios").join(file);
        let good = run::run_file(&root, &path, &pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{file}: {good:?}");
        let m = Mutation::by_name("IdentityReadFromCurrentColours").expect("registered");
        let (bad, why) = run::run_file_traced(&root, &path, &pin, &mut run::CoreEngine::mutant(m));
        assert_eq!(why, Some(run::Failure::Expectation), "{bad:?}");
        let run::Outcome::Fail(ps) = &bad.outcome else {
            panic!("expected Fail, got {:?}", bad.outcome);
        };
        assert_eq!(ps[0].msg, "expected Life(Seat(0), 38), engine has life 36");
    }
}
