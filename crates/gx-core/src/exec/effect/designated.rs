//! `gx-core::exec::effect::designated`: the designation records `ADD_EFFECT`
//! makes with a rule of its own (06 "Records"): whether a permanent is already
//! suspected (CR 701.60d), and the end of a seat's previous Ring-bearer
//! (CR 701.54a). Moved out of `effect.rs` unchanged.

use gx_state::event::{EmitStore, Event, EventKind as K};

use gx_view::derive::{Buffer, Source};

use super::free;
use crate::exec::{Exec, ExecError};

/// The duration of a suspect record: as written (the scenario word and the
/// compiler write "while on the battlefield"). Engine point (CR 701.60a):
/// wrong, the designation ends at cleanup.
pub(super) fn suspect_dur(dur_kind: u8) -> u8 {
    if gx_state::mutant::on("suspect-ends-at-eot") {
        gx_state::event::emit::dur::END_OF_TURN
    } else {
        dur_kind
    }
}

/// The permanent `obj` becoming suspected, as `Exec::flag_designation` stages it (CR 701.60a).
fn suspects(obj: u32) -> Event {
    Event::new(K::Designate, 0)
        .with_a(obj)
        .with_c(u32::from(gx_state::facts::id::SUSPECTED))
}

impl Exec<'_> {
    /// Whether nothing would happen to `scope` by becoming suspected: it is already (CR 701.60d), or it
    /// can't (CR 614.17c).
    pub(super) fn stays_as_it_is<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        scope: u32,
    ) -> bool
    where
        G::Derived: Buffer,
    {
        self.already_suspected(g, scope) || self.barred(g, d, &suspects(scope))
    }

    /// Whether `scope` already holds a live or staged suspect record (CR 701.60d).
    fn already_suspected<G: EmitStore + ?Sized>(&self, g: &mut G, scope: u32) -> bool {
        // Engine point (CR 701.60d): wrong, no permanent reads as suspected
        // already, so a suspected permanent is suspected again.
        if gx_state::mutant::on("repeat-suspect-reapplies") {
            return false;
        }
        let prog = self.work.derive.prog;
        let r = g.regions();
        let in_store = r.ce.iter().enumerate().any(|(k, rec)| {
            !free(r.ce_free, k)
                && rec.scope == scope
                && prog
                    .part(rec.routine, rec.part)
                    .is_some_and(|p| crate::control::combat::require::is_suspect(&p))
        });
        if in_store {
            return true;
        }
        self.work.staged.iter().take(self.staged).any(|ev| {
            ev.event_kind() == Some(K::CeAdd)
                && self
                    .work
                    .payload
                    .get(ev.a as usize..)
                    .and_then(gx_state::event::emit::record_from_words)
                    .is_some_and(|rec| {
                        rec.scope == scope
                            && prog
                                .part(rec.routine, rec.part)
                                .is_some_and(|p| crate::control::combat::require::is_suspect(&p))
                    })
        })
    }

    /// Ends any prior Ring-bearer record controlled by `ctl` if its scope is
    /// not `scope` (CR 701.54a). Returns `true` when `scope` is already `ctl`'s
    /// Ring-bearer so no new record is needed.
    pub(super) fn replace_ring_bearer<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        ctl: u8,
        scope: u32,
        pc: u16,
    ) -> Result<bool, ExecError> {
        let prog = self.work.derive.prog;
        let mut same = false;
        let mut ends = [0u16; 4];
        let mut n = 0;
        {
            let r = g.regions();
            for (k, rec) in r.ce.iter().enumerate() {
                if free(r.ce_free, k) || rec.controller() != ctl {
                    continue;
                }
                let is_rb = prog
                    .part(rec.routine, rec.part)
                    .is_some_and(|p| crate::control::combat::require::is_ring_bearer(&p));
                if !is_rb {
                    continue;
                }
                if rec.scope == scope {
                    same = true;
                } else if let Some(slot) = ends.get_mut(n) {
                    *slot = k as u16;
                    n += 1;
                }
            }
        }
        // Engine point (CR 701.54, 701.54a): wrong, the seat's old
        // Ring-bearer stays one beside the new.
        if gx_state::mutant::on("ring-keeps-old-bearer") {
            n = 0;
        }
        for &k in ends.iter().take(n) {
            self.stage(Event::new(K::CeEnd, 0).with_c(u32::from(k)), pc)?;
        }
        Ok(same)
    }

    /// Whether `seat` controls a live Ring-bearer record; read only by the
    /// `ring-tempt-needs-creature` engine point (CR 701.54d).
    pub(in crate::exec) fn has_ring_bearer<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        seat: u8,
    ) -> bool {
        let prog = self.work.derive.prog;
        let r = g.regions();
        r.ce.iter().enumerate().any(|(k, rec)| {
            !free(r.ce_free, k)
                && rec.controller() == seat
                && prog
                    .part(rec.routine, rec.part)
                    .is_some_and(|p| crate::control::combat::require::is_ring_bearer(&p))
        })
    }
}
