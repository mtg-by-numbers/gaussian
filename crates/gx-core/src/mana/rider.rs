//! `gx-core::mana::rider`: rider mana units (class byte >= 128; CR 106.6,
//! 601.2h, 400.7, 611.2c, 702.10, 205.3).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! Cost: one class test per spent cell when no rider unit was spent; one
//! links-pool emptiness check per entering permanent when no link row is live;
//! no allocation, no `Program` method.

pub use gx_prog::mana_rider::{
    RIDER, ROW_MASK, Row, class, is_rider, persists, persists_combat, persists_turn, row_of,
};

use gx_prog::filter::{ObjectSubtypes, object_subtypes};
use gx_prog::mana_only::FIRST;
use gx_prog::mana_rider::{self as table, gives};
use gx_prog::subtype_kinds::ty;
use gx_state::event::emit::{CE_ADD_KEEP_TS, RECORD_WORDS, cast_as, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::{ObjRef, d06_layers::CeRecord};
use gx_state::zone::{self, status};
use gx_view::ce::{BUILTIN_RIOT_HASTE_ROUTINE, part::layer};
use gx_view::derive::{Buffer, ViewId};

use crate::control::{Ctx, GameStore, StepError};
use crate::marks::{link, used_rows};

/// `MANA_RIDER` link bit 0: grant haste until end of turn.
pub const GRANT_EOT: u16 = 1 << 0;
/// `MANA_RIDER` link bit 1: grant haste while on the battlefield.
pub const GRANT_INDEF: u16 = 1 << 1;

/// Records any mana spent that does something to its spell, on spell `o` from `cells`/`take` (CR 106.6, 601.2h).
#[inline]
pub(crate) fn record_spent<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    cells: &[u32; mana::CELLS],
    take: &[u16; mana::CELLS],
) -> Result<(), StepError> {
    // The rows of the two tables of what mana does or pays: classes `FIRST` to 125 of the riders.
    // The class byte of mana of a chosen creature type is no row: the slow part finds its row, if it has one.
    let any = (cells.iter().zip(take)).any(|(&c, &n)| {
        let key = mana::key_of(c);
        n > 0
            && ((FIRST..table::PERSIST_COMBAT_CLASS).contains(&mana::class(key))
                || mana::of_type(mana::attr(key)))
    });
    if any {
        record_spent_slow(cx, o, cells, take)?;
    }
    Ok(())
}

/// Writes link mark `(id, value)` on spell `o` (`LINK_BY_VALUE`: one row for each value).
fn mark<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    (id, value): (u16, u16),
) -> Result<(), StepError> {
    let b = cx.batch()?;
    let ev = Event::new(K::LinkSet, b)
        .with_a(o.to_u32())
        .with_b(u32::from(id) | u32::from(value) << 16)
        .with_cause(gx_state::event::emit::LINK_BY_VALUE);
    cx.emit_with(&ev, &[])?;
    Ok(())
}

/// The spell `o` was cast by a permission that gives it haste until end of turn (CR 611.2c): the
/// mark mana that gives the same writes.
#[cold]
#[inline(never)]
pub(crate) fn gains_haste<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> Result<(), StepError> {
    // Engine point (CR 611.2c): wrong, the haste of the permission is forgotten.
    if gx_state::mutant::on("top-haste-ignored") {
        return Ok(());
    }
    mark(cx, o, (link::MANA_RIDER, GRANT_EOT))
}

/// Whether some mana of the program makes a spell it is spent on one that can't be countered (CR 101.2).
pub(crate) fn shields(prog: &dyn gx_view::ce::part::Program) -> bool {
    (prog.mana_riders().iter()).any(|r| r.gives == gives::CANT_BE_COUNTERED)
        || (prog.mana_only().iter()).any(|r| r.gives == gives::CANT_BE_COUNTERED)
        || (prog.typed_mana().iter()).any(|r| r.of_type.gives == gives::CANT_BE_COUNTERED)
}

/// Whether mana that may pay for some spells alone was spent, and makes such a spell one that can't be countered
/// (CR 101.2, 106.6; `gx_prog::mana_only::Row::gives`).
fn only_shields(
    prog: &dyn gx_view::ce::part::Program,
    cells: &[u32; mana::CELLS],
    take: &[u16; mana::CELLS],
) -> bool {
    let rows = prog.mana_only();
    let row = |key| {
        // The class byte of mana of a chosen creature type is that type, and its row is told apart.
        if mana::of_type(mana::attr(key)) {
            let k = mana::typed_row(mana::attr(key))?;
            return prog.typed_mana().get(usize::from(k)).map(|r| &r.of_type);
        }
        rows.get(usize::from(mana::class(key).checked_sub(FIRST)?))
    };
    let mut spent = cells.iter().zip(take).filter(|(_, n)| **n > 0);
    spent.any(|(&c, _)| row(mana::key_of(c)).is_some_and(|r| r.gives == gives::CANT_BE_COUNTERED))
}

