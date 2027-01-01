//! `gx-core::control::cast::target_pay`: the target decision of a spell whose
//! cost is reduced by its target ("costs {3} less to cast if it targets a
//! tapped creature", [`gx_prog::casting::flag::TARGETS_MATCH`]) offers only
//! the candidates that keep a cost route payable (CR 601.2c, 601.2f, 601.2h).
//!
//! The listing offers such a cast when some candidate prices it payably
//! (`origin::target_match`). The cast then chooses its target before the total
//! is locked; an announced cast must be completable, so a candidate that
//! leaves the total unpayable is not offered. A plain cast is tested with the
//! listing's own payability test; a cast with X, an additional or alternative
//! cost or a commander tax with the total stage `TOTAL` would lock for that
//! candidate (`total::locked`); so is a cast without paying its mana cost or
//! from another origin (flashback), which `locked` prices through
//! `origin::base`. A candidate list is the plain one whenever the full cost is
//! payable. The common spell pays one `has_casting` read, a face
//! without such a record one more.

use gx_prog::spell::{Pips, Spell, Target};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::ViewId;

use super::super::{Ctx, FrameRef, GameStore, StepError};
use super::candidates::feasible::joint::object_of;
use super::candidates::listed;
use super::costmods::eased::{self, Out, own_less};
use super::costmods::taxed::{holds, refused};
use super::costmods::{PayOpt, pays_as};
use super::origin::target_match::{Records, could, made, records};
use super::{ADDL_AT, FLAGS, Listing, X_AT, flag, targets_of};
use crate::legal::{Sink, class, code};

/// The targets of the cast as it is, the place asked about, and whether its later places are looked at.
type Place<'a> = (&'a [Target], usize, bool);

/// Pushes the candidates of place `i` of the spell on the stack in `o` that
/// keep a cost route payable; `Ok(false)` when the plain list applies (the
/// face reads no target, the full cost is payable, or no candidate would keep
/// a route, which the plain list then rolls back).
pub(super) fn offer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    (spell, place): (&Spell<'_>, Place<'_>),
    sink: &mut Sink,
) -> Result<bool, StepError> {
    if !cx.env.has_casting || gx_state::mutant::on("target-stage-ignores-cost-route") {
        return Ok(false);
    }
    let Some(s) = cx.g.regions().slots.get(usize::from(o.slot)).copied() else {
        return Ok(false);
    };
    let recs = records(cx.env.derive.prog, s.card, s.face);
    if recs.n == 0 {
        return Ok(false);
    }
    let at = f.at as usize;
    let fl = cx.read(at + FLAGS, 1) as u8;
    let plain = fl & (flag::ALT | flag::FREE) == 0
        && s.cast_as == 0
        && super::origin::ruled::of_frame(cx, f).is_none()
        && cx.read(at + X_AT, 2) == 0
        && cx.read(at + ADDL_AT, 2) == 0
        && spell.x == 0
        && super::announce::command_tax(cx, f, o) == 0;
    cx.pull(ViewId::Chars)?;
    let who = (o, s.controller());
    if !plain {
        if gx_state::mutant::on("target-stage-framed-ignores-route") {
            return Ok(false);
        }
        return framed(cx, f, who, (&recs, spell, place), sink);
    }
    let at_card = (o.slot, s.card, s.face);
    match cx.env.flex_pips {
        false => plain_run::<_, _, _, _, false>(cx, f, who, at_card, (&recs, spell, place), sink),
        true => plain_run::<_, _, _, _, true>(cx, f, who, at_card, (&recs, spell, place), sink),
    }
}

