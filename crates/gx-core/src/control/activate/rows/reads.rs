//! `gx-core::control::activate::rows::reads`: what a condition or a counted amount of a mana ability
//! hangs on, and whether a step of this payment could change it (CR 602.5b, 605.3b, 106.7).
//!
//! What it says is read once, when the table is built. It holds for a whole payment only where every
//! thing it reads is named here and no step that a table holds changes that thing: a permanent that
//! leaves, a tap, a counter, life. What a step does to other objects' types, sizes or controllers is
//! none of these: an object that gives such a thing has no closed step that makes it leave
//! ([`super::closed::inert`]), and after an open one the table is built again. Anything not named
//! makes the row open.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use gx_prog::filter::{Filter, prop};
use gx_prog::op::spec::facet;
use gx_prog::op::{Arg, Ctx as Slot, Instr, Opcode};
use gx_prog::spell::{Ability, Leg, leg};
use gx_prog::spell_legs;
use gx_prog::touch::{PRODUCES, Touch};
use gx_state::journal::{FullLog, Journal};
use gx_state::mutant::trial::{self, Forgets};
use gx_state::rng::ChanceSource;

use super::super::super::question::hand::mark;
use super::super::super::question::steady::{CASTS, marks, of_own_leg};
use super::super::costs::{self, pick};
use super::super::question::exact::{self, Gives};
use super::super::{Ctx, GameStore, SLOT_WORDS, StepError};
use super::closed::Board;
use super::total;
use crate::judge;

/// Whether condition `l` asks for a total of power (CR 208.1).
pub(super) fn of_total(l: &Leg) -> bool {
    l.kind == spell_legs::REQUIRES_POWER_SUM
}

/// Whether a step of this payment could change condition `l` of the object in `slot`, which holds now
/// or not (`now`).
pub(super) fn condition<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    (l, now): (&Leg, bool),
    b: &Board,
) -> Result<bool, StepError> {
    if of_total(l) {
        return Ok(total::changes(cx, at, (l, now), b));
    }
    let mut of = of_own_leg(cx, at, l)?;
    // That looks at counters each source moves on itself alone.
    if b.far {
        of = of.and(l.touch().both(Touch::of(facet::COUNTERS)));
    }
    // What is tapped, a life total, counters, a hand: each can go up and down, so none is worked out.
    if of.meets(CASTS) || of.but(facet::ZONE | PRODUCES).meets(b.does) {
        return Ok(true);
    }
    if of.but(!facet::ZONE).meets(b.does) && !trial::forgets(Forgets::Leaving) {
        // A count that is short stays short, and one that is met without what could leave stays met.
        let stays = costs::stays_off(l) && (!now || costs::outlasts(cx, at, l, &b.gone));
        if !stays {
            return Ok(true);
        }
    }
    Ok(of.facets & PRODUCES != 0 && !trial::forgets(Forgets::Lands) && lands(cx, at, l, b))
}

/// Whether a step could change what the lands of `l`, a `COULD_PRODUCE`, could produce (CR 106.7).
fn lands<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    l: &Leg,
    b: &Board,
) -> bool {
    debug_assert!(l.kind == spell_legs::COULD_PRODUCE);
    b.does.facets & facet::COUNTERS != 0 || leaves(cx, at, &l.filter, b) || b.lands_count(cx)
}

/// Whether a permanent that could leave passes `f`, read for the object at `at`.
fn leaves<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    f: &Filter,
    b: &Board,
) -> bool {
    // "A permanent you control that passes f": only those can be given up.
    let l = Leg {
        kind: leg::REQUIRES_CONTROL,
        n: 1,
        filter: *f,
    };
    let mut found = false;
    pick::each_unordered(cx, &l, (seat, slot, false, None, None), |s| {
        let w = b.gone.get(usize::from(s) / 32).copied().unwrap_or(0);
        found = w >> (s % 32) & 1 != 0;
        !found
    });
    found
}

/// The mana that `ab` of the object at `at` adds as the board is, the life it can take and the life it
/// gives; `None` where that is not told or a step of this payment could change it.
pub(super) fn amount<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    ab: &Ability<'_>,
    b: &Board,
) -> Result<Option<(judge::Yield, u16, Gives)>, StepError> {
    for &op in ab.effect.ops {
        let Ok(ins) = Instr::decode(op) else {
            return Ok(None);
        };
        let changes = match (ins.op, ins.args) {
            (Opcode::Count | Opcode::CountDistinct | Opcode::ForEachObj, [_, Arg::Imm(k), _]) => {
                let f = ab.effect.consts.get(usize::from(k)..);
                match f.and_then(Filter::decode) {
                    Some(f) => count(cx, at, &f, b),
                    None => true,
                }
            }
            // Mana for another player.
            (Opcode::AddMana, [who, ..]) => who != Arg::Ctx(Slot::Controller),
            // The counters on the source.
            (Opcode::CountCounters, _) => {
                let mut me = [0; SLOT_WORDS];
                mark(&mut me, at.1);
                !trial::forgets(Forgets::CountedCounters) && (b.far || marks(cx, at.0, &me, true)?)
            }
            // The powers of the permanents that are counted, as for a total of them.
            (Opcode::Get, [_, Arg::Reg(_), Arg::Imm(p)]) if p == u16::from(prop::POWER) => {
                total::sizes(cx).meets(b.does)
            }
            // Another size: what is in it is not named here (CR 613.4).
            (Opcode::Get, _) => true,
            // What left or died this turn.
            (Opcode::GetTally, _) => !trial::forgets(Forgets::CountedHistory) && b.leaves,
            _ => false,
        };
        if changes {
            return Ok(None);
        }
    }
    // Every other instruction that reads something is refused there.
    Ok(exact::whole(cx, at, ab))
}

/// Whether a step could change how many permanents pass `f`.
fn count<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    f: &Filter,
    b: &Board,
) -> bool {
    f.moved_by(b.does) || !trial::forgets(Forgets::CountedLeaving) && leaves(cx, at, f, b)
}
