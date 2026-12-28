//! `gx-core::trigger::tapped`: the "tapped for mana" rows that hear a source which leaves for its own mana.
//!
//! Such a row triggers when the mana ability resolves (CR 106.12a). A source that its own cost gives up is
//! gone by then, so what the row asks of it is asked of it as it last was (CR 113.7a, 608.2h): here, in phase
//! 2 of the batch that takes it away. A row that hears it is pended with the image of the source, flagged
//! [`group::MANA_NOW`] as a "sacrifice" row marked `FOR_MANA` is, and
//! [`crate::control::activate::hears`] reads it as the ability resolves.
//!
//! Cost: one bit of the rare-parts word a batch in a game with no triggered mana ability (`rare::MANA_TRIGGER`).

use gx_prog::rare;
use gx_state::event::emit::kind_of;
use gx_state::event::{EmitError, EmitStore, Event, EventKind as K, bucket, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::{ObjRef, resolve};
use gx_state::zone::{self, ZoneClass};
use gx_view::derive::{Buffer, Program};
use gx_view::trig_index;

use super::{Match, Matches, TrigError, bits, group};
use crate::control::activate::{hears, tapped_source};
use crate::marks::done;

/// Whether a row of the batch moves the source of the mana ability on top, when `{T}` is in its cost. `rare` is
/// the program's word of rare parts.
#[inline]
pub(crate) fn any<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    rows: &[Event],
    rare: u32,
) -> bool {
    rare & rare::MANA_TRIGGER != 0 && source(g, prog, rows).is_some()
}

/// Notes on each permanent that `rows`, now written as `batch`, tapped that it became tapped this turn (CR
/// 603.2, 701.26a), whether or not anything asks yet: only in a program with [`rare::FIRST_TAP`]. The rows
/// are heard before, so a permanent without the mark was heard for the first time. The mark ends with the
/// turn or with the object.
///
/// Known limit: each mark is a row of the link table, which holds 320. A game with such a card stops with
/// `CapacityExceeded` when more permanents than that become tapped in one turn (300 are fine).
#[cold]
#[inline(never)]
pub(crate) fn mark<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    rows: &[Event],
    batch: u16,
) -> Result<(), EmitError> {
    // Engine point (CR 603.2): wrong, no tap is remembered.
    if gx_state::mutant::on("tapped-turn-not-written") {
        return Ok(());
    }
    for ev in rows.iter().filter(|e| kind_of(e.kind) == Some(K::Tap)) {
        let there = {
            let r = g.regions();
            resolve(r.slots, ObjRef::from_u32(ev.a))
                .and_then(|i| r.slots.get(usize::from(i)))
                .is_some_and(|s| s.zone == zone::battlefield(r.n))
        };
        if !there {
            continue;
        }
        let Some(mut set) = done::add(g, ev.a, done::TAPPED) else {
            continue;
        };
        set.batch = batch;
        emit::<J, L, G>(g, d, log, &set, &[])?;
    }
    Ok(())
}

/// The row that moves the source, who tapped it for mana, and what it was.
#[cold]
#[inline(never)]
fn source<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    rows: &[Event],
) -> Option<(u16, u8, ObjRef)> {
    let (seat, src) = tapped_source(g, prog)?;
    let moves = |ev: &Event| kind_of(ev.kind) == Some(K::ZoneMove) && ev.a == src.to_u32();
    Some((rows.iter().position(moves)? as u16, seat, src))
}

/// Phase 2: a match for each "tapped for mana" row that hears the source, whatever mana it makes.
#[cold]
#[inline(never)]
pub(crate) fn hear<G: EmitStore, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    rows: &[Event],
    out: &mut Matches<'_>,
) -> Result<(), TrigError> {
    let Some((row, seat, src)) = source(g, prog, rows) else {
        return Ok(());
    };
    let idx = trig_index::read(d).map_err(TrigError::Derive)?;
    let from = out
        .before()
        .get(usize::from(row))
        .map_or(zone::NONE, |b| b.zone());
    for i in bits(&idx.bucket(bucket::id(K::Tap, ZoneClass::Enter))) {
        let e = idx.entry(i);
        let Some((_, ctl, _)) = hears(g, d, prog, &e, (seat, src, true), u8::MAX) else {
            continue;
        };
        out.push(Match {
            entry: i as u16,
            row,
            from,
            ctl: ctl | group::MANA_NOW,
            subject: src.to_u32(),
            amount: 0,
        })?;
    }
    Ok(())
}
