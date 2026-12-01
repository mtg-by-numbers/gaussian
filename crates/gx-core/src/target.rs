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
//!
//! The rest of a target's description ("you control", "nonland",
//! "with power 2 or less") is the spec's compiled filter
//! (`gx_prog::filter`), tested last on the same `chars` entry.
//!
//! Keywords that limit targeting (702.11, 702.18), read from current `chars`:
//! shroud: no spell or ability targets the object; hexproof: none whose
//! controller is an opponent of the object's controller. Protection's "can't
//! be targeted" clause (702.16b) reads the colours in the `chars` entry's
//! `protection` byte against the source's colours. A spec with
//! [`Target::YOURS`] also needs the object's controller to be the source's
//! (CR 702.6a "creature you control").

use gx_prog::filter::{self, Candidate, FilterCx};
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
/// target for `spec` now, for a spell or ability controlled by seat `by`
/// (CR 115.1, 608.2b; hexproof and shroud, 702.11, 702.18). `colours` are
/// the source's colours (its `chars` colours byte, [`source_colours`]):
/// protection from one of them forbids the target (702.16b). `source` is
/// the spell's or ability's source as an `ObjRef` (0 for none), which a
/// filter's "another" atom reads (CR 115.1 family).
pub fn legal<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &Target,
    v: u32,
    (by, source): (u8, u32),
    colours: u8,
) -> Result<bool, StepError> {
    if v < SEAT_LIMIT {
        return Ok(spec.players && v < 8 && spec.seats(cx.live_mask(), by) & (1 << v) != 0);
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
    let (z, st, ctl) =
        cx.g.regions()
            .slots
            .get(si)
            .map_or((zone::NONE, 0, 0), |s| (s.zone, s.status, s.controller()));
    if st & zone::status::PHASED_OUT != 0 {
        return Ok(false);
    }
    let Some(code) = code_of(z, n) else {
        return Ok(false);
    };
    if spec.zones & (1 << code) == 0 {
        return Ok(false);
    }
    cx.pull(ViewId::Chars)?;
    let e = chars::get(&cx.d.view(), si);
    let (t, k, prot, lc) = e.map_or((0, 0, 0, ctl), |e| {
        (
            chars::types(&e),
            chars::keywords(&e),
            chars::protection(&e),
            e.controller(),
        )
    });
    // CR 113.6: a card's static abilities work only on the battlefield, so
    // shroud, hexproof and protection guard only a permanent (AUDIT-w5
    // W5-11): a card in a graveyard with shroud is a legal target.
    if z == zone::battlefield(n) {
        // CR 702.16b: protection from a quality the source has.
        if prot & colours & 0x1f != 0 {
            return Ok(false);
        }
        // CR 702.18a: shroud, by anyone; 702.11a: hexproof, by an opponent
        // (every other seat is one in a free-for-all game, 102.3), against
        // the layer-2 controller (D12; REVIEW F17).
        if k & chars::kw::SHROUD != 0 || (k & chars::kw::HEXPROOF != 0 && by != lc) {
            return Ok(false);
        }
    }
    // CR 702.6a, 115.1: "you control" names the source's controller, the
    // layer-2 one (613.1b).
    if spec.zones & Target::YOURS != 0 && lc != by {
        return Ok(false);
    }
    // CR 115.1: a typed target needs an object with one of the types.
    if spec.types != 0 && t & spec.types == 0 {
        return Ok(false);
    }
    // CR 115.1, 109.2, 109.5: the rest of the target's description, a
    // compiled filter over the same `chars` entry (02 "filter test"). A
    // spec with no filter pays one compare.
    if spec.filter.is_any() {
        return Ok(true);
    }
    let prog = cx.env.derive.prog;
    let c = e.map_or(Candidate::default(), |e| {
        chars::candidate(prog, &e, v, &spec.filter)
    });
    let fx = FilterCx {
        controller: by,
        source,
    };
    Ok(filter::test(&spec.filter, &c, &fx))
}

/// The colours protection reads for stack object `o` (CR 702.16b, 608.2b;
/// REVIEW-main-f7b03ba F1): a spell's own ([`source_colours`]); an
/// ability's its source's (CR 113.7a, the stack object itself has none),
/// read live, or from the LKI image a triggered ability holds once its
/// source has left (CR 608.2h, D17); 0 when neither is there (an activated
/// ability holds no image). Cost: one slot read beyond a spell's.
pub fn stack_colours<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: u32,
) -> Result<u8, StepError> {
    use gx_state::event::push_ability::{ACTIVATED, LKI_MASK};
    let obj = store::resolve(cx.g.regions().slots, ObjRef::from_u32(o))
        .and_then(|si| cx.g.regions().slots.get(si as usize).copied());
    let Some(obj) = obj.filter(|s| s.stack_source != 0) else {
        return source_colours(cx, o);
    };
    let src = obj.stack_source;
    if store::resolve(cx.g.regions().slots, ObjRef::from_u32(src)).is_some() {
        return source_colours(cx, src);
    }
    let row = (obj.cast_flags & ACTIVATED == 0)
        .then(|| (obj.cast_flags & LKI_MASK).checked_sub(1))
        .flatten();
    let r = cx.g.regions();
    let held = row
        .and_then(|row| r.lki.get(usize::from(row)))
        .filter(|l| l.old == src);
    Ok(held.map_or(0, |l| chars::colours(&chars::from_bytes(&l.chars_copy))))
}

/// The colours of object `o` (an ObjRef) for [`legal`]'s protection test
/// (CR 702.16b): its `chars` colours byte; a card `chars` holds no entry
/// for (one in a hand, about to be cast) reads its face's colours (CR
/// 105.1); 0 when it does not resolve.
pub fn source_colours<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: u32,
) -> Result<u8, StepError> {
    let Some(si) = store::resolve(cx.g.regions().slots, ObjRef::from_u32(o)) else {
        return Ok(0);
    };
    cx.pull(ViewId::Chars)?;
    if let Some(e) = chars::get(&cx.d.view(), si as usize) {
        return Ok(chars::colours(&e));
    }
    let (card, face) =
        cx.g.regions()
            .slots
            .get(si as usize)
            .map_or((0, 0), |s| (s.card, s.face));
    Ok(cx.env.derive.prog.face(card, face).colours & 0x1f)
}