/// A plain cast: the listing's payability test with the reduction a candidate
/// adds (CR 601.2c, 601.2f).
fn plain_run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, const FLEX: bool>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    who: (ObjRef, u8),
    (slot, card, face): (u16, u16, u8),
    (recs, spell, place): (&Records, &Spell<'_>, Place<'_>),
    sink: &mut Sink,
) -> Result<bool, StepError> {
    let mut memo = Listing::<true, FLEX>::new();
    let seat = who.1;
    let red = super::origin::untargeted_reduction(cx, seat, slot, (card, face))?;
    run(cx, f, who, (recs, spell, place), sink, |cx, more, made| {
        let mut own = red;
        for p in [more, &own_less(recs, made)] {
            for (r, p) in own.iter_mut().zip(p) {
                *r = r.saturating_add(*p);
            }
        }
        let how = (PayOpt::PRINTED, Some(own), true);
        pays_as(cx, &mut memo, seat, (slot, card, face), spell, how)
    })
}

/// A cast with X, an additional or alternative cost or a commander tax: the
/// total stage `TOTAL` would lock with the candidate's reduction (CR 601.2f),
/// payable from the mana the caster can make (CR 601.2g, 601.2h).
fn framed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    who: (ObjRef, u8),
    (recs, spell, place): (&Records, &Spell<'_>, Place<'_>),
    sink: &mut Sink,
) -> Result<bool, StepError> {
    let (o, seat) = who;
    // What a target chosen before makes is in the total already.
    let chosen = targets_of(cx.g, o, place.1);
    let had = made(cx, seat, &chosen, recs);
    cx.pull(ViewId::SbaCand)?;
    let mut cells = super::super::activate::try_potential(cx, seat)?;
    let admit = super::super::admit::admit(cx, f)?;
    let gen_only = super::convoke::frame_units(cx, f, seat, admit, &mut cells)?;
    run(cx, f, who, (recs, spell, place), sink, |cx, more, made| {
        let mut less = own_less(recs, made & !had);
        for (r, p) in less.iter_mut().zip(more) {
            *r = r.saturating_add(*p);
        }
        let Some(t) = super::total::locked(cx, f, o, spell, &less)? else {
            return Ok(false);
        };
        let t = crate::mana::any::helped(&t, gen_only, admit);
        Ok(crate::mana::pays(&cells, &t, admit))
    })
}

/// The candidates of place `i` that `pays` accepts, given the reduction each adds beside the targets
/// before it and what a target after it could make; `Ok(false)` when none does.
fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, seat): (ObjRef, u8),
    (recs, spell, place): (&Records, &Spell<'_>, Place<'_>),
    sink: &mut Sink,
    mut pays: impl FnMut(&mut Ctx<'_, '_, J, L, G, C>, &Pips, u8) -> Result<bool, StepError>,
) -> Result<bool, StepError> {
    let (specs, i, lookahead) = place;
    let chosen = targets_of(cx.g, o, i);
    let before = made(cx, seat, &chosen, recs);
    let mut later = 0;
    for spec in specs.iter().skip(i + 1) {
        for (at, rec) in recs.recs.iter().take(recs.n).enumerate() {
            if (before | later) >> at & 1 == 0 && could(cx, seat, o, spec, &rec.alt.filter)? {
                later |= 1 << at;
            }
        }
    }
    // CR 601.2c, 601.2f, 601.2h: nor a target whose added cost cannot be paid.
    let taxed = refused(cx, f, (o, spell), place, true)?;
    // CR 601.2f: a permanent may take something off for a target too.
    let active = eased::easing(cx, seat)?;
    let mut all = Out::NONE;
    listed(cx, (specs, i), (o.slot, lookahead), (seat, 0), |c| {
        all.add(c);
        true
    })?;
    // Pass 0 finds whether any candidate keeps a route; pass 1 offers them.
    for push in [false, true] {
        let mut kept = false;
        for c in all.each() {
            if holds(&taxed, c) {
                continue;
            }
            let v = object_of(cx, c);
            let own = before | later | made(cx, seat, &[v], recs);
            let mut more = [0; 8];
            eased::less_by(cx, active.as_ref(), v, &mut more)?;
            if pays(cx, &more, own)? {
                kept = true;
                if push && !sink.push(code(class::CHOOSE, c)) {
                    break;
                }
            }
        }
        if !push && !kept {
            return Ok(false);
        }
    }
    Ok(true)
}
