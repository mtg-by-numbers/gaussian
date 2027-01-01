//! `gx-core::act::toxic`: total toxic value and combat-damage poison result
//! (CR 702.164a-c, 120.3g, 613.1f).
//!
//! The printed value comes from the source's copiable face (`ChEntry::copy`,
//! falling through [`chars::printed_face`] for prototyped permanents) and is
//! `0` when the source lost all abilities (`ch_flag::LOST_ALL`) or is face
//! down (`copy_val::PROFILE`). A departed source uses the same [`ChEntry`]
//! from LKI (CR 608.2h) and reads the printed value alone.
//!
//! A toxic granted by an effect lives in the layer-6 `ce` entries, never in a
//! `ChEntry` field (48 of 48 bytes): [`total_now`] traces the real layer-6
//! walk, as ward does, adding each grant's value and clearing on a loss
//! (CR 613.1f, 613.6, 613.7, 613.8a; [`crate::trigger::layer6`]).
//!
//! Design: [10-combat.md](../../../../docs/hld/10-combat.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::MAX_RESULTS;
use crate::marks::link;
use crate::replace::ReplError;
use crate::trigger::layer6;
use gx_state::event::emit::{DEALT_COMBAT, NOT_BY_EFFECT};
use gx_state::event::{EmitStore, Event, EventKind as K, counter};
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::d11_copy_faces::Patch;
use gx_state::store::{self, ObjRef};
use gx_view::ce::part::Program;
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, PullCx, Source, Work};

/// Printed total toxic value of the source represented by `e` (CR 702.164b), every card's of a merged one
/// (CR 702.140e).
pub(super) fn total(prog: &dyn Program, patches: &[Patch], e: &ChEntry) -> u8 {
    if e.flags & ch_flag::LOST_ALL != 0 {
        return 0;
    }
    chars::value_faces(prog, patches, e.copy).fold(0, |n, (card, face)| {
        prog.face(card, face).toxic.saturating_add(n)
    })
}

/// Total toxic value of a live source at the damage event (CR 702.164a-b,
/// 613.1f): the printed value plus every layer-6 grant the walk applied to
/// `si`, in walk order; `RemoveAll` or `RemoveKeywords` naming toxic clears
/// the total, and a later grant applies after it (613.6, 613.7, 613.8a).
pub(crate) fn total_now<G, D, P, W>(
    g: &G,
    d: &mut D,
    p: &P,
    w: &mut W,
    si: usize,
    e: &ChEntry,
) -> Result<u8, gx_view::derive::DeriveError>
where
    G: Source + ?Sized,
    D: Buffer + ?Sized,
    P: Program,
    W: Work + ?Sized,
{
    layer6::toxic_total(g, d, p, w, si, total(p, g.facts().patches, e))
}

/// Whether `ce` holds a layer-6 entry: with none, the printed total stands and
/// no walk runs.
#[inline]
fn has_layer6(d: &impl Buffer) -> bool {
    chars::has_layer6(&d.view())
}

/// The combat-damage record of the damage row `ev` just written (CR 510.2, 120.3a;
/// D-M1S-1): the row is what was really dealt, so it adds its seat to the mask in
/// its source's one per-turn link row ([`link::DAMAGE_SEAT`]). `None` for a row that
/// is not combat damage to a seat. Nothing replaces or prevents a record, so it is
/// written with the batch and takes no row of the staging, where it was a third of
/// what a large attack needs (#6576); read after the rows before it, so one source's
/// damage to two seats at once keeps both. Only a program with a filter that asks gets one
/// (`Program::reads_combat_seats`): the rows are a third of what the link pool holds after a large attack.
#[inline]
fn seat_record<G: EmitStore + ?Sized>(g: &mut G, prog: &dyn Program, ev: &Event) -> Option<Event> {
    let hit = ev.b < crate::exec::SEAT_LIMIT && ev.c() != 0 && ev.flags() & DEALT_COMBAT != 0;
    if !hit || !prog.reads_combat_seats() {
        return None;
    }
    // Engine point (CR 510.2, 120.3a): the record is never written.
    if gx_state::mutant::on("combat-seat-never-recorded") {
        return None;
    }
    let mask = crate::marks::damage_seats(g, ev.a) | 1u16 << (ev.b & 15);
    Some(
        Event::new(K::LinkSet, ev.batch)
            .with_a(ev.a)
            .with_b(u32::from(link::DAMAGE_SEAT) | u32::from(mask) << 16),
    )
}

/// Both records of the damage row `ev` just written: [`seat_record`] and [`any_record`].
#[inline]
pub(super) fn seat_records<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ev: &Event,
) -> [Option<Event>; 2] {
    [seat_record(g, prog, ev), any_record(g, prog, ev)]
}

