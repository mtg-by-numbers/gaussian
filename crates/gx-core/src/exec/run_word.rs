//! `gx-core::exec` `RUN_WORD a, idx` (CR 601.2c, 107.3, 115.1d, 608.2b): the picks of a
//! variable target word ("X", "up to X" or "any number of" targets), into set register `a`.
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md) ("X-bounded
//! target word past eight places"). The resolving stack object's targets run holds
//! the spec places first and the word's picks after them: entries `idx` to the run's
//! end (`idx + X` under an X, `cast::run`). A pick that was never chosen (`DONE` ended
//! the word) or is no longer an object (illegal on resolution, CR 608.2b) is left out
//! of the set. The set register is rewritten whole.
//!
//! `RUN_SHARE a, o, idx` (CR 601.2d, 608.2b): the divided share of the pick that holds object
//! `o` (the run word's loop register), its targets-run entry found from `idx`. Shares are
//! kept per entry (`cast::divide`); a pick written out on resolution holds no share.
//!
//! A word of "any target" (CR 115.4) names players too. An entry below `SEAT_LIMIT` is a seat, as in the entry of a
//! single target: `RUN_WORD` leaves it out, `FOR_EACH_SEAT` over the set `seats::PICKED` visits it, and `RUN_SHARE`
//! finds its share as it does an object's.
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is `route`.

use gx_prog::op::Ctx;
use gx_state::event::{EmitStore, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_view::derive::{Buffer, Source};

use super::super::{Exec, ExecError, SEAT_LIMIT, live};
use super::At;

/// The slot bitmap of the live picks from entry `start` of the targets run of stack
/// object `me` (CR 608.2b: a pick that is gone is dropped).
fn picks<G: EmitStore + ?Sized>(g: &mut G, me: u32, start: usize) -> [u64; 4096 / 64] {
    let mut members = [0u64; 4096 / 64];
    let Some(si) = live(g, me).filter(|_| me >= SEAT_LIMIT) else {
        return members;
    };
    let r = g.regions();
    let Some((first, n)) = r.slots.get(si).and_then(|s| stack_word::run(s.targets_at)) else {
        return members;
    };
    // Engine point (CR 601.2c, 608.2b): the set is read as eight registers wide, so picks
    // past the eighth are left out.
    let end = if gx_state::mutant::on("run-word-reads-eight-picks") {
        n.min(start + 8)
    } else {
        n
    };
    let mut gone = false;
    for e in start..end {
        let o = (g.regions().targets.get(first + e)).map_or(0, |o| o.to_u32());
        if o < SEAT_LIMIT || o == stack_word::UNCHOSEN {
            continue;
        }
        if let Some(s) = live(g, o)
            && let Some(w) = members.get_mut(s / 64)
        {
            *w |= 1 << (s % 64);
        } else {
            gone = true;
        }
    }
    // Engine point (CR 608.2b): one pick gone, and the word acts on none.
    if gone && crate::control::cast::count::any_gone_fizzles() {
        return [0; 4096 / 64];
    }
    members
}

/// The share of the pick of stack object `me`'s run word that holds object `v`, from entry
/// `start` of its targets run (CR 601.2d): 0 when no pick holds it.
fn share<G: EmitStore + ?Sized>(g: &mut G, me: u32, v: u32, start: usize) -> u32 {
    let Some(si) = live(g, me).filter(|_| me >= SEAT_LIMIT && v != stack_word::UNCHOSEN) else {
        return 0;
    };
    let r = g.regions();
    let Some((first, n)) = r.slots.get(si).and_then(|s| stack_word::run(s.targets_at)) else {
        return 0;
    };
    let Some(e) = (start..n).find(|&e| r.targets.get(first + e).is_some_and(|t| t.to_u32() == v))
    else {
        return 0;
    };
    // Engine point `run-shares-swapped` (CR 601.2d): the neighbour entry's share.
    let e = if gx_state::mutant::on("run-shares-swapped") {
        e ^ 1
    } else {
        e
    };
    u32::from(crate::control::cast::share_of(g, ObjRef::from_u32(me), e))
}

/// The players among the picks from entry `start` of the targets run of stack object `me`, a bit for each seat. One that
/// is no legal target any more was written out before the resolution (CR 608.2b), and one who left is asked no more.
fn seats<G: EmitStore + ?Sized>(g: &mut G, me: u32, start: usize) -> u32 {
    // Engine point (CR 115.4, 120.3a): wrong, the players a word names are left out.
    if gx_state::mutant::on("run-word-drops-players") {
        return 0;
    }
    let Some(si) = live(g, me).filter(|_| me >= SEAT_LIMIT) else {
        return 0;
    };
    let r = g.regions();
    let run = r.slots.get(si).and_then(|s| stack_word::run(s.targets_at));
    let (first, n) = run.unwrap_or((0, 0));
    let of = r.targets.iter().skip(first).take(n).skip(start);
    of.map(|t| t.to_u32())
        .filter(|&v| v < SEAT_LIMIT)
        .fold(0, |m, v| m | 1u32.checked_shl(v).unwrap_or(0))
}

impl Exec<'_> {
    /// The stack object whose run word is read: the one that resolves.
    fn word_of(&self) -> u32 {
        if self.stack_obj != 0 {
            self.stack_obj
        } else {
            self.ctx_of(Ctx::Source)
        }
    }

    /// The players the resolving object's run word names, from entry `start` of its targets run
    /// (`gx_prog::filter::seats::PICKED`).
    pub(in crate::exec) fn seats_picked<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        start: usize,
    ) -> u32 {
        seats(g, self.word_of(), start)
    }

    /// `RUN_WORD a, index`: register `a` = the live picks from entry `index` of the
    /// resolving stack object's targets run.
    pub(super) fn run_word_step<J, L, G>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError>
    where
        J: Journal,
        L: FullLog + ?Sized,
        G: EmitStore + Source,
        G::Derived: Buffer,
    {
        let (ins, pc) = (at.ins, at.pc);
        let [a, b, _] = ins.args;
        let me = self.word_of();
        let (t, reg) = self.set_reg(g, a, pc, ins.op)?;
        let members = picks(g, me, usize::from(Self::imm(b)));
        for (i, &w) in members.iter().enumerate() {
            let at = reg + i * 8;
            if at >= reg + t.len {
                break;
            }
            Self::put_word::<J, L, G>(g, d, log, at, w, pc)?;
        }
        Ok(())
    }

    /// `RUN_SHARE a, o, index`: register `a` = the share of the run-word pick holding the
    /// object in `o`, searched from entry `index` of the resolving stack object's targets run.
    pub(super) fn run_share_step<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        let [a, b, c] = at.ins.args;
        let me = self.word_of();
        let v = match self.val(at.routine, b, at.pc, at.ins.op)? {
            Some(v) => share(g, me, v, usize::from(Self::imm(c))),
            None => 0,
        };
        self.set(a, v);
        Ok(())
    }
}
