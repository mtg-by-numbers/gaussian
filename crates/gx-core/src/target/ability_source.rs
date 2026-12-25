//! `gx-core::target::ability_source`: a target's description that names the source of an
//! ability on the stack (CR 113.7, 113.7a, 115.1): "target activated ability from an
//! artifact source".
//!
//! The ability has no types or colours of its own (CR 113.1c). The clauses of the filter
//! that carry the [`stack_fact::SOURCE`](gx_prog::filter::atom::stack_fact::SOURCE) atom are
//! tested on a second candidate: the source's characteristics, live or as it last existed
//! (CR 113.7a, 608.2h), under the ability's own controller, owner, zone and status, since
//! "you control" there is about the ability (CR 113.8).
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

/// The signature fields that stay the ability's: controller, owner, zone and status.
const OWN: u128 = 0xffff_ffff << sig::CTL | 0xffff << sig::STATUS;

/// The X values (0 to 63, from `base`; all of them without one) for which `spec`'s filter
/// takes the ability on the stack `v`, in slot `si`, by what its source is; 0 for a spell.
#[cold]
#[inline(never)]
pub(super) fn bits<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &Target,
    (v, si): (u32, usize),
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
    c.worn = stack_fact::SOURCE;
    Ok(match base {
        Some(base) => filter::x_mask_from(&spec.filter, &c, fx, base),
        None if filter::test(&spec.filter, &c, fx) => !0,
        None => 0,
    })
}
