//! `gx-core::target::ban`: "can't be the target of ..." (CR 115.1, 101.2, 608.2b).
//!
//! A permanent says of some objects that some spells and abilities can't target them
//! (`player_rule::kind::CANT_BE_TARGETED`). It is asked where every other test of a target is
//! ([`super::legal_bits`]): as the target is chosen, as it is changed and again as the spell or ability
//! resolves. The filter is of the spell, or of the ability's source: the source as it is now, or as
//! it last existed (CR 113.7a, 608.2h). "Your opponents control" is of the spell or ability (CR 113.8).
//!
//! Cost: one flag test in a program without such a rule.

use gx_prog::filter::{self, sig, status};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::{self, ObjRef};
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

use super::source_entry;
use crate::control::{Ctx, GameStore, StepError, player_rules};

/// Whether a rule bars the spell or ability `q` of `by` from targeting the object in slot `si` of zone
/// `z`; `proposed` when `q` is a card about to be cast (CR 601.2a).
#[cold]
#[inline(never)]
pub(super) fn bars<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (si, z): (usize, u8),
    (by, q): (u8, u32),
    proposed: bool,
) -> Result<bool, StepError> {
    let n = cx.layout_seats();
    let yard = super::code_of(z, n) == Some(crate::exec::zone_code::GRAVEYARD);
    if !yard && z != zone::battlefield(n) {
        return Ok(false);
    }
    // Engine point (CR 115.1): wrong, no rule bars a target.
    if gx_state::mutant::on("target-ban-unread") {
        return Ok(false);
    }
    let Some((e, src)) = source_entry(cx, q)? else {
        return Ok(false);
    };
    cx.pull(ViewId::Chars)?;
    let slots = cx.g.regions_ref().slots;
    let spell = proposed
        || store::resolve(slots, ObjRef::from_u32(q))
            .and_then(|i| slots.get(usize::from(i)))
            .is_some_and(|s| s.stack_source == 0 && s.zone == zone::stack(n));
    let spell_bit = 1u128 << (sig::STATUS + status::SPELL);
    // Engine point (CR 113.8): wrong, the ability is its source's controller's.
    let own = gx_state::mutant::on("target-ban-reads-the-sources-controller");
    let prog = cx.env.derive.prog;
    let v = cx.d.view();
    Ok(player_rules::guards_target(
        prog,
        cx.g,
        &v,
        (si, yard),
        |f, fx| {
            let mut c = chars::candidate(prog, &e, src, f, None);
            c.sig = c.sig & !spell_bit | if spell { spell_bit } else { 0 };
            if !own {
                c.sig = c.sig & !(0xff << sig::CTL) | 1 << (sig::CTL + u32::from(by));
            }
            filter::test(f, &c, fx)
        },
    ))
}
