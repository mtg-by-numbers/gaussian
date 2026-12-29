//! `gx-core::control::cast::origin::target_match`: a spell's own reduction
//! read from its target, "this spell costs {3} less to cast if it targets a
//! tapped creature" ([`gx_prog::casting::flag::TARGETS_MATCH`]).
//!
//! CR 601.2c chooses the targets before 601.2f locks the total, so on the
//! stack (stage `TOTAL`) the record applies when a target of the stack object
//! passes its filter. In a listing ([`Aim::Any`]) it applies when some legal
//! candidate for a target of the spell passes it, with the card on the stack
//! where that can change one (CR 601.2a): the listing offers the card
//! when one target makes the reduced total payable, and a cast whose chosen
//! target leaves the full total unpayable is rolled back at stage `TOTAL`
//! (CR 601.2, 734.1). The compile path refuses a face with another number of
//! target slots than one, or modes (`gx-compile::routine::m1p_costred`).
//!
//! Cost: only a face with a casting record reaches it (`own_reduction`'s
//! `has_casting` and record tests), and only a record with the flag walks.

use gx_prog::casting::Casting;
use gx_prog::filter::{self as pf, Filter, FilterCx};
use gx_prog::spell::{Pips, Spell, Target};
use gx_state::event::stack_word::UNCHOSEN;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

use crate::control::cast::on_stack::{self, Reads};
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

/// Which target the reduction is read from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Aim {
    /// The one that was chosen (CR 601.2c, 601.2f).
    Chosen,
    /// Any that may be, until one is: a listing asks this.
    Any,
}

/// Adds to `red` each `TARGETS_MATCH` reduction of `(card, face)` whose
/// condition holds for the card in `slot` cast by `seat` (CR 601.2f, 118.7).
/// A listing reads the targets that the card has on the stack ([`on_stack::judged`]).
pub(super) fn add<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    (card, face): (u16, u8),
    aim: Aim,
    red: &mut Pips,
) -> Result<(), StepError> {
    // Read in place: nearly every face that asks has no such record.
    let prog = cx.env.derive.prog;
    if !chars::casting_active(prog, card, face).any(|c| c.reduces() && c.targets_match()) {
        return Ok(());
    }
    let Some(spell) = prog.spell(card, face) else {
        return Ok(());
    };
    let all = records(prog, card, face);
    let recs = all.recs.get(..all.n).unwrap_or(&[]);
    let reads = Reads::of(recs.iter().map(|r| &r.alt.filter));
    let there = aim == Aim::Any && on_stack::moves_price(cx, &spell, reads, (slot, seat))?;
    let off = on_stack::judged(cx, there, (slot, seat, face), |cx| {
        let mut off: Pips = [0; 8];
        for rec in recs {
            if holds(cx, seat, slot, (&spell, aim), &rec.alt.filter)? {
                for (r, p) in off.iter_mut().zip(rec.pips) {
                    *r = r.saturating_add(p);
                }
            }
        }
        Ok(off)
    })?;
    for (r, p) in red.iter_mut().zip(off) {
        *r = r.saturating_add(p);
    }
    Ok(())
}

/// Whether a target of `spell` in `slot` passes `f`: a chosen one on the stack (CR 601.2c, 601.2f),
/// else, for [`Aim::Any`], some legal candidate for one that is not chosen yet.
fn holds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    (spell, aim): (&Spell<'_>, Aim),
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
    let count = spell.targets.len().min(8);
    let mut chosen = [UNCHOSEN; 8];
    if z == zone::stack(n) {
        // CR 601.2f: the chosen targets, never another candidate.
        chosen = super::super::targets::targets_of(cx.g, me, count);
        if any(cx, seat, &chosen, f) {
            return Ok(true);
        }
        if aim == Aim::Chosen || chosen.iter().take(count).all(|t| *t != UNCHOSEN) {
            return Ok(gx_state::mutant::on("targets-match-ignored"));
        }
    }
    for (spec, t) in spell.targets.iter().zip(chosen) {
        if t == UNCHOSEN && could(cx, seat, me, spec, f)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether one of the targets `chosen` passes `f`, whichever it is (CR 601.2c, 601.2f).
fn any<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    chosen: &[u32],
    f: &Filter,
) -> bool {
    (chosen.iter()).any(|t| *t != UNCHOSEN && passes(cx, seat, *t, f))
}

/// The reductions `recs`, a bit each, that one of the targets `chosen` makes (CR 601.2f).
pub(in crate::control::cast) fn made<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    chosen: &[u32],
    recs: &Records,
) -> u8 {
    let mut out = 0;
    for (i, rec) in recs.recs.iter().take(recs.n).enumerate() {
        out |= u8::from(any(cx, seat, chosen, &rec.alt.filter)) << i;
    }
    out
}

/// Whether some legal candidate for the target `spec` of the spell `me` passes `f`.
pub(in crate::control::cast) fn could<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    me: ObjRef,
    spec: &Target,
    f: &Filter,
) -> Result<bool, StepError> {
    let n = cx.layout_seats();
    let colours = crate::target::source_colours_pulled(cx, me.to_u32());
    let wide = gx_state::mutant::on("targets-match-counts-no-target");
    for i in 0..cx.g.facts().slot_high {
        let Some((sz, sinc)) = cx.g.regions().slots.get(i).map(|s| (s.zone, s.incarnation)) else {
            break;
        };
        let here = crate::target::code_of(sz, n).is_some_and(|z| spec.zones >> z & 1 != 0);
        // Engine points (CR 601.2c, wrong): the permanents alone are looked at; an object that is no
        // target the spell could have counts.
        let here = if gx_state::mutant::on("targets-match-looks-at-permanents") {
            sz == zone::battlefield(n)
        } else {
            here || wide
        };
        if i == usize::from(me.slot) || !here {
            continue;
        }
        let v = ObjRef {
            slot: i as u16,
            incarnation: sinc,
        }
        .to_u32();
        if passes(cx, seat, v, f)
            && (wide
                || crate::target::legal_from(
                    cx,
                    spec,
                    v,
                    (seat, me.to_u32()),
                    colours,
                    me.to_u32(),
                )?)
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
