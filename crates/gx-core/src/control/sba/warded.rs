//! `gx-core::control::sba::warded`: Auras on a player with protection from them (CR 702.16c, 704.5m).
//!
//! `gx_view::sba_cand` tests an Aura on a player by its enchant ability; who has protection is a rule about
//! a player (`crate::control::player_rules`), which only this pass can ask. Cost: nothing in a program
//! without a ban or without an Aura for a player (`SbaCand::has_bans`, a bit of the word the pass reads
//! anyway); in one with both, one look at the effects while no ban may stand (`player_rules::ban_now`),
//! else one pass over the battlefield.

use super::{Ctx, FullLog, GameStore, Journal, MAX_SET, StepError, obj, put_bit};
use crate::control::{derive_error, player_rules};
use gx_state::event::emit::player_attachments;
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::Buffer;
use gx_view::sba_cand::{self, SbaCand};

/// Summary bit of the check that takes them.
pub(super) const MASK: u32 = 1 << obj::AURA;

/// The candidates of this pass, drawn again when stale.
#[inline(always)]
pub(super) fn cands<'c, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &'c mut Ctx<'_, '_, J, L, G, C>,
) -> Result<SbaCand<'c>, StepError> {
    let env = &mut *cx.env;
    sba_cand::pull(&*cx.g, &mut *cx.d, &env.derive.prog, &mut env.derive.work).map_err(derive_error)
}

/// The Auras of [`set`], and the candidates drawn again, in a program where both may be.
#[inline(never)]
pub(super) fn asked<'c, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &'c mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(Option<[u8; MAX_SET]>, SbaCand<'c>), StepError> {
    Ok((set(cx)?, cands(cx)?))
}

/// The Auras attached to a player with protection from them, by slot, if there is one.
#[cold]
#[inline(never)]
fn set<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<Option<[u8; MAX_SET]>, StepError> {
    // The candidates are drawn from `chars`, so those are fresh here.
    if !player_rules::ban_now(cx.env.derive.prog, cx.g, &cx.d.view()) {
        return Ok(None);
    }
    let (mut out, mut any, mut at) = ([0u8; MAX_SET], false, 0);
    loop {
        let r = cx.g.regions();
        let field = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
        let Some((si, seat)) = player_attachments(r.slots, field).nth(at) else {
            break;
        };
        at += 1;
        let o = r.slots.get(si).map(|s| ObjRef {
            slot: si as u16,
            incarnation: s.incarnation,
        });
        let (prog, v) = (cx.env.derive.prog, cx.d.view());
        let from = chars::get(&v, si).zip(o.map(ObjRef::to_u32));
        if from.is_some() && player_rules::protects(prog, cx.g, &v, seat, from.as_ref()) {
            put_bit(&mut out, si, true);
            any = true;
        }
    }
    Ok(any.then_some(out))
}

/// Writes the candidates `src` of check `c` to `dst`, with the Auras of [`set`] when it is the one that takes
/// them (CR 702.16c, 704.5m); whether there are such.
#[inline]
pub(super) fn fill(
    off: Option<&[u8; MAX_SET]>,
    c: usize,
    dst: &mut [u8],
    src: Option<&[u8]>,
) -> Result<bool, StepError> {
    dst.copy_from_slice(src.ok_or(StepError::Derive)?);
    let Some(more) = off.filter(|_| MASK & (1 << c) != 0) else {
        return Ok(false);
    };
    dst.iter_mut().zip(more).for_each(|(d, m)| *d |= m);
    Ok(true)
}
