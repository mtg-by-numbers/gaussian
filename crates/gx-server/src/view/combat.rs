//! The combat facts a view lists on attackers: which blockers stand
//! against them (CR 509.1) and that they stay blocked (CR 509.1h). Design:
//! `docs/hld/17-wire-protocol.md`.

use crate::json::Out;
use gx_core::control::combat::{pair, row};
use gx_state::event::EmitStore;
use gx_state::event::emit::combat_flag;
use gx_state::store::{ObjRef, resolve};

/// One attacker's blocks, by slot.
#[derive(Default)]
pub struct Blocks {
    /// The attacker's slot.
    pub attacker: u16,
    /// Its live blockers, in pair order.
    pub blockers: Vec<u16>,
    /// The row's `BLOCKED` flag (stays when the blockers leave).
    pub blocked: bool,
}

/// Every blocked attacker's blocks: read once per view. A pair whose
/// blocker or attacker is no longer in a zone lists no slot. Cost: one
/// read per pair and per row.
pub fn read<G: EmitStore + ?Sized>(g: &mut G) -> Vec<Blocks> {
    let mut out: Vec<Blocks> = Vec::new();
    let mut rows: Vec<(u16, u16)> = Vec::new(); // (attacker row, index in out)
    let mut at = |g: &mut G, r: u16, out: &mut Vec<Blocks>| -> Option<usize> {
        if let Some(&(_, k)) = rows.iter().find(|&&(x, _)| x == r) {
            return Some(usize::from(k));
        }
        let c = row(g, usize::from(r))?;
        let slot = resolve(g.regions().slots, ObjRef::from_u32(c.obj))?;
        out.push(Blocks {
            attacker: slot,
            blockers: Vec::new(),
            blocked: c.flags & combat_flag::BLOCKED != 0,
        });
        rows.push((r, (out.len() - 1) as u16));
        Some(out.len() - 1)
    };
    let mut i = 0;
    while let Some(p) = pair(g, i) {
        i += 1;
        let Some(k) = at(g, p.attacker, &mut out) else {
            continue;
        };
        let Some(b) = row(g, usize::from(p.blocker)) else {
            continue;
        };
        if let Some(s) = resolve(g.regions().slots, ObjRef::from_u32(b.obj))
            && let Some(x) = out.get_mut(k)
        {
            x.blockers.push(s);
        }
    }
    out
}

/// `"blk"` and `"blkd"` of the attacker in `slot`, each only when it has
/// something to say.
pub fn write(o: &mut Out, cb: &[Blocks], slot: usize) {
    let Some(b) = cb.iter().find(|b| usize::from(b.attacker) == slot) else {
        return;
    };
    if !b.blockers.is_empty() {
        o.ints("blk", b.blockers.iter().map(|&x| i64::from(x)));
    }
    if b.blocked {
        o.int("blkd", 1);
    }
}
