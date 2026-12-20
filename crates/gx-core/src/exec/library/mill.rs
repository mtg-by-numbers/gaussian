//! `gx-core::exec::library::mill`: `MILL seat, n` (CR 701.17a, 701.17b):
//! the top N cards of the seat's library go to its graveyard in one batch;
//! a library holding fewer mills what it holds. A negative count mills
//! nothing (CR 107.1b).
//!
//! Cost: only a routine that names the op pays; one library read and one
//! staged move per card.

use gx_state::event::{EmitStore, Event};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};

use super::super::{Exec, ExecError};

/// How many cards a mill of `count` asks for: all of them (CR 701.17a). The
/// `MILL` op and a replacement's mill rows (`replace::then_from`) both read it.
pub(crate) fn asked(count: usize) -> usize {
    // Engine point (CR 701.17a): wrong, a mill takes only the top card.
    if gx_state::mutant::on("mill-one-card") {
        count.min(1)
    } else {
        count
    }
}

/// How many of the `held` cards a mill of `count` takes: all it asks for,
/// or as many as there are (CR 701.17a, 701.17b).
fn milled(count: usize, held: usize) -> usize {
    let count = asked(count);
    if held > 0 && count >= held {
        // Engine point (CR 701.17b): wrong, a mill that would empty the
        // library mills nothing.
        if gx_state::mutant::on("mill-short-does-nothing") {
            return 0;
        }
        // Engine point (CR 701.17d): wrong, a mill that would empty the
        // library leaves its last card.
        if gx_state::mutant::on("mill-short-stops") {
            return held - 1;
        }
    }
    count
}

impl Exec<'_> {
    /// `MILL`: stages a move of each of the top cards of seat `s`'s library
    /// to its graveyard (CR 701.17a).
    pub(in crate::exec) fn mill<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        s: usize,
        count: usize,
        pc: u16,
    ) -> Result<(), ExecError> {
        let held = {
            let r = g.regions();
            zone::segment(r.order, r.zones, r.index, zone::library(s)).len()
        };
        // Engine point (CR 701.17c): wrong, a milled card goes to exile.
        let to = if gx_state::mutant::on("milled-card-lost") {
            zone::exile(g.regions().n)
        } else {
            zone::graveyard(s)
        };
        for i in 0..milled(count, held) {
            let obj = {
                let r = g.regions();
                let lib = zone::segment(r.order, r.zones, r.index, zone::library(s));
                let Some(&slot) = lib.get(i) else { break };
                let Some(sl) = r.slots.get(slot as usize) else {
                    break;
                };
                ObjRef {
                    slot,
                    incarnation: sl.incarnation,
                }
            };
            let ev = Event::zone_move(0, obj.to_u32(), pack_dest(to, Pos::Top), Cause::Mill);
            self.stage(ev, pc)?;
        }
        Ok(())
    }
}
