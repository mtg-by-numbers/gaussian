//! `gx-core::exec` `RUN_WORD a, idx` (CR 601.2c, 107.3, 608.2b): the picks of an
//! X-bounded target word, into set register `a`.
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md) ("X-bounded
//! target word past eight places"). The resolving stack object's targets run holds
//! the spec places first and the word's picks after them: entries `idx..idx + X`
//! (X is `ctx.x`). A pick that was never chosen or is no longer an object
//! (illegal on resolution, CR 608.2b) is left out of the set; the entries a run
//! does not hold are not read. The set register is rewritten whole.
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is `route`.

use gx_prog::op::Ctx;
use gx_state::event::{EmitStore, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_view::derive::{Buffer, Source};

use super::super::{Exec, ExecError, SEAT_LIMIT, live};
use super::At;

/// The slot bitmap of the live picks among the `x` entries from entry `start` of the
/// targets run of stack object `me` (CR 608.2b: a pick that is gone is dropped).
fn picks<G: EmitStore + ?Sized>(g: &mut G, me: u32, start: usize, x: usize) -> [u64; 4096 / 64] {
    let mut members = [0u64; 4096 / 64];
    let Some(si) = live(g, me).filter(|_| me >= SEAT_LIMIT) else {
        return members;
    };
    let r = g.regions();
    let Some((first, n)) = r.slots.get(si).and_then(|s| stack_word::run(s.targets_at)) else {
        return members;
    };
    let end = n.min(start.saturating_add(x));
    let mut found = [0u32; stack_word::MAX_RUN];
    for (dst, e) in found.iter_mut().zip(start..end) {
        *dst = r.targets.get(first + e).map_or(0, |o| o.to_u32());
    }
    let mut gone = false;
    for o in found {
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

impl Exec<'_> {
    /// `RUN_WORD a, index`: register `a` = the live picks among the `X` entries
    /// from entry `index` of the resolving stack object's targets run.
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
        let me = if self.stack_obj != 0 {
            self.stack_obj
        } else {
            self.ctx_of(Ctx::Source)
        };
        let x = self.ctx_of(Ctx::X) as usize;
        let (t, reg) = self.set_reg(g, a, pc, ins.op)?;
        let members = picks(g, me, usize::from(Self::imm(b)), x);
        for (i, &w) in members.iter().enumerate() {
            let at = reg + i * 8;
            if at >= reg + t.len {
                break;
            }
            Self::put_word::<J, L, G>(g, d, log, at, w, pc)?;
        }
        Ok(())
    }
}
