//! `gx-core::act::entering::when`: "if it's a creature, it enters with a +1/+1 counter on it", said by
//! the effect that puts the permanent onto the battlefield (CR 614.1c, 614.1d, 614.12).
//!
//! "If it's a creature, it's a Zombie in addition to its other types" is the same gate before an effect it
//! enters with (CR 608.2c, 611.2e; `changed`).
//!
//! The routine stages a gate row behind the move, then the counters and effects it guards. The gate names the
//! routine and its filter constant, so the test is made of the permanent as it would exist on the
//! battlefield, not of the card where it was: under the effects there, and as the copy it enters as
//! (CR 616.1c). [`settle`] runs when the batch is staged, before what replaces the entry reads the
//! object, and for an object that may enter as a copy once its controller has answered: until then its gate
//! waits in the `Replace` frame. No gate is ever emitted. A permanent that enters face down is read as that
//! 2/2 creature (CR 708.2); no card says so of one it puts there face down.
//!
//! Cost: one pass of `rows` for a batch in which something has an entry; the test once for each gate.

use gx_prog::filter::{Filter, FilterCx, test};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_view::ce::part::Program;
use gx_view::chars;
use gx_view::derive::{Buffer, PullCx, Source};

use super::{asks, changed, made_ref_in};
use crate::chosen::{ENTERS_UNDER_LINK, ENTERS_WHEN_LINK, ENTRY_COPY_LINK};
use crate::replace::{ReplError, Rows};

/// The bit of a gate's `c` above the filter constant: it also enters tapped (CR 614.1d).
const TAPPED: u32 = 1 << 16;

/// The gate of object `me`: filter constant `f` of `routine`.
pub(crate) fn row(me: u32, (routine, f): (u16, u16), tapped: bool) -> Event {
    Event::new(K::LinkSet, 0)
        .with_a(me)
        .with_b(u32::from(ENTERS_WHEN_LINK) | u32::from(routine) << 16)
        .with_c(u32::from(f) | if tapped { TAPPED } else { 0 })
}

/// Whether `ev` is a gate.
#[inline]
pub(crate) fn is(ev: &Event) -> bool {
    ev.kind == K::LinkSet as u8 && ev.b as u16 == ENTERS_WHEN_LINK
}

/// The filter that gate `ev` names.
fn filter(prog: &dyn Program, ev: &Event) -> Option<Filter> {
    let r = (ev.b >> 16) as u16;
    let consts = (prog.spell_by_routine(r).map(|s| s.consts))
        .or_else(|| prog.ability_by_routine(r).map(|a| a.effect.consts))
        .or_else(|| prog.trigger_by_routine(r).map(|t| t.effect.consts))?;
    Filter::decode(consts.get(usize::from(ev.c() as u16)..)?)
}

/// Makes the test of every gate whose object has no copy to choose any more, or, `before` the entries of
/// the batch are staged, has none to be asked for: what fails goes, and so does the gate (CR 614.12, 616.1c).
#[inline]
pub(super) fn settle<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    before: bool,
) -> Result<(), ReplError>
where
    G::Derived: Buffer,
{
    if !rows.rows().iter().any(is) {
        return Ok(());
    }
    settle_slow(g, d, pcx, rows, before)
}

#[cold]
#[inline(never)]
fn settle_slow<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    before: bool,
) -> Result<(), ReplError>
where
    G::Derived: Buffer,
{
    let mut i = 0;
    while let Some(gate) = rows.rows().get(i).copied() {
        if !is(&gate) {
            i += 1;
            continue;
        }
        let mi = made_by(g, rows.rows(), i, gate.a);
        // Engine point (CR 616.1c, wrong): the test is made before the copy is chosen.
        if !gx_state::mutant::on("enters-when-before-the-copy")
            && (asks::marked(rows.rows(), gate.a, ENTRY_COPY_LINK)
                || asks::marked(rows.rows(), gate.a, ENTERS_UNDER_LINK)
                || before && mi.is_some_and(|mi| may_copy(g, pcx.prog, rows.rows(), mi)))
        {
            i += 1;
            continue;
        }
        let holds = match mi {
            Some(mi) => passes(g, d, pcx, rows.rows(), mi, &gate)?,
            None => false,
        };
        rows.remove(i);
        if holds {
            if let Some(mv) = mi.and_then(|mi| rows.ev.get_mut(mi))
                && gate.c() & TAPPED != 0
            {
                *mv = super::own::entered_tapped(mv);
            }
            continue;
        }
        while rows.rows().get(i).is_some_and(|r| guarded(r, gate.a)) {
            rows.remove(i);
        }
    }
    Ok(())
}

/// Whether `r`, behind a gate of `me`, is one of the rows it guards.
fn guarded(r: &Event, me: u32) -> bool {
    (r.kind == K::AddCounters as u8 && r.a == me) || (r.kind == K::CeAdd as u8 && changed::is(r))
}

/// Whether the object of the move at row `mi` may enter as a copy, which its controller is asked first.
fn may_copy<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    rows: &[Event],
    mi: usize,
) -> bool {
    rows.get(mi).is_some_and(|mv| {
        let own = super::own::entering_move(g, prog, rows, mv, true, false);
        super::own::asks_first(own.and_then(|(_, e)| e), mv)
    })
}

/// The row before `at` of the move that makes object `me`.
fn made_by<G: EmitStore + ?Sized>(g: &mut G, rows: &[Event], at: usize, me: u32) -> Option<usize> {
    (0..at).rev().find(|&j| {
        rows.get(j).is_some_and(|m| {
            m.kind == K::ZoneMove as u8
                && changed::move_slot(g, m)
                    .is_some_and(|si| made_ref_in(g.regions().slots, m, si) == me)
        })
    })
}

/// Whether the object of `gate`, which the move at row `mi` makes, passes its filter as it enters.
fn passes<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    mi: usize,
    gate: &Event,
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    // Engine point (CR 614.1c, wrong): the test is not made.
    if gx_state::mutant::on("enters-when-always") {
        return Ok(true);
    }
    let f = filter(pcx.prog, gate).ok_or(ReplError::Staging)?;
    enters_as(g, d, pcx, rows, (mi, gate.a), &f)
}

/// Whether the object `me` that the move at row `mi` makes passes `f` as it enters (CR 614.12).
pub(super) fn enters_as<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    (mi, me): (usize, u32),
    f: &Filter,
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    let mv = *rows.get(mi).ok_or(ReplError::Staging)?;
    let Some(si) = changed::move_slot(g, &mv) else {
        return Ok(false);
    };
    // Engine point (CR 614.12, wrong): the card is read as it is printed.
    let printed = gx_state::mutant::on("enters-when-reads-printed");
    let Some(ent) = changed::as_it_enters(g, d, pcx, rows, (si, &mv), printed)? else {
        return Ok(false);
    };
    let cx = FilterCx {
        controller: ent.controller(),
        ..FilterCx::default()
    };
    let e = ent.entry(pcx.prog);
    let mut as_there = chars::candidate(pcx.prog, &e, me, f, None);
    as_there.desig |= ent.desig();
    chars::fill_family(
        &mut as_there,
        f,
        (&[][..], &*g.regions().patches),
        pcx.prog,
        &e,
    ); // CR 107.3: {X} in its cost
    Ok(test(f, &as_there, &cx))
}
