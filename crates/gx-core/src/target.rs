//! `gx-core::target`: target legality and rechecks (CR 115, 608.2b).
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! A target is legal when it still exists as the same object (CR 400.7: a
//! stale ObjRef is illegal), is in a zone its spec names, and has one of the
//! spec's card types read from current `chars` (CR 115.1, 608.2b). A player
//! target is legal while the seat is in the game (CR 800.4a). A permanent
//! with no card types at all (a face-less program) passes the type test, the
//! same stand-in as exec's damage test.

use gx_prog::spell::Target;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::{self, ObjRef};
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

use crate::control::{Ctx, GameStore, StepError};
use crate::exec::{SEAT_LIMIT, zone_code};

/// The zone code (exec's `zone_code`) of zone number `z` at `n` seats.
pub(crate) fn code_of(z: u8, n: usize) -> Option<u8> {
    // Seat zones come first, three per seat (library, hand, graveyard), so
    // the code is the zone number mod 3: no walk over the seats.
    if (z as usize) < 3 * n {
        return Some(match z % 3 {
            0 => zone_code::LIBRARY,
            1 => zone_code::HAND,
            _ => zone_code::GRAVEYARD,
        });
    }
    if z == zone::battlefield(n) {
        return Some(zone_code::BATTLEFIELD);
    }
    if z == zone::stack(n) {
        return Some(zone_code::STACK);
    }
    if z == zone::exile(n) {
        return Some(zone_code::EXILE);
    }
    if z == zone::command(n) {
        return Some(zone_code::COMMAND);
    }
    None
}

/// Whether `v` (a seat below `SEAT_LIMIT`, else an ObjRef) is a legal
/// target for `spec` now (CR 115.1, 608.2b).
pub fn legal<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &Target,
    v: u32,
) -> Result<bool, StepError> {
    if v < SEAT_LIMIT {
        return Ok(spec.players && v < 8 && cx.live_mask() & (1 << v) != 0);
    }
    let n = cx.layout_seats();
    let si = {
        let r = cx.g.regions();
        match store::resolve(r.slots, ObjRef::from_u32(v)) {
            Some(si) => si as usize,
            None => return Ok(false),
        }
    };
    // CR 702.26b: a phased-out permanent is treated as though it does not
    // exist (REVIEW-main F21).
    let (z, st) =
        cx.g.regions()
            .slots
            .get(si)
            .map_or((zone::NONE, 0), |s| (s.zone, s.status));
    if st & zone::status::PHASED_OUT != 0 {
        return Ok(false);
    }
    let Some(code) = code_of(z, n) else {
        return Ok(false);
    };
    if spec.zones & (1 << code) == 0 {
        return Ok(false);
    }
    if spec.types == 0 {
        return Ok(true);
    }
    cx.pull(ViewId::Chars)?;
    let t = chars::get(&cx.d.view(), si).map_or(0, |e| chars::types(&e));
    // CR 115.1: a typed target needs an object with one of the types.
    Ok(t & spec.types != 0)
}
