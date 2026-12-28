//! `gx-core::trigger::tapped`: the "tapped for mana" rows that hear a source which leaves for its own mana, and
//! the notes that answer "for the first time each turn" of a permanent ([`mark`]).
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
use gx_view::sba_cand::counter;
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

/// What `ev` does to its permanent that a program with the parts `asked` ([`rare::FIRST_TAP`],
/// [`rare::FIRST_COUNTER`]) asks the first time of (CR 603.2): it becomes tapped (CR 701.26a), or counters are
/// put on it, those it enters with too (CR 122.6, 122.6a).
fn done_by(ev: &Event, asked: u32) -> u16 {
    match kind_of(ev.kind) {
        // Engine point (CR 603.2): wrong, no tap is remembered.
        Some(K::Tap) if asked & rare::FIRST_TAP != 0 => {
            u16::from(!gx_state::mutant::on("tapped-turn-not-written")) * done::TAPPED
        }
        // Engine point (CR 603.2): wrong, no counter is remembered.
        Some(K::AddCounters)
            if asked & rare::FIRST_COUNTER != 0
                && ev.c() >> 8 != 0
                && !gx_state::mutant::on("first-counter-not-written") =>
        {
            done::GOT_COUNTER
                | match (ev.c() & 0xFF) as u8 {
                    counter::PLUS_ONE => done::GOT_PLUS_ONE,
                    counter::CHARGE => done::GOT_CHARGE,
                    // Engine point (CR 122.1): wrong, any counter counts as each kind.
                    _ if gx_state::mutant::on("first-counter-of-any-kind") => {
                        done::GOT_PLUS_ONE | done::GOT_CHARGE
                    }
                    _ => 0,
                }
        }
        _ => 0,
    }
}

/// Notes on each permanent what `rows`, now written as `batch`, did to it this turn ([`done_by`]), whether or
/// not anything asks yet. The rows are heard before, so a permanent without the mark was heard for the first
/// time. The mark ends with the turn or with the object.
///
/// Known limit: the marks of a permanent are one row of the link table, which holds 320. In a game with such
/// a card an action that needs more is refused with `CapacityExceeded`.
#[cold]
#[inline(never)]
pub(crate) fn mark<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    (rows, batch): (&[Event], u16),
    asked: u32,
) -> Result<(), EmitError> {
    for ev in rows {
        let bits = done_by(ev, asked);
        if bits == 0 {
            continue;
        }
        let there = {
            let r = g.regions();
            resolve(r.slots, ObjRef::from_u32(ev.a))
                .and_then(|i| r.slots.get(usize::from(i)))
                .is_some_and(|s| s.zone == zone::battlefield(r.n))
        };
        if !there {
            continue;
        }
        let Some(mut set) = done::add(g, ev.a, bits) else {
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