/// The units spent of each row of the table in `cells` taking `take`.
fn units_by_row(cells: &[u32; mana::CELLS], take: &[u16; mana::CELLS]) -> [u16; table::ROWS] {
    let mut spent = [0u16; table::ROWS];
    for (&c, &n) in cells.iter().zip(take) {
        if let Some(r) = (n > 0)
            .then(|| row_of(super::typed::kind(mana::key_of(c))))
            .flatten()
            && let Some(x) = spent.get_mut(usize::from(r))
        {
            *x = x.saturating_add(n);
        }
    }
    spent
}

#[cold]
#[inline(never)]
fn record_spent_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    cells: &[u32; mana::CELLS],
    take: &[u16; mana::CELLS],
) -> Result<(), StepError> {
    if gx_state::mutant::on("mana-rider-ignored") {
        return Ok(());
    }
    // Engine point (CR 106.6): wrong, mana limited to some spells gives them nothing.
    if only_shields(cx.env.derive.prog, cells, take)
        && !gx_state::mutant::on("mana-row-gives-nothing")
    {
        mark(cx, o, (link::SPELL_UNCOUNTERABLE, 1))?;
    }
    let rows = cx.env.derive.prog.mana_riders();
    let spent = units_by_row(cells, take);
    cx.pull(ViewId::Chars)?;
    let any_spell = gx_state::mutant::on("mana-rider-any-spell");
    let any_triggers = gx_state::mutant::on("mana-rider-any-spell-triggers");
    let mut haste = 0u16;
    for (r, &n) in spent.iter().enumerate().filter(|(_, n)| **n > 0) {
        let Some(row) = rows.get(r).filter(|row| row.acts()) else {
            continue;
        };
        let wrong = any_spell && row.gives != gives::NONE || any_triggers && row.routine != 0;
        let ok = match &row.spells {
            Some(f) => crate::control::admit::spell_passes(cx, o, f),
            None => shares_commander(cx, o)?,
        };
        if !ok && !wrong {
            continue;
        }
        match row.gives {
            gives::HASTE_EOT => haste |= GRANT_EOT,
            gives::HASTE_INDEF => haste |= GRANT_INDEF,
            gives::COUNTER => plus(cx, o, n)?,
            gives::CANT_BE_COUNTERED => mark(cx, o, (link::SPELL_UNCOUNTERABLE, 1))?,
            _ => {}
        }
        if row.routine != 0 || row.gives == gives::COUNTER_PER_CAST {
            // Read as the spell becomes cast ([`triggers`]).
            mark(cx, o, (link::MANA_WHEN_SPENT, r as u16 | n.min(255) << 8))?;
        }
    }
    if haste != 0 {
        mark(cx, o, (link::MANA_RIDER, haste))?;
    }
    Ok(())
}

/// `n` more +1/+1 counters for the spell `o` to enter with, added to what effects gave it (CR 614.1c, 122.6).
fn plus<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    n: u16,
) -> Result<(), StepError> {
    // Engine point (CR 614.1c): wrong, one counter however many units.
    let n = if gx_state::mutant::on("mana-counter-once") {
        n.min(1)
    } else {
        n
    };
    let had = crate::act::entering::spell_fact::given(&cx.g.regions(), o.to_u32())
        .find(|(k, _)| k.link == link::ENTERS_WITH_PLUS)
        .map_or(0, |(_, n)| n);
    let sum = u32::from(had.saturating_add(n));
    let b = cx.batch()?;
    let ev = Event::new(K::LinkSet, b)
        .with_a(o.to_u32())
        .with_b(u32::from(link::ENTERS_WITH_PLUS) | sum << 16);
    cx.emit_with(&ev, &[])?;
    Ok(())
}

