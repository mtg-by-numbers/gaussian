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
//!
//! A trigger on such a tap that is no mana ability (it has a target or adds no mana, CR 605.1b) is a row on the
//! activation of an ability of the sort [`TAPPED_FOR_MANA`] and goes on the stack. [`heard`] observes it as the mana
//! ability ends, if that made mana. For a source that leaves for its own mana [`leaves`] pends it just before, so the
//! row keeps what the source was, and [`heard`] takes it back when no mana was made.

use gx_prog::rare;
use gx_prog::spell::On;
use gx_prog::spell::ability_sort::{MANA, TAPPED_FOR_MANA};
use gx_state::event::emit::{kind_of, trig_put};
use gx_state::event::{EmitError, EmitStore, Event, EventKind as K, bucket, emit, emit_control};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::{ObjRef, resolve};
use gx_state::zone::{self, ZoneClass};
use gx_view::derive::{Buffer, Program, PullCx, Source, ViewId};
use gx_view::sba_cand::counter;
use gx_view::trig_index;

use super::{Match, Matches, TrigError, activated, bits, door, group};
use crate::control::activate::{ManaSource, hears, mana_source, mana_sources, tapped_source};
use crate::control::{Ctx, GameStore, StepError};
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
    rare & rare::MANA_TRIGGER != 0
        && tapped_source(g, prog).is_some_and(|(_, src)| moved(rows, src).is_some())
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

/// The row that moves the source `src` of the mana ability on top.
fn moved(rows: &[Event], src: ObjRef) -> Option<u16> {
    let moves = |ev: &Event| kind_of(ev.kind) == Some(K::ZoneMove) && ev.a == src.to_u32();
    rows.iter().position(moves).map(|i| i as u16)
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
    let Some((seat, src)) = tapped_source(g, prog) else {
        return Ok(());
    };
    let Some(row) = moved(rows, src) else {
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

/// Pends in `batch` the triggers with no mana ability of their own that hear the source of a mana ability which
/// `rows` are about to take away: those that hear the tap for mana of the one on top, with `{T}` in its cost, and
/// those that hear the activation (CR 602.2) of any on the control stack. One below the top loses its source to
/// the cost of another that pays for it (CR 602.2b, 605.3a).
#[cold]
#[inline(never)]
pub(crate) fn leaves<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    batch: u16,
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    let gone = |m: &ManaSource| moved(rows, m.src).is_some();
    if !mana_sources(g, pcx.prog).any(|(_, m)| gone(&m)) {
        return Ok(());
    }
    let top = mana_source(g, pcx.prog).filter(gone);
    // Engine point (CR 113.7a): wrong, a source paid for its own mana is not heard.
    if gx_state::mutant::on("tapped-for-mana-forgets-a-source-that-left") {
        return Ok(());
    }
    pcx.pull(&*g, d, ViewId::Chars).map_err(TrigError::Derive)?;
    if let Some(m) = top.filter(|m| m.taps) {
        let ev = activated::row((m.src.to_u32(), 0), m.seat, TAPPED_FOR_MANA | MANA);
        door::observe_act::<J, L, G>((&mut *g, &mut *d, &mut *log), pcx, ev, batch)?;
    }
    // Engine point (CR 602.2, 113.7a): wrong, an activation whose cost took its source is not heard.
    if gx_state::mutant::on("activation-forgets-a-source-that-left") {
        return Ok(());
    }
    // Engine point (CR 602.2b): wrong, only the ability on top is asked.
    let all = !gx_state::mutant::on("activation-of-the-top-ability-alone");
    for n in 0.. {
        let next = mana_sources(g, pcx.prog)
            .take(if all { usize::MAX } else { 1 })
            .filter(|(_, m)| gone(m))
            .nth(n);
        let Some((_, m)) = next else {
            break;
        };
        let sort = pcx.prog.ability_sort(m.routine) | MANA;
        let ev = activated::row((m.src.to_u32(), 0), m.seat, sort);
        door::observe_act::<J, L, G>((&mut *g, &mut *d, &mut *log), pcx, ev, batch)?;
    }
    Ok(())
}

/// Observes that `seat` tapped `src` for mana as the mana ability ends (CR 106.12a), when it `made` some; a source
/// that has left was heard as it did ([`leaves`]).
pub(crate) fn heard<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    src: ObjRef,
    seat: u8,
    made: bool,
) -> Result<(), StepError> {
    if cx.env.derive.prog.rare() & rare::ACTIVATED == 0 {
        return Ok(());
    }
    // Engine point (CR 106.12a): wrong, a tap that made no mana is heard too.
    let made = made || gx_state::mutant::on("tapped-for-mana-that-made-none");
    match resolve(cx.g.regions().slots, src) {
        None if !made => return taken_back(cx, src),
        Some(_) if made => {}
        _ => return Ok(()),
    }
    let row = activated::row((src.to_u32(), 0), seat, TAPPED_FOR_MANA | MANA);
    activated::observe(cx, row)
}

/// Drops the rows that [`leaves`] pended for `src`, now gone, since its mana ability made no mana.
#[cold]
#[inline(never)]
fn taken_back<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    src: ObjRef,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    for i in 0..cx.g.regions().pending.len() {
        let r = cx.g.regions();
        let free = r
            .pending_free
            .get(i / 32)
            .is_none_or(|w| w & (1 << (i % 32)) != 0);
        let tapped = r.pending.get(i).is_some_and(|p| {
            !free
                && p.subject == src.to_u32()
                && prog
                    .trigger_by_routine(p.ability)
                    .is_some_and(|t| t.on == On::Activated(TAPPED_FOR_MANA | MANA))
        });
        if tapped {
            let batch = cx.batch()?;
            let ev = Event::new(K::TriggerPut, batch)
                .with_c(i as u32)
                .with_cause(trig_put::DROP);
            emit_control::<J, L, G>(cx.g, cx.d, cx.log, &ev, &[])?;
        }
    }
    Ok(())
}
