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

use gx_prog::filter::MAX_TARGET_REFS;
use gx_prog::spell::{Pips, Spell};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::ViewId;

use super::super::{Ctx, FrameRef, GameStore, StepError};
use super::candidates::feasible::joint::{nth, object_of};
use super::costmods::taxed::{holds, refused};
use super::costmods::{PayOpt, eased, pays_as};
use super::origin::target_match::{Records, passes, records};
use super::{ADDL_AT, FLAGS, Listing, X_AT, flag};
use crate::legal::{Sink, class, code};

/// Pushes the candidates of target 0 of the spell on the stack in `o` that
/// keep a cost route payable; `Ok(false)` when the plain list applies (the
/// face reads no target, the full cost is payable, or no candidate would keep
/// a route, which the plain list then rolls back).
pub(super) fn offer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    spell: &Spell<'_>,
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
        return framed(cx, f, who, (&recs, spell), sink);
    }
    let at_card = (o.slot, s.card, s.face);
    match cx.env.flex_pips {
        false => plain_run::<_, _, _, _, false>(cx, f, who, at_card, (&recs, spell), sink),
        true => plain_run::<_, _, _, _, true>(cx, f, who, at_card, (&recs, spell), sink),
    }
}

/// A plain cast: the listing's payability test with the reduction a candidate
/// adds (CR 601.2c, 601.2f).
fn plain_run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, const FLEX: bool>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    who: (ObjRef, u8),
    (slot, card, face): (u16, u16, u8),
    (recs, spell): (&Records, &Spell<'_>),
    sink: &mut Sink,
) -> Result<bool, StepError> {
    let mut memo = Listing::<true, FLEX>::new();
    let seat = who.1;
    let red = super::origin::listed_reduction(cx, seat, slot, (card, face))?;
    run(cx, f, who, (recs, spell), sink, |cx, more| {
        let mut own = red;
        for (r, p) in own.iter_mut().zip(more) {
            *r = r.saturating_add(*p);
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
    (recs, spell): (&Records, &Spell<'_>),
    sink: &mut Sink,
) -> Result<bool, StepError> {
    let (o, seat) = who;
    cx.pull(ViewId::SbaCand)?;
    let mut cells = super::super::activate::try_potential(cx, seat)?;
    let admit = super::super::admit::admit(cx, f)?;
    let gen_only = super::convoke::frame_units(cx, f, seat, admit, &mut cells)?;
    run(cx, f, who, (recs, spell), sink, |cx, more| {
        let Some(mut t) = super::total::locked(cx, f, o, spell, more)? else {
            return Ok(false);
        };
        t.generic = t.generic.saturating_sub(u16::from(gen_only));
        Ok(crate::mana::pays(&cells, &t, admit))
    })
}

/// The candidates of target 0 that `pays` accepts, given the reduction each
/// adds; `Ok(false)` when none does.
fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, seat): (ObjRef, u8),
    (recs, spell): (&Records, &Spell<'_>),
    sink: &mut Sink,
    mut pays: impl FnMut(&mut Ctx<'_, '_, J, L, G, C>, &Pips) -> Result<bool, StepError>,
) -> Result<bool, StepError> {
    let Some(spec) = spell.targets.first() else {
        return Ok(false);
    };
    let by_source = (seat, 0);
    let none = [0u32; MAX_TARGET_REFS];
    // CR 601.2c, 601.2f, 601.2h: nor a target whose added cost cannot be paid.
    let taxed = refused(cx, f, (o, spell), (spell.targets, 0, false), true)?;
    // CR 601.2f: a permanent may take something off for a target too.
    let active = eased::easing(cx, seat)?;
    // Pass 0 finds whether any candidate keeps a route; pass 1 offers them.
    for push in [false, true] {
        let mut skip = 0;
        let mut kept = 0usize;
        while let Some(c) = nth(cx, spec, o.slot, by_source, &none, skip)? {
            skip += 1;
            if holds(&taxed, c) {
                continue;
            }
            let v = object_of(cx, c);
            let mut more = reduction(cx, seat, v, recs);
            eased::less_by(cx, active.as_ref(), v, &mut more)?;
            if pays(cx, &more)? {
                kept += 1;
                if push && !sink.push(code(class::CHOOSE, c)) {
                    break;
                }
            }
        }
        if !push && kept == 0 {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The sum of the reductions whose filter candidate object `v` (0 for a
/// player) passes, for `seat` as "you" (CR 109.5, 601.2f).
pub(super) fn reduction<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    v: u32,
    recs: &Records,
) -> Pips {
    let mut red: Pips = [0; 8];
    if v == 0 {
        return red;
    }
    for rec in recs.recs.iter().take(recs.n) {
        if passes(cx, seat, v, &rec.alt.filter) {
            for (r, p) in red.iter_mut().zip(rec.pips) {
                *r = r.saturating_add(p);
            }
        }
    }
    red
}