/// Whether a creature spell with the creature types `subs` (every one when `all`,
/// CR 702.73a) shares a creature type with a commander `seat` owns, wherever each is
/// (CR 903.3, 205.3m), with the types it has there (CR 613.1), a face-down one with none of
/// its own (CR 708.2). Any one commander is enough.
fn shares_commander<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> Result<bool, StepError> {
    use gx_state::event::emit::commander;
    let prog = cx.env.derive.prog;
    let Some((seat, (types, subs, all))) = crate::control::admit::spell_kinds(cx, o) else {
        return Ok(false);
    };
    if types & ty::CREATURE == 0 {
        return Ok(false);
    }
    // (slot, card and face unless face down, on the battlefield) of each commander index.
    let mut found = [None; 2];
    {
        let r = cx.g.regions();
        let bf = zone::battlefield(r.n);
        let hi = usize::from(r.header.slot_high);
        for (i, s) in r.slots.iter().enumerate().take(hi) {
            let down = s.status & status::FACE_DOWN != 0 || s.cast_as == cast_as::FACE_DOWN;
            if s.owner() == seat
                && let Some(k) = commander::of(s)
                && let Some(slot) = found.get_mut(k)
            {
                *slot = Some((i, (!down).then_some((s.card, s.face)), s.zone == bf));
            }
        }
    }
    // Engine points (CR 903.3): only a commander on the battlefield; only the first.
    let (bf_only, first_only) = (
        gx_state::mutant::on("mana-rider-reads-battlefield-commander-only"),
        gx_state::mutant::on("mana-rider-reads-first-commander-only"),
    );
    cx.pull(ViewId::Chars)?;
    let mine = |id: u16| id != 0 && prog.is_creature_subtype(id);
    for (i, up, on) in found
        .into_iter()
        .take(if first_only { 1 } else { 2 })
        .flatten()
    {
        if bf_only && !on {
            continue;
        }
        let entry = gx_view::chars::get(&cx.d.view(), i);
        let (all_c, has) = match &entry {
            Some(e) => (
                e.flags & gx_view::chars::ch_flag::ALL_CREATURE_TYPES != 0,
                gx_view::chars::subtypes(prog, e),
            ),
            None => (
                up.is_some_and(|(c, f)| {
                    prog.face(c, f).keywords & gx_view::chars::kw::CHANGELING != 0
                }),
                up.map_or_else(ObjectSubtypes::default, |(c, f)| {
                    object_subtypes(prog.subtypes(c, f))
                }),
            ),
        };
        let types = |t: &[u16]| t.iter().any(|&id| mine(id));
        let common = subs
            .iter()
            .any(|&id| mine(id) && (all_c || has.contains(&id)));
        if common || (all && (all_c || types(&has))) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Pends the triggers of the rider mana spent on spell `o`, cast by `seat`, as it
/// becomes cast (CR 603.7a, 601.2i): one for each unit, above the spell (CR 603.3).
/// Cost: one links-pool emptiness check per cast.
#[inline]
pub(crate) fn triggers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
) -> Result<(), StepError> {
    let r = cx.g.regions();
    if crate::control::step::none_used(r.links_free, r.links.len()) {
        return Ok(());
    }
    triggers_slow(cx, o, seat)
}

#[cold]
#[inline(never)]
fn triggers_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
) -> Result<(), StepError> {
    let mut marks = [0u16; 16];
    let mut n = 0;
    {
        let r = cx.g.regions();
        let obj = o.to_u32();
        for rec in used_rows(r.links_free, r.links.len())
            .filter_map(|i| r.links.get(i))
            .filter(|rec| rec.owner == obj && rec.link == link::MANA_WHEN_SPENT)
        {
            if let Some(m) = marks.get_mut(n) {
                *m = rec.value;
                n += 1;
            }
        }
    }
    let rows = cx.env.derive.prog.mana_riders();
    for &v in marks.get(..n).unwrap_or(&[]) {
        let Some(&table::Row {
            routine, gives: g, ..
        }) = rows.get(usize::from(v & 0xFF))
        else {
            continue;
        };
        if g == gives::COUNTER_PER_CAST {
            // CR 903.8: the cast that is done now counts too.
            let casts = crate::control::commander::casts_of(cx.g, o.slot);
            // Engine point (CR 903.8): wrong, only the casts before it.
            let before = gx_state::mutant::on("mana-counts-earlier-casts-only");
            let casts = casts.saturating_sub(u16::from(before));
            plus(cx, o, casts.saturating_mul(v >> 8))?;
        }
        if routine == 0 {
            continue;
        }
        // Engine point (CR 603.7a): wrong, one trigger however many units.
        let once = gx_state::mutant::on("mana-trigger-once");
        for _ in 0..if once { 1 } else { v >> 8 } {
            // The spell is also "that spell" of the trigger, as it last was if it has left (CR 608.2h).
            let (spell, ids) = (o.to_u32(), (o.to_u32(), routine, seat));
            crate::trigger::reflexive_group::<J, L, G>(
                cx.g,
                cx.d,
                cx.log,
                ids,
                0,
                (None, None, &[spell]),
            )
            .map_err(crate::trigger::step_error)?;
        }
    }
    Ok(())
}

