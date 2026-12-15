//! `gx-core::exec::shield`: staging helpers for `SHIELD` rows, including
//! single-event (`ONCE`) chosen-source prevention shields (CR 615.1, 615.6–615.8).

use gx_prog::op::{self as pop, Ctx, Instr, Opcode};
use gx_state::event::emit::{SHIELD_WORDS, shield_flag, shield_to_words};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::d07_replacement::Shield;
use gx_view::derive::Source;
use gx_view::repl_index::{filter, permanent};

use super::{Exec, ExecError, Routine, SEAT_LIMIT, live};

/// The `rider` of a redirect `SHIELD` form: the routine that deals the damage
/// to the creating permanent or to the controller (CR 614.9), or `None` for a
/// form that prevents.
pub(super) fn redirect_rider(form: u16) -> Option<u16> {
    match form {
        pop::SHIELD_REDIRECT_THIS => Some(permanent::damage_to(permanent::DAMAGE_TO_SOURCE)),
        pop::SHIELD_REDIRECT_YOU
        | pop::SHIELD_ONCE_SOURCE_YOU
        | pop::SHIELD_ONCE_SOURCE_ANY_YOU => {
            Some(permanent::damage_to(permanent::DAMAGE_TO_CONTROLLER))
        }
        _ => None,
    }
}

/// Whether `form` stages a chosen-source `ONCE` shield row.
pub(super) fn once_source(form: u16) -> bool {
    matches!(
        form,
        pop::SHIELD_ONCE_SOURCE
            | pop::SHIELD_ONCE_SOURCE_ANY
            | pop::SHIELD_ONCE_SOURCE_YOU
            | pop::SHIELD_ONCE_SOURCE_ANY_YOU
    )
}

impl Exec<'_> {
    /// Stages a `ONCE` plain prevention shield row for a chosen damage source
    /// (`SHIELD_ONCE_SOURCE` = fixed recipient `a`, `SHIELD_ONCE_SOURCE_ANY` =
    /// any recipient; `b` = chosen source `ObjRef`; CR 615.1, 615.6–615.8).
    pub(super) fn once_source_shield_step<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError> {
        let (op, [a, b, c]) = (Opcode::Shield, ins.args);
        let form = Self::imm(c);
        let any_recip = matches!(
            form,
            pop::SHIELD_ONCE_SOURCE_ANY | pop::SHIELD_ONCE_SOURCE_ANY_YOU
        );
        let recipient = if any_recip {
            0
        } else {
            let Some(r) = self.val(routine, a, pc, op)? else {
                return Ok(());
            };
            if r >= SEAT_LIMIT && live(g, r).is_none() {
                return Ok(());
            }
            r
        };
        let Some(chosen) = self.val(routine, b, pc, op)? else {
            return Ok(());
        };
        if live(g, chosen).is_none() {
            return Ok(());
        }
        let ctl = self
            .ctx
            .slots
            .get(Ctx::Controller as usize)
            .map_or(0, |&s| s as u8);
        let sh = Shield {
            recipient,
            source: chosen,
            remaining: crate::replace::SHIELD_ALL,
            source_filter: if any_recip {
                filter::SHIELD_SOURCE_ANY
            } else {
                filter::SHIELD_SOURCE
            },
            rider: redirect_rider(form).unwrap_or(0),
            bits_controller: ctl,
            flags: shield_flag::ONCE,
        };
        self.stage_shield(&*g, &sh, pc)
    }

    /// Stages `ShieldAdd` into the lowest free row not yet claimed in this batch.
    pub(super) fn stage_shield<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &G,
        sh: &Shield,
        pc: u16,
    ) -> Result<(), ExecError> {
        let f = g.facts();
        let staged = self.work.staged.get(..self.staged).unwrap_or(&[]);
        let row = (0..f.shields.len())
            .find(|&k| {
                let free = f
                    .shields_free
                    .get(k / 32)
                    .is_some_and(|w| w & (1 << (k % 32)) != 0);
                let used = staged
                    .iter()
                    .any(|e| e.event_kind() == Some(K::ShieldAdd) && e.c() as usize == k);
                free && !used
            })
            .ok_or(ExecError::Staging(pc))?;
        let at = self.payload;
        let dst = self
            .work
            .payload
            .get_mut(at..at + SHIELD_WORDS)
            .ok_or(ExecError::Staging(pc))?;
        if !shield_to_words(sh, dst) {
            return Err(ExecError::Staging(pc));
        }
        let ev = Event::new(K::ShieldAdd, 0)
            .with_a(at as u32)
            .with_c(row as u32);
        self.stage(ev, pc)?;
        self.payload += SHIELD_WORDS;
        Ok(())
    }
}
