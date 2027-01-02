//! The count a look-back match carries to resolution (08 "Observe"; CR
//! 603.10a, 702.43a).
//!
//! A compiled trigger of the source's own leaving the battlefield ("when
//! this dies, ... for each +1/+1 counter on this") reads the counters the
//! source had as it last existed. Phase 2 matches the event before its batch
//! is written, so the moving slot still holds its cells; the move clears
//! them (CR 400.7, 122.2). The count is taken here, kept in the match, and
//! written into the pending row's amount, which resolution hands the routine
//! as `ctx.event_n` (`control::resolve`). `gx-compile` reads it only on such a
//! row (`routine::counters_lki`). The match of a card discarded to be cycled
//! carries the X of that ability (CR 107.3a), which its trigger reads; the amount
//! any other `ZoneMove` match carries is never read.
//!
//! Cost: one kind compare and one source compare per phase-2 match; a slot
//! lookup and a walk of its counter cells only for a program trigger of its
//! own source's move. A card discarded for a cycling cost costs one flag test more.

use gx_prog::filter as pf;
use gx_state::event::emit::CYCLED;
use gx_state::event::{EmitStore, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::store::d08_triggers::TrigEntry;
use gx_state::zone::Cause;
use gx_view::chars;
use gx_view::derive::{Buffer, Program, Source};
use gx_view::sba_cand::counter::PLUS_ONE;
use gx_view::sba_cand::counters_in;
use gx_view::trig_index::{ABILITY_RECORD, filter};

use super::Seen;

/// The +1/+1 counters the source of program entry `e` had as its own move
/// `at` occurs (CR 603.10a), saturated to the pending row's two bytes; 0 for
/// any other match. Engine point: the count reads as 0.
fn amount<G: EmitStore + ?Sized>(g: &mut G, e: &TrigEntry, at: &Seen<'_>, back: bool) -> u16 {
    let cycled = !back
        && at.ev.flags() & CYCLED != 0
        && at.ev.cause == Cause::Discard as u8
        && at.ev.kind == K::ZoneMove as u8;
    if cycled {
        return cycled_x(g);
    }
    if !back && at.ev.kind == K::TurnFaceUp as u8 {
        return turned_up_x(g);
    }
    if !own_move(e, at) {
        return 0;
    }
    if back { counters(g, at) } else { cast_x(g, at) }
}

/// The number the pending trigger of entry `e` carries: instant/sorcery casts before the spell
/// (`+ 1`), what was [`attached`], the count of [`crowned_before`], else [`amount`].
pub(super) fn number<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    (g, d, prog): (&mut G, &D, &dyn Program),
    e: &TrigEntry,
    at: &Seen<'_>,
    (ctl, back): (u8, bool),
) -> u16 {
    if !back
        && at.ev.kind == K::CastCommitted as u8
        && e.subject_filter & filter::PROGRAM != 0
        && let Some(n) = cast_instants_before(g, prog, e, ctl)
    {
        return n;
    }
    attached((g, d, prog), e, at, (ctl, back))
        .or_else(|| own_move(e, at).then(|| crowned_before(g, prog, e, ctl))?)
        .unwrap_or_else(|| amount(g, e, at, back))
}

/// How often an opponent of `ctl` became the monarch this turn before the own move of entry `e`'s source, for
/// a row that asks whether one has since (CR 610.3b); `None` for any other.
fn crowned_before<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    e: &TrigEntry,
    ctl: u8,
) -> Option<u16> {
    use gx_prog::op::{Arg, Instr, Opcode};
    use gx_prog::spell::tally::{WATCH_FROM, edge::OPPONENT_CROWNED};
    let k = (prog.history_watches().iter()).position(|w| w.edge == OPPONENT_CROWNED)?;
    let id = WATCH_FROM + k as u16;
    let row = prog.trigger_by_routine(e.ability & !ABILITY_RECORD)?;
    let asks = |i: Instr| i.op == Opcode::GetTally && i.args[2] == Arg::Imm(id);
    let mut ops = row.effect.ops.iter().filter_map(|o| Instr::decode(*o).ok());
    let n = g.regions().history.get(usize::from(ctl))?;
    n.get(usize::from(id)).copied().filter(|_| ops.any(asks))
}

/// For an `On::Cast` row with [`gx_prog::spell::this::INSTANT_SORCERY_BEFORE`], returns
/// `1 + count` of instant/sorcery spells cast before this spell this turn (all players, or `ctl`
/// alone when `this::SPELL_X` is also set; CR 601.2i, 608.2h). Adding 1 lets `0` stay "unset"
/// even when zero spells were cast before this one.
#[cold]
#[inline(never)]
fn cast_instants_before<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    e: &TrigEntry,
    ctl: u8,
) -> Option<u16> {
    use gx_prog::spell::{On, tally, this};
    let t = prog.trigger_by_routine(e.ability & !ABILITY_RECORD)?;
    let is_before = t.on == On::Cast
        && t.this & this::INSTANT_SORCERY_BEFORE != 0
        && t.this & this::SPELL_SOURCE == 0
        && t.this & this::RELATION_MASK != this::SOURCE;
    if !is_before {
        return None;
    }
    let col = usize::from(tally::INSTANT_SORCERY_SPELLS_CAST);
    let total: usize = if t.this & this::SPELL_X != 0 {
        usize::from(
            g.regions()
                .history
                .get(usize::from(ctl))
                .and_then(|r| r.get(col))
                .copied()
                .unwrap_or(0),
        )
    } else {
        g.regions()
            .history
            .iter()
            .map(|r| usize::from(r.get(col).copied().unwrap_or(0)))
            .sum()
    };
    let before = total.saturating_sub(1);
    Some(u16::try_from(before).unwrap_or(u16::MAX - 1) + 1)
}

