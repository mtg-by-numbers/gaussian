//! `gx-core::target::ability_source`: a target's description that names the source of an
//! ability on the stack (CR 113.7, 113.7a, 115.1): "target activated ability from an
//! artifact source".
//!
//! The ability has no types or colours of its own (CR 113.1c). The clauses of the filter
//! that carry the [`stack_fact::SOURCE`](gx_prog::filter::atom::stack_fact::SOURCE) atom are
//! tested on a second candidate: the source's characteristics, live or as it last existed
//! (CR 113.7a, 608.2h), under the ability's own controller, owner and status, since "you
//! control" there is about the ability (CR 113.8). The zone is the source's: "an ability from an
//! artifact" asks for an artifact on the battlefield, "from an artifact source" for any (CR 109.2).
//!
//! [`aims`] answers "that targets a creature you control" and "with a single target" (CR
//! 115.9) in the same byte: the clauses that carry
//! [`stack_fact::TARGET`](gx_prog::filter::atom::stack_fact::TARGET) are tested on each target.
//!
//! Cost: one bit test for a filter without such a clause.

use gx_prog::filter::{self, FilterCx, atom::stack_fact, sig, status};
use gx_prog::spell::Target;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::{self, ObjRef};
use gx_view::chars;
use gx_view::derive::Buffer;

use super::source_entry;
use crate::control::{Ctx, GameStore, StepError};
use crate::exec::zone_code;

/// The signature fields that stay the ability's: controller, owner and status.
const OWN: u128 = 0xffff << sig::CTL | 0xffff << sig::STATUS;

/// The X values (0 to 63, from `base`; all of them without one) for which `spec`'s filter
/// takes the ability on the stack `v`, in slot `si`, by what its source is; 0 for a spell.
#[cold]
#[inline(never)]
pub(super) fn bits<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &Target,
    (v, si, aims): (u32, usize, u8),
    (fx, base): (&FilterCx, Option<u16>),
) -> Result<u64, StepError> {
    let own = chars::get(&cx.d.view(), si).map_or(0, |e| u128::from_le_bytes(e.signature));
    if own & 1 << (sig::STATUS + status::ABILITY) == 0 {
        return Ok(0);
    }
    let Some((entry, src)) = source_entry(cx, v)? else {
        return Ok(0);
    };
    let prog = cx.env.derive.prog;
    let slots = cx.g.regions().slots;
    // CR 903.3: a source that is still there says itself whether it is a commander.
    let live = store::resolve(slots, ObjRef::from_u32(src)).and_then(|i| slots.get(usize::from(i)));
    // Engine point (CR 113.7a): wrong, a source that is gone matches nothing.
    if live.is_none() && gx_state::mutant::on("departed-ability-source-unread") {
        return Ok(0);
    }
    let mut c = chars::candidate(prog, &entry, src, &spec.filter, live);
    // Engine point (CR 113.8): wrong, the ability is its source's controller's.
    let own_bits = if gx_state::mutant::on("ability-of-its-sources-controller") {
        OWN & !(0xffff << sig::CTL)
    } else {
        OWN
    };
    c.sig = c.sig & !own_bits | own & own_bits;
    // Engine point (CR 109.2): wrong, every source counts as a permanent.
    if gx_state::mutant::on("ability-source-zone-ignored") {
        c.sig |= 1 << (sig::ZONE + u32::from(zone_code::BATTLEFIELD));
    }
    c.worn = stack_fact::SOURCE | aims;
    Ok(match base {
        Some(base) => filter::x_mask_from(&spec.filter, &c, fx, base),
        None if filter::test(&spec.filter, &c, fx) => !0,
        None => 0,
    })
}

/// The [`stack_fact`] bits of the spell or ability in slot `si`: which targets it has, each
/// read as it is now (CR 115.9b; a target that left is ignored), and how many were chosen
/// (CR 115.9a, 115.9c: those that left count).
#[cold]
#[inline(never)]
pub(super) fn aims<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &Target,
    si: usize,
    fx: &FilterCx,
) -> u8 {
    use gx_state::event::stack_word;
    let prog = cx.env.derive.prog;
    let r = cx.g.regions();
    let Some((first, n)) = r.slots.get(si).and_then(|s| stack_word::run(s.targets_at)) else {
        return 0;
    };
    let v = cx.d.view();
    let (mut bits, mut count, mut last, mut same) = (0, 0u32, None, true);
    let chosen = (first..first + n)
        .filter_map(|e| r.targets.get(e).map(|t| t.to_u32()))
        .filter(|&t| t != stack_word::UNCHOSEN);
    for t in chosen {
        count += 1;
        same &= last.is_none_or(|l| l == t);
        last = Some(t);
        if t < crate::exec::SEAT_LIMIT {
            // CR 115.9b: a target player who left the game is ignored.
            let left_at = core::mem::offset_of!(gx_state::store::d13_multiplayer::SeatHeader, left);
            let left_mask = r.header.seat_fields.get(left_at).copied().unwrap_or(0);
            if left_mask & (1u8 << t) == 0 {
                bits |= if t == u32::from(fx.controller) {
                    stack_fact::AIMS_AT_YOU
                } else {
                    stack_fact::AIMS_AT_OTHER
                };
            }
            continue;
        }
        let Some(i) = store::resolve(r.slots, ObjRef::from_u32(t)).map(usize::from) else {
            // Engine point (CR 115.9b): wrong, a target that left still matches.
            if gx_state::mutant::on("departed-target-still-matches") {
                bits |= stack_fact::AIMS_AT_MATCH;
            }
            continue;
        };
        // CR 702.26b: a phased-out permanent is treated as though it does not exist.
        if r.slots
            .get(i)
            .is_some_and(|s| s.status & gx_state::zone::status::PHASED_OUT != 0)
        {
            continue;
        }
        if let Some(e) = chars::get(&v, i) {
            let mut c = chars::candidate(prog, &e, t, &spec.filter, r.slots.get(i));
            c.worn = stack_fact::TARGET;
            if filter::test(&spec.filter, &c, fx) {
                bits |= stack_fact::AIMS_AT_MATCH;
            }
        }
    }
    // Engine point (CR 115.9a): wrong, a spell with several targets has a single one.
    let one = count == 1 || count > 1 && gx_state::mutant::on("single-target-uncounted");
    if one {
        bits |= stack_fact::SINGLE;
    }
    if count > 0 && same {
        bits |= stack_fact::ONE_SAME;
    }
    bits
}