/// Emits the haste effect of a spell in `(si, o)` entering `dest` when it
/// carries [`link::MANA_RIDER`] (CR 106.6, 400.7, 611.2c, 702.10, 707.10).
#[inline]
pub(crate) fn entering<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (si, o): (Option<usize>, ObjRef),
    dest: u8,
) -> Result<(), StepError> {
    let r = cx.g.regions();
    if dest != zone::battlefield(r.n)
        || crate::control::step::none_used(r.links_free, r.links.len())
    {
        return Ok(());
    }
    entering_slow(cx, (si, o))
}

#[cold]
#[inline(never)]
fn entering_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (si, o): (Option<usize>, ObjRef),
) -> Result<(), StepError> {
    let (ctl, grant) = {
        let r = cx.g.regions();
        let Some(s) = si.and_then(|i| r.slots.get(i)).filter(|s| {
            s.incarnation == o.incarnation && s.status & (status::TOKEN | status::COPY) == 0
        }) else {
            return Ok(());
        };
        let obj = o.to_u32();
        // Every row counts: a permission's haste until end of turn beside mana's for good.
        let rows = used_rows(r.links_free, r.links.len())
            .filter_map(|i| r.links.get(i))
            .filter(|rec| rec.owner == obj && rec.link == link::MANA_RIDER);
        // Engine point (CR 611.2c): wrong, only the first row counts.
        let n = if gx_state::mutant::on("mana-rider-first-row") {
            1
        } else {
            usize::MAX
        };
        let grant = rows.take(n).fold(0, |all, rec| all | rec.value);
        (s.controller(), grant)
    };
    // Engine point (CR 400.7h): wrong, the haste is dropped when no granting permission remains on the
    // battlefield as the spell resolves.
    if gx_state::mutant::on("top-grant-needs-source-live")
        && !crate::control::cast::origin::top_permit::live_source(cx, ctl)?
    {
        return Ok(());
    }
    if grant & (GRANT_EOT | GRANT_INDEF) != 0 {
        grant_haste(cx, o, ctl, grant & GRANT_INDEF != 0)?;
    }
    Ok(())
}

/// Emits one `CeAdd` granting haste (`BUILTIN_RIOT_HASTE_ROUTINE`) to the
/// permanent spell `o` becomes as it enters (CR 400.7, 611.2c, 702.10).
pub(crate) fn grant_haste<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    controller: u8,
    indefinite: bool,
) -> Result<(), StepError> {
    let lasts = if indefinite {
        dur::WHILE_ON_BATTLEFIELD
    } else {
        dur::END_OF_TURN
    };
    haste_for(cx, o, controller, (lasts, None))
}

/// [`grant_haste`] for the duration `dur_kind`, with the timestamp `ts` when the effect is older than now
/// (CR 613.7b).
pub(crate) fn haste_for<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    controller: u8,
    (dur_kind, ts): (u8, Option<u32>),
) -> Result<(), StepError> {
    let Some(k) = (0..cx.g.regions().ce.len()).find(|&k| {
        cx.g.regions()
            .ce_free
            .get(k / 32)
            .is_some_and(|w| w & (1 << (k % 32)) != 0)
    }) else {
        return Ok(());
    };
    let me = ObjRef {
        slot: o.slot,
        incarnation: zone::next_incarnation(o.incarnation),
    }
    .to_u32();
    let until = if dur_kind == dur::END_OF_TURN { 0 } else { me };
    let mut rec = CeRecord {
        src: me,
        until,
        scope: me,
        routine: BUILTIN_RIOT_HASTE_ROUTINE,
        part: 0,
        layer: layer::L6,
        dur_kind,
        ts: ts.unwrap_or(0),
        ..CeRecord::ZERO
    };
    rec.set_controller(controller);
    rec.set_flags(ce_flag::LOCKED);
    let mut words = [0u16; RECORD_WORDS];
    record_to_words(&rec, &mut words);
    let b = cx.batch()?;
    let ev = Event::new(K::CeAdd, b)
        .with_c(k as u32)
        .with_flags(if ts.is_some() { CE_ADD_KEEP_TS } else { 0 });
    cx.emit_with(&ev, &words)?;
    Ok(())
}