/// The record of damage of any kind to a seat (CR 120.3a), [`link::DAMAGE_SEAT_ANY`]:
/// [`seat_record`]'s twin for a permanent source, written only where some filter reads it
/// (`Program::has_damage_pairs`).
#[inline]
fn any_record<G: EmitStore + ?Sized>(g: &mut G, prog: &dyn Program, ev: &Event) -> Option<Event> {
    if ev.b >= crate::exec::SEAT_LIMIT
        || ev.c() == 0
        || !prog.has_damage_pairs()
        || gx_state::mutant::on("damage-seat-any-never-written")
        || !permanent_source(g, ev.a)
    {
        return None;
    }
    // Engine point (CR 120.3a): wrong, the record keeps only the last player.
    let before = if gx_state::mutant::on("damage-seat-any-keeps-the-last") {
        0
    } else {
        any_seats(g, ev.a)
    };
    let mask = before | 1u16 << (ev.b & 15);
    Some(
        Event::new(K::LinkSet, ev.batch)
            .with_a(ev.a)
            .with_b(u32::from(link::DAMAGE_SEAT_ANY) | u32::from(mask) << 16),
    )
}

/// Results of a `DamageDealt` row whose recipient is a seat (CR 120.3a,
/// 120.3b, 120.3f, 120.3g, 800.4a).
#[inline(always)]
pub(super) fn seat_results<G>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    ev: &Event,
    src_ch: Option<&ChEntry>,
    kw: u64,
    out: &mut [Event; MAX_RESULTS],
) -> Result<usize, ReplError>
where
    G: EmitStore + Source + ?Sized,
    G::Derived: Buffer,
{
    let (src, to, n) = (ev.a, ev.b, ev.c());
    let (seats, left) = {
        let r = g.regions();
        // `n_seats` 0 (or past the layout) counts the layout's N, as
        // `Ctx::seats` does.
        let seats = r
            .header
            .seat_fields
            .first()
            .map(|&k| usize::from(k))
            .filter(|k| (1..=r.n).contains(k))
            .unwrap_or(r.n);
        let left = r
            .header
            .seat_fields
            .get(core::mem::offset_of!(
                gx_state::store::d13_multiplayer::SeatHeader,
                left
            ))
            .copied()
            .unwrap_or(0);
        (seats, left)
    };
    if to as usize >= seats || (left & (1 << (to & 7)) != 0 && !damage_to_leaver()) {
        return Ok(0);
    }
    let hit = if kw & chars::kw::INFECT != 0 {
        Event::new(K::AddCounters, ev.batch)
            .with_seat(to as u8)
            .with_b(src)
            .with_c(u32::from(counter::POISON) | poison(n) << 8)
            .with_cause(NOT_BY_EFFECT)
    } else {
        Event::lose_life(ev.batch, loser_of(to, seats), n, src)
    };
    let mut k = 0;
    let mut put = |e: Event| {
        if let Some(o) = out.get_mut(k) {
            *o = e;
            k += 1;
        }
    };
    // Engine point (CR 120.3g): a toxic source's combat damage gives poison
    // instead of its other results (no life lost).
    if kw & chars::kw::TOXIC == 0 || !gx_state::mutant::on("toxic-damage-loses-no-life") {
        put(hit);
    }
    // Engine point (CR 702.90b): infect damage to a player is poison and no
    // life loss; wrong, the player loses that much life as well.
    if kw & chars::kw::INFECT != 0 && gx_state::mutant::on("infect-player-also-loses-life") {
        put(Event::lose_life(ev.batch, to as u8, n, src));
    }
    // Engine point (CR 702.164c): wrong, noncombat damage gives poison too.
    if kw & chars::kw::TOXIC != 0
        && (ev.flags() & 1 != 0 || gx_state::mutant::on("toxic-ignores-combat-flag"))
        && let Some(e) = event(g, d, pcx, src_ch, ev, to as u8)?
    {
        put(e);
    }
    // CR 120.3f, 702.15b: lifelink gains the source's controller `n` in the
    // same batch. Engine point (CR 702.15): wrong, combat damage to a player
    // gains nothing.
    let combat_missed =
        || gx_state::mutant::on("lifelink-misses-combat-to-players") && ev.flags() & 1 != 0;
    if let Some(c) = src_ch
        .filter(|_| kw & chars::kw::LIFELINK != 0 && !combat_missed())
        .map(|e| e.controller())
    {
        put(Event::gain_life(ev.batch, c, n, src));
    }
    Ok(k)
}

