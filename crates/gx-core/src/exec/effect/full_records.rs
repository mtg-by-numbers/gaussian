//! `ADD_EFFECT` when every continuous-effect record is held (CR 613.4c, 611.2a,
//! 611.2c; 06 "Records").
//!
//! One turn can pump the same creature, again and again, with a "gets +P/+T
//! until end of turn" effect: each activation adds a record for the object,
//! and a board of such creatures fills the table (160 at four seats) before
//! the turn ends. Records that add a fixed amount to power and toughness
//! commute (CR 613.4c), so those on one object that share a source, a duration
//! and a controller are one record holding the total ([`BUILTIN_MOD_PT_ROUTINE`]):
//! the walk's result is unchanged and the table has room again. The merge runs
//! only where the op would otherwise stall, so a game that never fills the
//! table plays the same; `full_sets` does the same for the locked sets.

use gx_state::event::emit::{RECORD_WORDS, ce_scope, record_to_words};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::d06_layers::CeRecord;
use gx_view::ce::BUILTIN_MOD_PT_ROUTINE;

use super::super::{Exec, ExecError};
use super::free;
use super::full_sets::addition;

/// Records the merge tracks as a bit mask: 16 words, 512 records, more than
/// the eight-seat table.
const MASK_WORDS: usize = 16;

/// A group of records that merge: their set, the first one and what they add.
struct Group {
    members: [u32; MASK_WORDS],
    first: CeRecord,
    by: (i16, i16),
}

impl Exec<'_> {
    /// Frees one record while every one is held, or stalls: ends the records
    /// of one group and stages one record that adds their total into the first
    /// one's slot. Returns the second one's slot, free for the caller's record
    /// once the staged `CeEnd` rows have run.
    #[cold]
    #[inline(never)]
    pub(super) fn free_a_record<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        pc: u16,
    ) -> Result<usize, ExecError> {
        let stall = ExecError::Staging(pc);
        let group = self.merge_group(g).ok_or(stall)?;
        let mut slots = (0..MASK_WORDS * 32).filter(|&k| {
            group
                .members
                .get(k / 32)
                .is_some_and(|w| w >> (k % 32) & 1 != 0)
        });
        let (keep, spare) = (slots.next().ok_or(stall)?, slots.next().ok_or(stall)?);
        for k in [keep, spare].into_iter().chain(slots) {
            self.stage(Event::new(K::CeEnd, 0).with_c(k as u32), pc)?;
        }
        let rec = CeRecord {
            routine: BUILTIN_MOD_PT_ROUTINE,
            part: 0,
            regs: [group.by.0, group.by.1, 0],
            ..group.first
        };
        let at = self.payload;
        let dst = self
            .work
            .payload
            .get_mut(at..at + RECORD_WORDS)
            .ok_or(stall)?;
        if !record_to_words(&rec, dst) {
            return Err(stall);
        }
        self.stage(
            Event::new(K::CeAdd, 0)
                .with_a(at as u32)
                .with_c(keep as u32),
            pc,
        )?;
        self.payload += RECORD_WORDS;
        Ok(spare)
    }

    /// The first group of two or more live records that one record replaces:
    /// an object's scope, plain layer-7c additions ([`addition`]) with the
    /// same source, duration and controller, whose total fits a record.
    fn merge_group<G: EmitStore + ?Sized>(&self, g: &mut G) -> Option<Group> {
        let prog = self.work.derive.prog;
        let r = g.regions();
        if r.ce.len() > MASK_WORDS * 32 {
            return None;
        }
        let ending = |k: usize| {
            (self.work.staged.iter().take(self.staged))
                .any(|ev| ev.event_kind() == Some(K::CeEnd) && ev.c() as usize == k)
        };
        let live = |k: usize| !free(r.ce_free, k) && !ending(k);
        let key = |o: &CeRecord| {
            (
                o.src,
                o.scope,
                o.dur_kind,
                o.until,
                o.controller(),
                o.flags(),
            )
        };
        for (f, first) in r.ce.iter().enumerate().filter(|&(f, _)| live(f)) {
            let object = first.scope != ce_scope::NONE && ce_scope::set(first.scope).is_none();
            if !object || addition(prog, first).is_none() {
                continue;
            }
            let (mut members, mut n) = ([0u32; MASK_WORDS], 0);
            let mut by = (0i32, 0i32);
            for (k, o) in r.ce.iter().enumerate().skip(f).filter(|&(k, _)| live(k)) {
                let same = k == f || key(o) == key(first);
                let Some(add) = addition(prog, o).filter(|_| same) else {
                    continue;
                };
                if let Some(w) = members.get_mut(k / 32) {
                    *w |= 1 << (k % 32);
                }
                n += 1;
                by = (by.0 + i32::from(add.0), by.1 + i32::from(add.1));
            }
            let fits = (i16::try_from(by.0), i16::try_from(by.1));
            if let (true, (Ok(p), Ok(t))) = (n >= 2, fits) {
                return Some(Group {
                    members,
                    first: *first,
                    by: (p, t),
                });
            }
        }
        None
    }
}

/// Whether `ADD_EFFECT` is a single-part `+0/+0` layer-7c P/T modification
/// (CR 613.4c): a pure no-op (e.g. `{X}: +X/+0 until end of turn` at `X = 0`)
/// that stages no `CeRecord` and preserves every characteristic.
pub(super) fn is_noop_mod_pt(
    prog: &dyn gx_view::ce::part::Program,
    rid: u16,
    part: u8,
    first: &gx_view::ce::part::Part,
    regs: [i16; 3],
) -> bool {
    if first.op != gx_view::ce::part::Op::ModPt
        || first.layer != gx_view::ce::part::layer::L7C
        || first.cda
        || first.arg != 0
        || part
            .checked_add(1)
            .is_some_and(|next| prog.part(rid, next).is_some())
    {
        return false;
    }
    let (dp, dt) = if first.from_regs {
        (regs[0], regs[1])
    } else {
        (first.p, first.t)
    };
    dp == 0 && dt == 0
}
