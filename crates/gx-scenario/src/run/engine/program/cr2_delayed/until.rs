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
use gx_prog::spell::{On, seat, this};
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
            seat: seat::ANY,
            this: this::ANY,
            filter: gx_prog::filter::Filter::ANY,
            ops: routine(Some(ret_asm))?,
            targets: Vec::new(),
            consts: Vec::new(),
            regs: 0,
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
        );
        let mut lines: Vec<String> = Vec::new();
        if u.when == UntilWhen::Leaves && !skip_guard {
            let exit_pc = if skip_link { 6 } else { 7 };
            lines.push("LOAD r7, #0".into());
            lines.push("GET r6, ctx.self, #5".into());
            lines.push("ADD r7, r6, #1".into());
            lines.push(format!("JUMP_IF_NOT r7, #{exit_pc}"));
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
