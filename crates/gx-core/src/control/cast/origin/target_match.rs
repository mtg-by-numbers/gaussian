//! `gx-core::control::cast::origin::target_match`: a spell's own reduction
//! read from its target, "this spell costs {3} less to cast if it targets a
//! tapped creature" ([`gx_prog::casting::flag::TARGETS_MATCH`]).
//!
//! CR 601.2c chooses the targets before 601.2f locks the total, so on the
//! stack (stage `TOTAL`) the record applies when the stack object's target 0
//! passes its filter. Anywhere else (a listing) it applies when some legal
//! candidate for the spell's target 0 passes it: the listing offers the card
//! when one target makes the reduced total payable, and a cast whose chosen
//! target leaves the full total unpayable is rolled back at stage `TOTAL`
//! (CR 601.2, 734.1). The compile path refuses a face with another number of
//! target slots than one, or modes (`gx-compile::routine::m1p_costred`).
//!
//! Cost: only a face with a casting record reaches it (`own_reduction`'s
//! `has_casting` and record tests), and only a record with the flag walks.

use gx_prog::casting::Casting;
use gx_prog::filter::{self as pf, Filter, FilterCx};
use gx_prog::spell::Pips;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

use crate::control::{Ctx, GameStore, StepError};

/// The target-dependent reductions of a face: its `TARGETS_MATCH` records.
pub(in crate::control::cast) struct Records {
    pub recs: [Casting; gx_prog::casting::MAX_PER_FACE],
    pub n: usize,
}

/// The `TARGETS_MATCH` reductions of `(card, face)`.
pub(in crate::control::cast) fn records(
    prog: &dyn gx_view::derive::Program,
    card: u16,
    face: u8,
) -> Records {
    let mut r = Records {
        recs: [Casting::NONE; gx_prog::casting::MAX_PER_FACE],
        n: 0,
    };
    for c in chars::casting_active(prog, card, face).filter(|c| c.reduces() && c.targets_match()) {
        if let Some(d) = r.recs.get_mut(r.n) {
            *d = *c;
            r.n += 1;
        }
    }
    r
}

/// Adds to `red` each `TARGETS_MATCH` reduction of `(card, face)` whose
/// condition holds for the card in `slot` cast by `seat` (CR 601.2f, 118.7).
pub(super) fn add<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    (card, face): (u16, u8),
    red: &mut Pips,
) -> Result<(), StepError> {
    // Read in place: nearly every face that asks has no such record.
    let prog = cx.env.derive.prog;
    for rec in chars::casting_active(prog, card, face)
        .filter(|c| c.reduces() && c.targets_match())
        .take(gx_prog::casting::MAX_PER_FACE)
    {
        if holds(cx, seat, slot, (card, face), &rec.alt.filter)? {
            for (r, p) in red.iter_mut().zip(rec.pips) {
                *r = r.saturating_add(p);
            }
        }
    }
    Ok(())
}

/// Whether target 0 of the spell in `slot` passes `f`: the chosen one on
/// the stack (CR 601.2c, 601.2f), else some legal candidate.
fn holds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    (card, face): (u16, u8),
    f: &Filter,
) -> Result<bool, StepError> {
    let n = cx.layout_seats();
    let Some((z, inc)) =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .map(|s| (s.zone, s.incarnation))
    else {
        return Ok(false);
    };
    let me = ObjRef {
        slot,
        incarnation: inc,
    };
    cx.pull(ViewId::Chars)?;
    if z == zone::stack(n) {
        // CR 601.2f: the chosen target, never another candidate.
        if gx_state::mutant::on("targets-match-ignored") {
            return Ok(true);
        }
        let t = super::super::targets::targets_of(cx.g, me, 1)[0];
        return Ok(passes(cx, seat, t, f));
    }
    let Some(spell) = cx.env.derive.prog.spell(card, face) else {
        return Ok(false);
    };
    let Some(spec) = spell.targets.first().copied() else {
        return Ok(false);
    };
    let colours = crate::target::source_colours_pulled(cx, me.to_u32());
    let bf = zone::battlefield(n);
    for i in 0..cx.g.facts().slot_high {
        let Some((sz, sinc)) = cx.g.regions().slots.get(i).map(|s| (s.zone, s.incarnation)) else {
            break;
        };
        if sz != bf {
            continue;
        }
        let v = ObjRef {
            slot: i as u16,
            incarnation: sinc,
        }
        .to_u32();
        if passes(cx, seat, v, f)
            && crate::target::legal_from(cx, &spec, v, (seat, me.to_u32()), colours, me.to_u32())?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether object `o` (an `ObjRef`) passes `f` with `seat` as "you" (CR
/// 109.5), from its current characteristics; `Chars` is pulled.
pub(in crate::control::cast) fn passes<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    o: u32,
    f: &Filter,
) -> bool {
    let Some(si) = gx_state::store::resolve(cx.g.regions().slots, ObjRef::from_u32(o)) else {
        return false;
    };
    let fcx = FilterCx {
        controller: seat,
        ..FilterCx::EMPTY
    };
    let prog = cx.env.derive.prog;
    let v = cx.d.view();
    let Some(e) = chars::get(&v, usize::from(si)) else {
        return false;
    };
    let r = cx.g.regions();
    let mut c = chars::candidate(prog, &e, o, f, r.slots.get(usize::from(si)));
    crate::facts::fill_turn_history(&mut c, f, &r, usize::from(si));
    pf::test(f, &c, &fcx)
}
