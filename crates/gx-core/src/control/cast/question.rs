//! `gx-core::control::cast::question`: a cast's own cost, read into a question for the payment
//! judge (CR 601.2b, 601.2h, 118.8).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_prog::spell::{Leg, leg};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::question::{Asked, Skip, how, passive};
use super::super::resolve::splice;
use super::super::{Ctx, FrameRef, GameStore};
use super::{convoke, costs};
use crate::judge::Take;

/// The cast in frame `f`, at its mana window: what its cost still takes.
pub(in crate::control) fn window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    f: FrameRef,
    a: &mut Asked,
) -> Result<(), Skip> {
    let o = super::obj(cx, f);
    if splice::count(cx.g, o) != 0 {
        return Err(Skip::Spliced);
    }
    if let Some(l) = costs::cost_leg(cx, f, o) {
        own(cx, seat, o, &l, a)?;
    }
    // What helps to pay beside the mana is not read yet (CR 702.51a, 702.66a, 702.126a).
    if convoke::tap_pay_face(cx, f)?.is_some() {
        return Err(Skip::Helped);
    }
    Ok(())
}

/// What the cast's required cost part `l` takes.
fn own<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    o: ObjRef,
    l: &Leg,
    a: &mut Asked,
) -> Result<(), Skip> {
    if l.kind == leg::LIFE {
        a.owes_life(l.n);
        return Ok(());
    }
    if passive(l) {
        return Ok(());
    }
    let how = how(l.kind).ok_or(Skip::Leg(l.kind))?;
    let (mut from, mut room) = (0u32, Ok(()));
    costs::each(cx, o, seat, l, |c| {
        match a.obj(c.slot) {
            Ok(i) => from |= 1 << i,
            Err(e) => room = Err(e),
        }
        room.is_ok()
    })?;
    room?;
    let n = u8::try_from(l.n).map_err(|_| Skip::Room)?;
    a.add_own(Take { from, n, how })
}
