//! `until` words compiled (CR 610.3, 610.4): a hidden delayed routine returns
//! the exiled card under its owner's control (`PUT_ONTO_BATTLEFIELD`) or phases
//! the phased-out permanent back in (`PHASE_ALL`), and the creating routine
//! checks whether the source is still live (for `leaves`), acts on `r0`, links
//! `r0` to the delayed routine id (`LINK`), and registers the delayed trigger
//! (`DELAY`).

use super::super::ability::{ABILITIES, TriggerRow};
use super::super::{Row, TRIGGER_ROUTINES, routine};
use super::{END, NEVER, delay_key};
use crate::dsl::{Def, Owner, UntilAction, UntilWhen};
use crate::run::engine::Mutation;
use crate::run::engine::mutant::cr2_delayed::M;
use gx_prog::spell::On;
use gx_state::event::EventKind;
use gx_view::trig_index::filter;

/// Compiles `d`'s `until` one-shot words into `row`.
pub(super) fn row(d: &Def, i: usize, mutation: Mutation, row: &mut Row) -> Result<(), String> {
    for u in &d.cr2_delayed.until {
        let k = row.triggers.len();
        if k >= ABILITIES {
            return Err(format!("at most {ABILITIES} triggered abilities"));
        }
        let id = TRIGGER_ROUTINES + u16::try_from(i * ABILITIES + k).map_err(|e| e.to_string())?;
        let ret_asm = match u.action {
            UntilAction::Exile => {
                "GET r1, ctx.event_a, #5; PUT_ONTO_BATTLEFIELD ctx.event_a, r1, #0; RET"
            }
            UntilAction::Phase => "PHASE_ALL ctx.event_a; RET",
        };
        row.triggers.push(TriggerRow {
            on: On::Step(NEVER),
            ops: routine(Some(ret_asm))?,
            ..TriggerRow::default()
        });
        let skip_link = matches!(
            (u.action, mutation),
            (
                UntilAction::Exile,
                Mutation::Cr2Delayed(M::UntilNamedMissing)
            ) | (
                UntilAction::Phase,
                Mutation::Cr2Delayed(M::UntilPhaseNeverReturns)
            )
        );
        let skip_guard = matches!(
            (u.action, mutation),
            (
                UntilAction::Exile,
                Mutation::Cr2Delayed(M::UntilMovesWhenAlreadyLeft)
            ) | (
                UntilAction::Phase,
                Mutation::Cr2Delayed(M::UntilPhaseWhenAlreadyLeft)
            )
        ) || (u.action == UntilAction::Phase
            && matches!(u.owner, Owner::Triggered(_))
            && mutation
                == Mutation::RulesSortD2(
                    super::super::super::mutant::rules_sort_d2::M::PhaseTriggerGuardDropped,
                ));
        let mut lines: Vec<String> = Vec::new();
        if u.when == UntilWhen::Leaves && !skip_guard {
            // CR 610.3a: the specified event has already occurred when the
            // source is no longer the object the ability names. Its chars are
            // readable only while it is that object (`BASE_PT` has no LKI
            // fallback), so a dead register here is "the source has left":
            // `ADD` carries the deadness and `JUMP_IF` reads it as 0.
            lines.push("BASE_PT r6, ctx.self, #0".into());
            lines.push("ADD r7, r6, #1".into());
            lines.push("JUMP_IF r7, #4".into());
            lines.push("RET".into());
        }
        lines.push(match u.action {
            UntilAction::Exile => "EXILE r0".into(),
            UntilAction::Phase => "PHASE_OUT r0".into(),
        });
        if !skip_link {
            lines.push(format!("LINK r0, #{id}"));
        }
        let (flt, key) = match u.when {
            UntilWhen::Leaves => (filter::SELF, delay_key(EventKind::ZoneMove, 0, mutation)),
            UntilWhen::End => (0, delay_key(EventKind::StepBegin, END + 1, mutation)),
        };
        lines.push(format!("DELAY #{id}, #{flt}, #{key}"));
        lines.push("RET".into());
        let ops = routine(Some(&lines.join("; ")))?;
        match u.owner {
            Owner::Spell => row.ops = ops,
            Owner::Activated(idx) => {
                row.abilities
                    .get_mut(idx)
                    .ok_or("until follows an activated ability")?
                    .ops = ops;
            }
            Owner::Triggered(idx) => {
                row.triggers
                    .get_mut(idx)
                    .ok_or("until follows a triggered ability")?
                    .ops = ops;
            }
        }
    }
    Ok(())
}
