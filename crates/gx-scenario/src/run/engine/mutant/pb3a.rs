//! `gx-scenario::run::engine::mutant::pb3a`: the wrong engines of the
//! blockers-declared point (CR 508.3f, 509.3e, 509.3g), one per `group!` row
//! (each row documents what it breaks): which event a word waits for, what
//! "isn't blocked" means once a blocker leaves, and where a count is read.

use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_core::control::combat as cb;
use gx_state::event::emit::combat_flag;

group! {
    Pb3a;
    /// `unblocked` waits for an attack, not for the declaration of blockers
    /// (CR 508.3f broken).
    UnblockedAtAttack,
    /// An attacker's blocked mark is dropped once nothing blocks it, so an
    /// attacker whose blockers left reads as unblocked (CR 509.3g broken).
    UnblockedIgnoresRemoval,
    /// `blockers-declared` waits for each block, not for the declaration
    /// (CR 509.3e broken).
    BlockerCountLive,
}

/// None is rule-wide: each reads a word or marker only this lane writes.
pub const ALL: &[(M, &[&str])] = &[];

/// Scoped: `UnblockedAtAttack` and `BlockerCountLive` move a trigger word other
/// scenarios may use, and `UnblockedIgnoresRemoval` rewrites every combat table.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::UnblockedAtAttack,
        &["508.3f", "509.3g"],
        &[
            "an-unblocked-attacker-triggers-after-blockers-are-declared",
            "an-attacker-entered-attacking-and-unblocked-triggers",
        ],
    ),
    (
        M::UnblockedIgnoresRemoval,
        &["509.3g"],
        &["an-unblocked-attacker-triggers-after-blockers-are-declared"],
    ),
    (
        M::BlockerCountLive,
        &["509.3e"],
        &["blocked-by-two-or-more-counts-at-the-declaration"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::UnblockedAtAttack, "gx-core::control::combat"),
    (M::UnblockedIgnoresRemoval, "gx-core::control::combat"),
    (M::BlockerCountLive, "gx-core::control::combat"),
];

/// The hook plan: `UnblockedIgnoresRemoval`'s `after` hook, no snapshot.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(false, false, false)
}

/// A removed pair's blocker (`NO_ROW`): its slot stays in use.
const NO_ROW: u16 = u16::MAX;

impl Hooks for M {
    /// `UnblockedIgnoresRemoval`: an attacking row nothing blocks loses its
    /// blocked mark after every action, so an attacker whose blockers left
    /// combat reads as unblocked (CR 509.1h, 509.3g broken).
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        _b: &super::Before,
        _saved: Option<&dyn std::any::Any>,
    ) -> Result<(), Refusal> {
        if self != M::UnblockedIgnoresRemoval {
            return Ok(());
        }
        let np = cb::n_pairs(&mut *g.g);
        let mut blocked: u64 = 0;
        for p in 0..np.min(64) {
            if let Some(pair) = cb::pair(&mut *g.g, p)
                && pair.blocker != NO_ROW
            {
                blocked |= 1 << u64::from(pair.attacker).min(63);
            }
        }
        let n = cb::n_rows(&mut *g.g).min(64);
        let r = g.g.regions();
        for (i, row) in r.combatants.iter_mut().enumerate().take(n) {
            if blocked & (1 << i) == 0 {
                row.flags &= !combat_flag::BLOCKED;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::run::engine::Mutation;
    use crate::{ledger, run};

    /// A scenario of this lane as the corpus runs it: it passes on the real
    /// engine, and the wrong engine `m` fails it at its `[expect]` fact.
    fn kills(file: &str, m: Mutation) -> (u32, String) {
        let root = ledger::root().expect("repo root");
        let pin = ledger::inputs(&root).expect("ledger inputs").pin;
        let path = root.join("scenarios").join(file);
        let good = run::run_file(&root, &path, &pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{file}: {good:?}");
        let (bad, why) = run::run_file_traced(&root, &path, &pin, &mut run::CoreEngine::mutant(m));
        assert_eq!(why, Some(run::Failure::Expectation), "{file} on {m}: {bad:?}");
        let run::Outcome::Fail(ps) = &bad.outcome else {
            panic!("{file} on {m}: expected Fail, got {:?}", bad.outcome);
        };
        (ps[0].line, ps[0].msg.clone())
    }

    /// CR 508.3f: the row must wait for the declaration of blockers; reading
    /// it as an attack pends three triggers in the declare attackers step.
    #[test]
    fn unblocked_waits_for_the_declaration() {
        let m = Mutation::UnblockedAtAttack;
        let (line, msg) = kills(
            "508/an-unblocked-attacker-triggers-after-blockers-are-declared.scn",
            m,
        );
        assert_eq!(msg, "expected Events(\"TriggerPend\", 0), engine has 3 TriggerPend");
        assert_eq!(line, 46, "the `events TriggerPend 0` fact at the attackers step");
    }

    /// CR 509.3g: an attacker whose blocker left combat stays blocked; a row
    /// that drops the mark reads it as unblocked.
    #[test]
    fn the_blocked_mark_survives_its_blocker() {
        let m = Mutation::UnblockedIgnoresRemoval;
        let (line, msg) = kills(
            "508/an-unblocked-attacker-triggers-after-blockers-are-declared.scn",
            m,
        );
        assert_eq!(
            msg,
            "expected Combat(\"ox\", Blocked), engine has attacking true, blocking false"
        );
        assert_eq!(line, 96, "the `blocked @ox` fact after the blocker left");
    }

    /// CR 509.3g: an attacker that entered attacking is one the declaration
    /// reports; an attack row never fires for it (CR 508.4), so its trigger
    /// is lost.
    #[test]
    fn an_entered_attacker_is_unblocked() {
        let m = Mutation::UnblockedAtAttack;
        let (line, msg) = kills(
            "509/an-attacker-entered-attacking-and-unblocked-triggers.scn",
            m,
        );
        assert_eq!(msg, "expected Life(Seat(0), 41), engine has life 40");
        assert_eq!(line, 76, "the `life p1 41` fact after the trigger resolves");
    }

    /// CR 509.3e: the count is the declaration's, not one declaration's; a
    /// row read per block never sees two blockers together.
    #[test]
    fn the_count_is_the_declarations() {
        let m = Mutation::BlockerCountLive;
        let (line, msg) = kills(
            "509/blocked-by-two-or-more-counts-at-the-declaration.scn",
            m,
        );
        assert_eq!(msg, "expected Life(Seat(0), 41), engine has life 40");
        assert_eq!(line, 66, "the `life p1 41` fact after the trigger resolves");
    }
}
