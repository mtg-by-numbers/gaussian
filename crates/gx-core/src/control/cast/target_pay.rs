//! `gx-core::control::cast::target_pay`: the target decision of a spell whose
//! cost is reduced by its target ("costs {3} less to cast if it targets a
//! tapped creature", [`gx_prog::casting::flag::TARGETS_MATCH`]) offers only
//! the candidates that keep a cost route payable (CR 601.2c, 601.2f, 601.2h).
//!
//! The listing offers such a cast when some candidate prices it payably
//! (`origin::target_match`). The cast then chooses its target before the total
//! is locked; an announced cast must be completable, so a candidate that
//! leaves the total unpayable is not offered. Only a plain cast of such a
//! face reaches the test (a cast with X, an additional or alternative cost,
//! a commander tax or a cast without paying has its own pricing and keeps the
//! rollback at stage `TOTAL`). A candidate list is the plain one whenever the
//! full cost is payable. The common spell pays one `has_casting` read, a face
//! without such a record one more.

use gx_prog::casting::Casting;
use gx_prog::filter::{self as pf, Filter, FilterCx, MAX_TARGET_REFS};
use gx_prog::spell::{Pips, Spell};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

use super::super::{Ctx, FrameRef, GameStore, StepError};
use super::candidates::feasible::joint::{nth, object_of};
use super::costmods::{PayOpt, pays_with};
use super::{ADDL_AT, FLAGS, Listing, X_AT, flag};
use crate::legal::{Sink, class, code};

/// The target-dependent reductions of a face: `(filter, pips)` per record.
struct Records {
    recs: [Casting; gx_prog::casting::MAX_PER_FACE],
    n: usize,
}

fn records(prog: &dyn gx_view::derive::Program, card: u16, face: u8) -> Records {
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

/// Pushes the candidates of target 0 of the spell on the stack in `o` that
/// keep a cost route payable; `Ok(false)` when the plain list applies (the
/// face reads no target, the cast is not plain, the full cost is payable, or
/// no candidate would keep a route, which the plain list then rolls back).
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
    if recs.n == 0 || s.cast_as != 0 {
        return Ok(false);
    }
    let at = f.at as usize;
    let plain = cx.read(at + FLAGS, 1) as u8 & (flag::ALT | flag::FREE) == 0
        && cx.read(at + X_AT, 2) == 0
        && cx.read(at + ADDL_AT, 2) == 0
        && !spell.x
        && super::announce::command_tax(cx, f, o) == 0;
    if !plain {
        return Ok(false);
    }
    cx.pull(ViewId::Chars)?;
    match cx.env.flex_pips {
        false => run::<_, _, _, _, false>(
            cx,
            (o, s.controller(), s.card, s.face),
            (&recs, spell),
            sink,
        ),
        true => run::<_, _, _, _, true>(
            cx,
            (o, s.controller(), s.card, s.face),
            (&recs, spell),
            sink,
        ),
    }
}

fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, const FLEX: bool>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, seat, card, face): (ObjRef, u8, u16, u8),
    (recs, spell): (&Records, &Spell<'_>),
    sink: &mut Sink,
) -> Result<bool, StepError> {
    let Some(spec) = spell.targets.first() else {
        return Ok(false);
    };
    let mut memo = Listing::<true, FLEX>::new();
    let by_source = (seat, 0);
    let none = [0u32; MAX_TARGET_REFS];
    let opt = PayOpt {
        command: false,
        face_down: None,
        printed_cost: true,
    };
    // Pass 0 finds whether any candidate keeps a route; pass 1 offers them.
    for push in [false, true] {
        let mut skip = 0;
        let mut kept = 0usize;
        while let Some(c) = nth(cx, spec, o.slot, by_source, &none, skip)? {
            skip += 1;
            let v = object_of(cx, c);
            let more = reduction(cx, seat, v, recs);
            if pays_with(
                cx,
                &mut memo,
                seat,
                (o.slot, card, face),
                spell,
                (opt, &more),
            )? {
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
fn reduction<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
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

/// Whether object `o` passes `f` with `seat` as "you"; `Chars` is pulled.
fn passes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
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
    let slot = cx.g.regions().slots.get(usize::from(si));
    let c = chars::candidate(prog, &e, o, f, slot);
    pf::test(f, &c, &fcx)
}