/// The poison counters `n` infect damage gives a player (CR 120.3b). Engine
/// point `infect-gives-one-poison` (wrong): one counter whatever the damage.
#[inline(always)]
fn poison(n: u32) -> u32 {
    if gx_state::mutant::on("infect-gives-one-poison") {
        n.min(1)
    } else {
        n.min(0xFFFF)
    }
}

/// Stages the poison-counter result of combat damage dealt to seat `to` by a
/// source with `kw::TOXIC` (CR 702.164c, 120.3g). Out of line and cold so
/// non-toxic damage pays only one bit test in [`super::damage_results`].
#[cold]
#[inline(never)]
pub(super) fn event<G>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    e: Option<&ChEntry>,
    ev: &Event,
    to: u8,
) -> Result<Option<Event>, ReplError>
where
    G: EmitStore + Source + ?Sized,
    G::Derived: Buffer,
{
    let Some(e) = e else {
        return Ok(None);
    };
    let r = g.regions();
    // A source that has left the battlefield has no slot to walk: the printed
    // value stands (CR 608.2h). Combat damage is staged while the source is
    // live, so the walk runs there.
    let live = store::resolve(r.slots, ObjRef::from_u32(ev.a)).map(usize::from);
    let l6 = has_layer6(d);
    let n = match live {
        Some(si) if l6 => total_now(&*g, d, &pcx.prog, &mut pcx.work, si, e)?,
        _ => total(&pcx.prog, r.patches, e),
    };
    if n == 0 {
        return Ok(None);
    }
    // Engine point (CR 702.164c): the poison goes to the toxic creature's
    // controller, not to the player the damage was dealt to.
    let to = if gx_state::mutant::on("toxic-poison-to-controller") {
        e.controller()
    } else {
        to
    };
    Ok(Some(
        Event::new(K::AddCounters, ev.batch)
            .with_seat(to)
            .with_b(ev.a)
            .with_c(u32::from(counter::POISON) | u32::from(n) << 8)
            .with_cause(NOT_BY_EFFECT),
    ))
}

/// Whether `src` is a permanent on the battlefield now: the owner a per-turn
/// damage row names must be live (`LinkSet`), and only a permanent's row is read.
fn permanent_source<G: EmitStore + ?Sized>(g: &mut G, src: u32) -> bool {
    let r = g.regions();
    store::resolve(r.slots, ObjRef::from_u32(src))
        .and_then(|si| r.slots.get(usize::from(si)))
        .is_some_and(|s| s.zone == gx_state::zone::battlefield(r.n))
}

/// The seat mask `src` dealt damage of any kind to this turn (CR 120.3a): its
/// [`link::DAMAGE_SEAT_ANY`] row, 0 for none.
pub(crate) fn any_seats<G: EmitStore + ?Sized>(g: &mut G, src: u32) -> u16 {
    let r = g.regions();
    crate::marks::used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .find(|rec| rec.owner == src && rec.link == link::DAMAGE_SEAT_ANY)
        .map_or(0, |rec| rec.value)
}

/// Engine point (CR 800.4e): wrong, a seat that left the game is dealt
/// damage: combat damage is assigned to it and its life total drops.
pub(crate) fn damage_to_leaver() -> bool {
    gx_state::mutant::on("damage-to-leaver")
}

/// The seat damage to seat `to` makes lose life (CR 119.2).
fn loser_of(to: u32, seats: usize) -> u8 {
    // Engine point (CR 119.2): wrong, the seat after the one dealt damage loses the life.
    if gx_state::mutant::on("damage-loss-to-next-seat") {
        return ((to as usize + 1) % seats.max(1)) as u8;
    }
    to as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_view::ce::part::copy_val;
    use gx_view::ce::part::{Face, Part, Static};

    struct Stub;

    impl Program for Stub {
        fn face(&self, card: u16, face: u8) -> Face {
            Face {
                toxic: if card == 10 && face == 0 { 3 } else { 0 },
                ..Face::default()
            }
        }
        fn statics(&self, _: u16, _: u8) -> &[Static] {
            &[]
        }
        fn part(&self, _: u16, _: u8) -> Option<Part> {
            None
        }
    }

    #[test]
    fn total_reads_copy_and_respects_lost_all_and_face_down() {
        let mut e = ChEntry {
            copy: copy_val::pack(10, 0, 0),
            ..ChEntry::ZERO
        };
        assert_eq!(total(&Stub, &[], &e), 3);

        e.flags = ch_flag::LOST_ALL;
        assert_eq!(total(&Stub, &[], &e), 0);

        e.flags = 0;
        e.copy = copy_val::pack(10, copy_val::PROFILE, 0);
        assert_eq!(total(&Stub, &[], &e), 0);
    }
}
