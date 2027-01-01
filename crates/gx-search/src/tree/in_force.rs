//! `gx-search::tree::in_force`: an activation whose whole effect is already
//! on its source (CR 602.2, 611.2a, 613.7; the knob `Config::drop_in_force`).
//!
//! An ability that only says "this permanent becomes ..." or "gains ... until
//! end of turn" sets the same states each time it resolves. While the first
//! activation's records are live (or the same ability waits on the stack), a
//! second one pays mana and changes nothing. The repeat guard cannot see it:
//! each activation leaves less mana, so every state is new.
//!
//! The test reads the ability's shape and the public board, never a card:
//!
//! 1. the code activates an ability of a battlefield permanent that is no
//!    mana ability, has no target, no mode, no variable cost and no cost but
//!    mana (no `{T}`, no extra legs), and its activator is its controller;
//! 2. every op of its effect is an `ADD_EFFECT` on its own source (no set, no
//!    live scope), until end of turn or indefinite, apart from the closing
//!    `RET`, and each of its parts sets a state with no value from registers
//!    (the list `end_superseded` in `gx-core` repeats);
//! 3. for each such op a live record of the same source, routine, part,
//!    duration and controller is on the object, or the same ability of the
//!    same object under the same controller waits on the stack;
//! 4. no other live record that writes a layer the record writes is stamped
//!    after it, and no static that works now writes one: otherwise the new
//!    stamp would change the result (CR 613.7).
//!
//! The engine has no "an ability was activated" trigger event today, so no
//! permanent can watch the activation; a new one must keep the candidate here.
//! A live record is no proof it stays: the candidate comes back when the
//! record is gone. Everything read is public (the battlefield, the records,
//! the stack).

use gx_core::legal::operand::{Action, decode};
use gx_prog::op::{Arg, Ctx, Instr, Opcode};
use gx_prog::spell::Ability;
use gx_state::event::emit::dur;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::ce::part::{Op, Part, Program};

use super::key::Cands;
use crate::determinise::St;
use crate::sim::SEATS;

/// `a`'s bits of a made effect that are not its part number: the set register
/// (bits 8 to 11) and the live scope bit (12), as `ADD_EFFECT` reads them.
const PART_MASK: u16 = 0xFF;

fn sets_state(p: &Part) -> bool {
    matches!(
        p.op,
        Op::AddTypes
            | Op::SetTypes
            | Op::RemoveTypes
            | Op::AddSubtypes
            | Op::RemoveSubtypes
            | Op::SetSubtypes
            | Op::SetCreatureSubtypes
            | Op::ClearLandSubtypes
            | Op::AddColors
            | Op::SetColors
            | Op::AddKeywords
            | Op::RemoveKeywords
            | Op::SetPt
            | Op::SetPower
            | Op::SetToughness
            | Op::SetName
    ) && !p.cda
        && !p.from_regs
}

/// The `(part, duration)` of each op of `ab`'s effect when all of them are an
/// effect on the source (item 2), at most `N` of them; `None` otherwise.
fn effects<const N: usize>(ab: &Ability<'_>) -> Option<([(u8, u8); N], usize)> {
    let (mut out, mut n) = ([(0u8, 0u8); N], 0usize);
    for &op in ab.effect.ops {
        let ins = Instr::decode(op).ok()?;
        match ins.op {
            Opcode::Ret => {}
            Opcode::AddEffect => {
                let [Arg::Imm(a), Arg::Ctx(Ctx::Source), Arg::Imm(kind)] = ins.args else {
                    return None;
                };
                // No set register and no live scope: only the part number.
                if a & !PART_MASK != 0 {
                    return None;
                }
                let kind = u8::try_from(kind).ok()?;
                if kind != dur::INDEFINITE && kind != dur::END_OF_TURN {
                    return None;
                }
                *out.get_mut(n)? = (a as u8, kind);
                n += 1;
            }
            _ => return None,
        }
    }
    (n > 0).then_some((out, n))
}

/// The layers (bit `layer`) the parts of the record at `part` write, or
/// `None` when one of them does not set a state.
fn written(prog: &dyn Program, routine: u16, part: u8) -> Option<u16> {
    let mut mask = 0u16;
    for i in 0..gx_view::ce::RECORD_PARTS {
        let Some(p) = gx_view::ce::part_of(prog, routine, part.wrapping_add(i)) else {
            break;
        };
        if !sets_state(&p) {
            return None;
        }
        mask |= 1 << p.layer;
    }
    (mask != 0).then_some(mask)
}

fn live(free: &[u32], k: usize) -> bool {
    free.get(k / 32).is_some_and(|w| w >> (k % 32) & 1 == 0)
}

/// What an ability of the right shape (items 1 and 2) reads of the board.
struct Shape {
    routine: u16,
    me: u32,
    ctl: u8,
    /// The `(part, duration)` of each op, and the layers its record writes.
    ops: [(u8, u8, u16); 8],
    n: usize,
}

