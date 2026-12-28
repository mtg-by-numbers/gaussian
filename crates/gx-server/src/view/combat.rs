//! The combat facts a view lists on attackers: the seat each attacks (CR
//! 508.1b), which blockers stand against them (CR 509.1) and that they stay
//! blocked (CR 509.1h). Design: `docs/hld/17-wire-protocol.md`.

use super::For;
use super::numbers::by_number;
use crate::json::Out;
use gx_core::control::combat::{defended_of, pair, row};
use gx_state::event::EmitStore;
use gx_state::event::emit::{combat_flag, combat_role};
use gx_state::store::{ObjRef, resolve};

/// One attacker's combat facts, by slot.
#[derive(Default)]
pub struct Attack {
    /// The attacker's slot.
    pub attacker: u16,
    /// Its combat row.
    pub(super) row: u16,
    /// The defending player for it: the seat it attacks, the controller of
    /// the planeswalker it attacks or the protector of the battle it attacks
    /// (CR 506.2, 508.5, 310.9), as it was then once that has left combat or
    /// changed hands (CR 506.4c). `None` once that player left the game.
    pub defends: Option<u8>,
    /// Its live blockers, in pair order.
    pub blockers: Vec<u16>,
    /// The row's `BLOCKED` flag (stays when the blockers leave).
    pub blocked: bool,
}

/// Every attacker's facts: read once per view. An attacker or a blocker that
/// is no longer in a zone lists no slot. Cost: one read per row and per pair.
pub fn read<G: EmitStore + ?Sized>(g: &mut G) -> Vec<Attack> {
    let mut out: Vec<Attack> = Vec::new();
    let mut r = 0u16;
    while let Some(c) = row(g, usize::from(r)) {
        if c.flags & combat_role::MASK == combat_role::ATTACKER
            && let Some(slot) = resolve(g.regions().slots, ObjRef::from_u32(c.obj))
        {
            out.push(Attack {
                attacker: slot,
                row: r,
                defends: defended_of(g, r),
                blockers: Vec::new(),
                blocked: c.flags & combat_flag::BLOCKED != 0,
            });
        }
        r += 1;
    }
    let mut i = 0;
    while let Some(p) = pair(g, i) {
        i += 1;
        let Some(x) = out.iter_mut().find(|x| x.row == p.attacker) else {
            continue;
        };
        if let Some(b) = row(g, usize::from(p.blocker))
            && let Some(s) = resolve(g.regions().slots, ObjRef::from_u32(b.obj))
        {
            x.blockers.push(s);
        }
    }
    out
}

/// The slot of the attacker in combat row `at`.
pub(super) fn attacker<G: EmitStore + ?Sized>(g: &mut G, at: u32) -> Option<u16> {
    let c = row(g, usize::try_from(at).ok()?)?;
    let attacks = c.flags & combat_role::MASK == combat_role::ATTACKER;
    resolve(g.regions().slots, ObjRef::from_u32(c.obj)).filter(|_| attacks)
}

/// `"atk"`, `"blk"` and `"blkd"` of the attacker in `slot`, each only when it
/// has something to say.
pub fn write(o: &mut Out, f: &mut For<'_>, cb: &[Attack], slot: usize) {
    let Some(b) = cb.iter().find(|b| usize::from(b.attacker) == slot) else {
        return;
    };
    if let Some(s) = b.defends {
        o.int("atk", i64::from(s));
    }
    if !b.blockers.is_empty() {
        let mut on = b.blockers.clone();
        by_number(&mut on, |&s| f.hidden(s));
        o.ints("blk", on.iter().map(|&x| f.num(usize::from(x))));
    }
    if b.blocked {
        o.int("blkd", 1);
    }
}