/// How many permanents that pass the filter of entry `e`'s row were attached to the creature whose
/// death `at` is (CR 603.10a), saturated to the pending row's two bytes; `None` for a row that does not
/// count them, or outside the phase that looks back (`back`). The batch is not written yet, so each stands as it was just before, under the player who
/// controlled it, whatever becomes of it. A program with no such row pays one test of its table word.
#[inline]
fn attached<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    (g, d, prog): (&mut G, &D, &dyn Program),
    e: &TrigEntry,
    at: &Seen<'_>,
    (ctl, back): (u8, bool),
) -> Option<u16> {
    use gx_prog::side::{TRIGGER_OTHER, flag};
    let left = back && at.ev.kind == K::ZoneMove as u8;
    (left
        && prog.side_flags() & flag(TRIGGER_OTHER) != 0
        && e.subject_filter & filter::PROGRAM != 0)
        .then(|| were_attached((g, d, prog), e, at, ctl))?
}

/// [`attached`] in a program with such a table.
#[cold]
#[inline(never)]
fn were_attached<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    (g, d, prog): (&mut G, &D, &dyn Program),
    e: &TrigEntry,
    at: &Seen<'_>,
    ctl: u8,
) -> Option<u16> {
    use gx_prog::side::{TRIGGER_OTHER, key};
    let id = e.ability & !ABILITY_RECORD;
    let row = prog.trigger_by_routine(id)?;
    let f = (row.on == gx_prog::spell::On::Die)
        .then(|| prog.side_filter(TRIGGER_OTHER, key(id, 0, 0)))??;
    let v = d.view();
    let r = g.regions();
    let cx = pf::FilterCx {
        controller: ctl,
        source: e.source,
        ..pf::FilterCx::default()
    };
    // Engine points (CR 109.4, 603.10a): wrong, whoever controlled them, or one at most.
    let anyone = gx_state::mutant::on("attached-count-asks-nothing");
    let n = (r.slots.iter().enumerate())
        .filter(|(_, s)| s.attached == at.subject)
        .filter(|(si, s)| {
            chars::get(&v, *si).is_some_and(|ch| {
                let me = ObjRef {
                    slot: *si as u16,
                    incarnation: s.incarnation,
                };
                let c = chars::candidate(prog, &ch, me.to_u32(), f, Some(s));
                anyone || pf::test(f, &c, &cx)
            })
        })
        .count();
    let n = if gx_state::mutant::on("attached-count-is-one") {
        n.min(1)
    } else {
        n
    };
    Some(u16::try_from(n).unwrap_or(u16::MAX))
}

/// Whether `at` is the move of program entry `e`'s own source: what both counts are about.
#[inline]
fn own_move(e: &TrigEntry, at: &Seen<'_>) -> bool {
    at.ev.kind == K::ZoneMove as u8
        && e.subject_filter & filter::PROGRAM != 0
        && at.subject == e.source
}

/// The +1/+1 counters of [`amount`], out of line: few entries hear their own source leave.
#[inline(never)]
fn counters<G: EmitStore + ?Sized>(g: &mut G, at: &Seen<'_>) -> u16 {
    if gx_state::mutant::on("dies-counters-read-zero") {
        return 0;
    }
    let r = g.regions();
    let n = gx_state::store::resolve(r.slots, ObjRef::from_u32(at.subject))
        .and_then(|si| r.slots.get(usize::from(si)))
        .map_or(0, |s| counters_in(r.counter_spill, s, PLUS_ONE));
    u16::try_from(n).unwrap_or(u16::MAX)
}

/// The X paid in the morph/disguise cost that turned this permanent face up
/// (CR 107.3, 702.37e), kept in the pending row's amount; 0 when turned face
/// up by an effect without paying a morph cost. Engine point: reads as 0.
#[cold]
#[inline(never)]
fn turned_up_x<G: EmitStore + ?Sized>(g: &mut G) -> u16 {
    if gx_state::mutant::on("morph-x-reads-zero") {
        0
    } else {
        crate::control::activate::x_of_turn_up(g)
    }
}

/// The X announced for the cycling ability whose cost the card is discarded for (CR 107.3a, 702.29c),
/// kept in the pending row's amount: the ability on the stack still reads it when the cycling ability is
/// countered or has resolved. Engine point: it reads as 0.
#[cold]
#[inline(never)]
fn cycled_x<G: EmitStore + ?Sized>(g: &mut G) -> u16 {
    match gx_state::mutant::on("cycled-x-reads-zero") {
        true => 0,
        false => crate::control::activate::x_of_cost_paid(g),
    }
}

/// The X the source was cast with as its own enters trigger matches (CR 107.3m,
/// 113.7a): kept in the pending row's amount, so the ability on the stack still
/// reads it when its source is gone by resolution (`ctx.x`, `control::resolve`).
/// `gx-compile` lets only that row read X. Out of line, as [`counters`] is.
#[inline(never)]
fn cast_x<G: EmitStore + ?Sized>(g: &mut G, at: &Seen<'_>) -> u16 {
    u16::try_from(super::cond::source_cast_x(g, at.subject)).unwrap_or(0)
}
