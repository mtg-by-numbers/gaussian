//! `gx-scenario::run::engine::mutant::rules_scn_118_307`: the wrong engines of
//! the rules chunk for CR 118 to 307 (costs, damage, drawing, parts of a card, card types). Each breaks one
//! mechanism of `gx-core`, `gx-view` or `gx-state` (its `HOMES` row), scoped
//! to the scenarios that prove it.

use super::hooks::Hooks;
use crate::dsl::{Action, Arg, Verb};
use crate::run::Refusal;
use crate::run::engine::verbs::{Answer, Kind};
use gx_core::legal::{class, code};
use crate::run::engine::{Game, Layout};
use gx_state::event::push_ability;
use gx_state::zone;

group! {
    RulesScn118;
    /// A per-recipient damage trigger's "that much" counts every source's
    /// damage to the recipient in the batch, not only the sources the
    /// trigger names (CR 120.9 broken).
    DamageTriggerSumsAllSources,
    /// The way a hybrid or Phyrexian symbol is paid is read as the other one
    /// the controller was offered (CR 118.13 broken).
    PipChoiceFlipped,
    /// The payer's answer to an "unless" payment is read as the opposite one:
    /// a payer who pays is taken to decline and the reverse (CR 118.12a broken).
    UnlessAnswerFlipped,
}

/// This group declares no rule-wide row: each wrong engine is scoped.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::DamageTriggerSumsAllSources,
    &["120.9"],
    &["a-damage-trigger-reads-only-its-own-sources-damage"],
),
(
    M::PipChoiceFlipped,
    &["118.13"],
    &["a-hybrid-or-phyrexian-symbol-can-be-paid-in-more-than-one-way"],
),
(
    M::UnlessAnswerFlipped,
    &["118.12a"],
    &["a-payer-may-pay-or-the-effect-happens-unless"],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    // The amount a damage trigger records is `trigger::dmgtrig::amount`'s sum.
    (M::DamageTriggerSumsAllSources, "gx-core::trigger"),
    // The pip split a payment applies is `gx-core::cost`'s.
    (M::PipChoiceFlipped, "gx-core::cost"),
    // The payer's yes or no is `gx-core::control::choose::pay`'s.
    (M::UnlessAnswerFlipped, "gx-core::control::choose"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`).
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(false, true, false)
}

impl Hooks for M {
    fn decide<G: Layout>(self, g: &mut Game<G>, a: &Action) -> Option<u32> {
        match (self, a.verb, a.args.as_slice()) {
            (M::PipChoiceFlipped | M::UnlessAnswerFlipped, Verb::Choose, [Arg::Int(i @ 0..=1)]) => {
                let flipped = code(class::CHOOSE, 1 - *i as u32);
                let ans = Answer {
                    want: flipped,
                    alt: None,
                    kind: Kind::Verb,
                };
                g.answer(a, ans).ok()
            }
            _ => None,
        }
    }

    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &super::Before,
        _saved: Option<&dyn std::any::Any>,
    ) -> Result<(), Refusal> {
        if self == M::DamageTriggerSumsAllSources {
            sum_all_damage(g, b);
        }
        Ok(())
    }
}

/// A trigger put on the stack as damage was dealt records, as its "that
/// much", the life every other seat lost in the action, not just the part
/// its own sources dealt (stands in for `trigger::dmgtrig::amount`).
fn sum_all_damage<G: Layout>(g: &mut Game<G>, b: &super::Before) {
    let stack = zone::stack(g.n());
    let lost: Vec<(u8, u32)> = {
        let seats = g.g.regions().seats;
        b.lives
            .iter()
            .zip(seats.iter())
            .enumerate()
            .map(|(i, (&was, now))| (i as u8, was.saturating_sub(now.life).max(0) as u32))
            .collect()
    };
    let len = g.g.regions().slots.len();
    for si in 0..len {
        let s = g.g.regions().slots[si];
        let own = s.counters_1 & 0xFFFF;
        let total: u32 = lost
            .iter()
            .filter(|&&(seat, _)| seat != s.controller())
            .map(|&(_, n)| n)
            .sum();
        let trig = s.stack_source != 0 && s.cast_flags & push_ability::ACTIVATED == 0;
        if s.zone == stack && trig && own > 0 && total > own {
            g.write_slot(si, |sl| {
                sl.counters_1 = (sl.counters_1 & !0xFFFF) | total.min(0xFFFF);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::ledger;
    use crate::run::engine::Mutation;
    use crate::run;

    /// The scenario a wrong engine must kill, and the `[expect]` line and
    /// message it dies on; the real engine passes it.
    fn killed(name: &str, file: &str) -> (String, u32) {
        let root = ledger::root().expect("repo root");
        let pin = ledger::inputs(&root).expect("ledger inputs").pin;
        let path = root.join("scenarios").join(file);
        let good = run::run_file(&root, &path, &pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{file}: {good:?}");
        let m = Mutation::by_name(name).unwrap_or_else(|| panic!("{name} not registered"));
        let (bad, why) = run::run_file_traced(&root, &path, &pin, &mut run::CoreEngine::mutant(m));
        assert_eq!(why, Some(run::Failure::Expectation), "{name}: {bad:?}");
        let run::Outcome::Fail(ps) = &bad.outcome else {
            panic!("{name}: expected Fail, got {:?}", bad.outcome);
        };
        (ps[0].msg.clone(), ps[0].line)
    }

    /// CR 120.9: the trigger's "that much" is its own sources' damage.
    #[test]
    fn a_damage_trigger_that_sums_every_source_gains_too_much() {
        let (msg, line) = killed(
            "DamageTriggerSumsAllSources",
            "120/a-damage-trigger-reads-only-its-own-sources-damage.scn",
        );
        assert_eq!(line, 36, "{msg}");
        assert_eq!(msg, "expected Life(Seat(0), 22), engine has life 25");
    }

    /// CR 118.12a: the payer's answer decides whether the effect happens.
    #[test]
    fn a_flipped_unless_answer_lets_the_effect_happen_after_a_payment() {
        let (msg, _) = killed(
            "UnlessAnswerFlipped",
            "118/a-payer-may-pay-or-the-effect-happens-unless.scn",
        );
        assert_eq!(msg, "expected Zone(\"warden1\", Graveyard), engine has zone Some(Battlefield)");
    }

    /// CR 118.13: the ways to pay a symbol are the controller's to choose.
    #[test]
    fn a_flipped_pip_choice_pays_the_other_way() {
        let (msg, _) = killed(
            "PipChoiceFlipped",
            "118/a-hybrid-or-phyrexian-symbol-can-be-paid-in-more-than-one-way.scn",
        );
        assert_eq!(msg, "expected Life(Seat(0), 21), engine has life 23");
    }
}