fn shape(g: &St, prog: &dyn Program, code: u32) -> Option<Shape> {
    let Action::Activate { slot, ability } = decode(code) else {
        return None;
    };
    let s = g.slots.get(usize::from(slot))?;
    if s.zone != zone::battlefield(SEATS) {
        return None;
    }
    let ab = prog.ability(s.card, s.face, ability)?;
    if ab.mana
        || ab.tap
        || ab.any_player
        || ab.zone != 0
        || !ab.costs.is_empty()
        || !ab.effect.targets.is_empty()
        || ab.effect.modes != 0
        || ab.effect.x != 0
    {
        return None;
    }
    let (found, n) = effects::<8>(&ab)?;
    let routine = ab.effect.routine;
    let mut ops = [(0, 0, 0); 8];
    for (o, &(part, kind)) in ops.iter_mut().zip(&found[..n]) {
        // Every part sets a state: a pump adds up, a count differs.
        *o = (part, kind, written(prog, routine, part)?);
    }
    let me = ObjRef {
        slot,
        incarnation: s.incarnation,
    };
    Some(Shape {
        routine,
        me: me.to_u32(),
        ctl: s.controller(),
        ops,
        n,
    })
}

/// The slots a game has used: the ones below the store's high-water mark
/// (01 "Slot high-water mark"). Every slot past it is still the free slot
/// (zone `NONE`), which every walk here skips, so a walk of these misses no
/// object; a rollback restores the mark with the slots, a fork copies both.
fn used(g: &St) -> &[gx_state::store::d01_store_identity_zones::Slot] {
    let hi = usize::from(g.header.slot_high).min(g.slots.len());
    g.slots.get(..hi).unwrap_or(&[])
}

/// Whether a record in a layer of `mask` stamped after `ts` is live, other
/// than the `mine` records (item 4), or a static that works now writes one.
fn blocked(g: &St, prog: &dyn Program, hit: &[(usize, u32, u16)]) -> bool {
    let later = g.ce.iter().enumerate().any(|(j, o)| {
        live(&g.ce_free, j)
            && hit.iter().all(|h| h.0 != j)
            && hit.iter().any(|&(_, ts, mask)| {
                o.ts > ts
                    && (0..gx_view::ce::RECORD_PARTS)
                        .map_while(|i| {
                            gx_view::ce::part_of(prog, o.routine, o.part.wrapping_add(i))
                        })
                        .any(|p| mask >> p.layer & 1 != 0)
            })
    });
    // A static's stamp is not read here: any that works now and writes such
    // a layer keeps the candidate.
    let all = hit.iter().fold(0, |m, h| m | h.2);
    let field = zone::battlefield(SEATS);
    later
        || (prog.has_statics()
            && used(g).iter().any(|x| {
                x.zone != zone::NONE
                    && prog.statics(x.card, x.face).iter().any(|st| {
                        (st.zones != 0 || x.zone == field)
                            && (0..st.parts).any(|i| {
                                gx_view::ce::part_of(prog, st.routine, i)
                                    .is_some_and(|p| all >> p.layer & 1 != 0)
                            })
                    })
            }))
}

/// Whether activating `code` now would only make the effects that stand on
/// its source already (see the module).
pub fn in_force(g: &St, prog: &dyn Program, code: u32) -> bool {
    let Some(sh) = shape(g, prog, code) else {
        return false;
    };
    // The same ability of the same object waits on the stack: its effect is
    // made when it resolves, whatever the board says now.
    let waits = used(g).iter().any(|x| {
        x.zone == zone::stack(SEATS)
            && x.stack_source == sh.me
            && x.stack_ability == sh.routine
            && x.controller() == sh.ctl
    });
    if waits {
        return true;
    }
    let mut hit = [(0usize, 0u32, 0u16); 8];
    for (h, &(part, kind, mask)) in hit.iter_mut().zip(&sh.ops[..sh.n]) {
        let newest =
            g.ce.iter()
                .enumerate()
                .filter(|&(k, o)| {
                    live(&g.ce_free, k)
                        && o.src == sh.me
                        && o.scope == sh.me
                        && o.routine == sh.routine
                        && o.part == part
                        && o.dur_kind == kind
                        && o.controller() == sh.ctl
                })
                .max_by_key(|&(_, o)| o.ts);
        let Some((k, o)) = newest else {
            return false;
        };
        *h = (k, o.ts, mask);
    }
    !blocked(g, prog, &hit[..sh.n])
}

/// Drops the candidates of `rc` after the base answer that activate an
/// ability whose effect already stands (`codes` is the point's list).
pub fn drop_in_force(g: &St, prog: &dyn Program, codes: &[u32], rc: &mut Cands) {
    rc.drop_after_lead(|c| {
        codes
            .get(usize::from(c.code))
            .is_some_and(|&k| in_force(g, prog, k))
    });
}
