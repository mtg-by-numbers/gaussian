//! `gx-core::replace::then_from`: a prevention of all the damage a source you
//! control would deal to an opponent, after which each opponent of the
//! controller mills, or the controller creates tokens, by the amount prevented
//! (CR 615.1, 615.5, 701.17a, 111.2).
//!
//! The entry is a `PREVENT` whose argument is `OPP_MILL + n` or `TOKENS + i`
//! (`gx-compile::replace::from`). [`super::rewrite`] only marks the damage as
//! prevented; [`after`] then turns the damage row into the rows of what
//! follows, so the prevention and its effect are one modified event, not a
//! trigger. The entry's controller (not the damaged player) is who the rider
//! is for; one who has left the game gets none (CR 800.4b). Damage that can't
//! be prevented is never prevented, so nothing follows it (CR 615.12).

use super::then::top_rows;
use super::{Affected, Event, K, ReplEntry, ReplError, Rows, affected, amount, controller_of};
use super::{slot_of, tokens};
use gx_state::event::EmitStore;
use gx_state::event::emit::CREATE_TOKEN;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::Program;
use gx_view::derive::{Source, View};
use gx_view::repl_index::routine::{self, OPP_MILL, TOKENS, TOKENS_END};

/// Whether `id` is a prevention of all the damage with one of these riders.
pub(super) const fn is_from(id: u16) -> bool {
    let a = routine::arg(id);
    routine::form(id) == routine::PREVENT
        && ((a > OPP_MILL && a < OPP_MILL + 10) || (a >= TOKENS && a < TOKENS_END))
}

/// After entry `e` applied to damage row `at`: the damage is gone and the
/// rider's rows take its place.
#[cold]
#[inline(never)]
pub(super) fn after<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    rows: &mut Rows<'_>,
    at: usize,
    e: &ReplEntry,
) -> Result<(), ReplError> {
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    if ev.event_kind() != Some(K::DamageDealt) {
        return Ok(());
    }
    // CR 615.12: damage that can't be prevented stays.
    let Some(at) = super::then::place(rows, at, routine::that_many(e.routine))? else {
        return Ok(());
    };
    let n = amount(&ev);
    let seat = controller_of(g, ch, e.source).filter(|&s| !crate::exec::each::left(g, s));
    // Engine point (CR 615.5, wrong): the rider is left out.
    let (Some(seat), true) = (
        seat,
        n != 0 && !gx_state::mutant::on("prevention-from-dropped"),
    ) else {
        rows.remove(at);
        return Ok(());
    };
    let arg = routine::arg(e.routine);
    if arg < TOKENS_END {
        rows.remove(at);
        return make_tokens(g, (prog, ch), rows, (at, &ev), (e, seat, n));
    }
    let k = mills(g, rows, (at, &ev), (seat, n, arg - OPP_MILL))?;
    if k == 0 {
        rows.remove(at);
    }
    Ok(())
}

/// The mills of `times` times `n` cards by each opponent of `seat`: rows
/// `0..`; returns how many were staged.
fn mills<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    (at, ev): (usize, &Event),
    (seat, n, times): (u8, u32, u16),
) -> Result<usize, ReplError> {
    // Engine point (CR 615.5, wrong): only the damaged opponent mills.
    let only = gx_state::mutant::on("prevention-from-damaged-only");
    let hit = match affected(ev) {
        Affected::Seat(s) => Some(s),
        _ => None,
    };
    let count = crate::exec::mill_asked(n.saturating_mul(u32::from(times)) as usize);
    let mut k = 0;
    for s in 0..g.regions().n as u8 {
        if s == seat || crate::exec::each::left(g, s) || (only && Some(s) != hit) {
            continue;
        }
        let from = k;
        k = top_rows(g, rows, (at, ev.batch), (s, count, false), k)?;
        // A player who leaves is dealt no damage, so nobody mills for it (CR 614.6, 800.4a).
        if let Some(hit) = hit {
            let lib = (hit, zone::library(usize::from(s)), count - (k - from));
            super::milled::note(g, rows, (at + from, at + k), lib);
        }
    }
    Ok(k)
}

/// The creation of `n` tokens of the rider face the entry names, for `seat`, in place of the damage
/// that was row `at`. They join those made for other damage prevented at the same time
/// ([`super::rider::join`]).
fn make_tokens<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    (prog, ch): (&dyn Program, &View<'_>),
    rows: &mut Rows<'_>,
    (at, ev): (usize, &Event),
    (e, seat, n): (&ReplEntry, u8, u32),
) -> Result<(), ReplError> {
    let rider = routine::arg(e.routine) - TOKENS;
    let token =
        slot_of(g, e.source).map_or(0, |si| super::rider::token_of(g, prog, ch, (e, si), rider));
    if token == 0 {
        return Ok(());
    }
    // Engine point (CR 615.5, wrong): one token however much was prevented.
    let n = if gx_state::mutant::on("prevention-from-token-once") {
        1
    } else {
        n
    };
    let dest = pack_dest(zone::battlefield(g.regions().n), Pos::Top);
    for _ in 0..n {
        let slot = tokens::fresh_slot(g, rows, *ev)?.a & 0xFFFF;
        let make = Event::zone_move(ev.batch, slot | u32::from(token) << 16, dest, Cause::Create)
            .with_b(u32::from(token) | u32::from(seat) << 24)
            .with_flags(CREATE_TOKEN);
        // A player who leaves is dealt no damage, so nothing is made for it (CR 614.6, 800.4a).
        let make = match affected(ev) {
            Affected::Seat(to) => super::rider::for_damage(make, to),
            _ => make,
        };
        super::rider::join(g, rows, at, make)?;
    }
    Ok(())
}
