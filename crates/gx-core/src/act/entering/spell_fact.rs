//! The counted entries that read a fact of the entering permanent's own
//! spell, not the objects passing a filter: mana spent to cast it and times
//! it was kicked (CR 601.2h, 702.33d, 614.1c), or a fact of the turn or the
//! game: a tally of one player, all or the opponents (CR 702.54b), or the
//! commander casts (CR 903.8). Design:
//! [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::enter::{ENTERS_WITH, EntersWith, counted, under};
use gx_prog::spell::Cond;
use gx_prog::spell::tally::ANY_OPPONENT;
use gx_state::event::{EmitStore, Event, Regions};
use gx_state::zone::{self, Cause};

use super::grant::{Counters, Entering, add_counter};
use crate::replace::{ReplError, Rows};

/// The counters effects gave the spell `obj` to enter with (CR 614.1c, 614.12): a row of
/// [`ENTERS_WITH`] and how many. They are the object's own, so a copy of the spell and the card
/// once it is another object (CR 400.7, 707.10) have none.
pub(crate) fn given<'a, B: ?Sized>(
    r: &'a Regions<'_, B>,
    obj: u32,
) -> impl Iterator<Item = (EntersWith, u16)> + 'a {
    crate::marks::used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .filter(move |rec| rec.owner == obj)
        .filter_map(|rec| {
            let k = ENTERS_WITH.iter().find(|k| k.link == rec.link)?;
            Some((*k, rec.value))
        })
}

/// Whether the move `ev` of a spell on the stack brings counters an effect gave it ([`given`]).
/// Most moves are of no spell: that is asked first, before the pool of links is looked at.
#[inline(always)]
pub(super) fn has_given<B: ?Sized>(r: &Regions<'_, B>, ev: &Event) -> bool {
    let slot = usize::from(gx_state::store::ObjRef::from_u32(ev.a).slot);
    ev.cause != Cause::Create as u8
        && r.slots
            .get(slot)
            .is_some_and(|s| s.zone == zone::stack(r.n))
        && spell_has_given(r, ev.a)
}

/// [`has_given`] for the scan of every move, which asks it of a spell only: the regions are
/// gathered here and not in the scan, where each move would pay for them.
#[cold]
#[inline(never)]
pub(super) fn spell_given<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> bool {
    has_given(&g.regions(), ev)
}

/// [`has_given`] of the spell `obj`.
#[inline(never)]
fn spell_has_given<B: ?Sized>(r: &Regions<'_, B>, obj: u32) -> bool {
    !crate::control::step::none_used(r.links_free, r.links.len())
        && (given(r, obj).next().is_some() || tapped(r, obj))
        // Engine point (CR 614.1c): wrong, the permanent enters without them.
        && !gx_state::mutant::on("spell-given-counters-dropped")
}

/// Whether the permanent the spell `obj` becomes enters tapped because of how it was cast (CR
/// 614.1d): a mark of the spell's own, so a copy of it has none (CR 707.10).
pub(super) fn tapped<B: ?Sized>(r: &Regions<'_, B>, obj: u32) -> bool {
    !crate::control::step::none_used(r.links_free, r.links.len())
        && crate::marks::used_rows(r.links_free, r.links.len())
            .filter_map(|i| r.links.get(i))
            .any(|rec| rec.owner == obj && rec.link == crate::marks::link::ENTERS_TAPPED)
}

/// Taps the move `ev` at row `i`, of a spell that enters tapped ([`tapped`]).
pub(super) fn tap<G: EmitStore + ?Sized>(g: &mut G, rows: &mut Rows<'_>, i: usize, ev: &Event) {
    if ev.cause != Cause::Create as u8
        && tapped(&g.regions(), ev.a)
        && let Some(r) = rows.ev.get_mut(i)
    {
        *r = super::own::entered_tapped(r);
    }
}

/// Adds to `out` the counters effects gave the spell that `ev` puts onto the battlefield as
/// `ent` (CR 122.6, 614.12): one event with the counters it enters with anyway.
pub(super) fn add_given<G: EmitStore + ?Sized>(
    g: &mut G,
    (ent, ev): (&Entering, &Event),
    out: &mut Counters,
) -> Result<(), ReplError> {
    if !has_given(&g.regions(), ev) {
        return Ok(());
    }
    let mut found = [(ENTERS_WITH[0], 0u16); ENTERS_WITH.len()];
    for (to, k) in found.iter_mut().zip(given(&g.regions(), ev.a)) {
        *to = k;
    }
    for (k, mut n) in found {
        if k.link == under::LINK {
            n = held(g, ent.controller(), n);
        }
        if n == 0 {
            continue;
        }
        // CR 702.44a: a creature or not as it enters, not as it was cast.
        let kind = if ent.is_creature() {
            k.creature
        } else {
            k.counter
        };
        add_counter(out, kind, n)?;
    }
    Ok(())
}

/// How many counters the number `v` ([`under`]) puts on what enters under the control of `ctl`: none
/// while its condition does not hold (CR 614.12, 702.54a).
fn held<G: EmitStore + ?Sized>(g: &mut G, ctl: u8, v: u16) -> u16 {
    let (n, id) = under::parts(v);
    // Engine point (CR 702.54a): wrong, the counters are put whatever was dealt.
    if gx_state::mutant::on("given-bloodthirst-unconditional") {
        return n;
    }
    let by = Cond {
        cmp: counted::TALLY,
        value: id as i16,
        ..Cond::NONE
    };
    if of_player(g, &by, ctl).unwrap_or(0) == 0 {
        0
    } else {
        n
    }
}

/// The amount of counted entry `c` when it reads a spell fact (`None` for a
/// filter count). A token ([`Cause::Create`]) or a permanent put onto the
/// battlefield was not cast, so it reads 0.
pub(super) fn read<G: EmitStore + ?Sized>(
    g: &mut G,
    c: &Cond,
    si: usize,
    ev: &Event,
) -> Option<u16> {
    let created = ev.cause == Cause::Create as u8;
    match counted::parts(c.cmp).0 {
        counted::KICKS => {
            let n = if created {
                0
            } else {
                g.regions()
                    .slots
                    .get(si)
                    .map_or(0, crate::act::lki::slot_kicks)
            };
            let n = gx_prog::casting::kick::total(n);
            Some(if gx_state::mutant::on("kick-entry-one") {
                n.min(1)
            } else {
                n
            })
        }
        counted::MANA_SPENT => mana_spent(g, c, if created { 0 } else { ev.a }),
        // CR 702.51c, 614.1c: the creatures that convoked the spell; a permanent
        // not cast reads 0.
        counted::CONVOKED if created => Some(0),
        // Wrong engine: every tapped permanent its controller has.
        counted::CONVOKED if gx_state::mutant::on("convoked-reads-every-tapped") => {
            Some(tapped_of(g, si))
        }
        counted::CONVOKED => Some(crate::control::cast::convoke::convoked_count(g, ev.a)),
        counted::TALLY | counted::CMDR_CASTS | counted::LIFE | counted::OPPONENTS_WITH => {
            let ctl = super::own::counted_ctl(g, si, ev);
            of_player(g, c, ctl)
        }
        _ => None,
    }
}

/// Whether the counted grant `c` reads a fact of the spell that what enters was (CR 614.12).
pub(super) const fn of_entering(c: &Cond) -> bool {
    counted::parts(c.cmp).0 == counted::MANA_SPENT
}

/// The amount of the counted entry or grant `c` when it reads the mana spent to cast the entering object `obj`,
/// 0 for one that was no spell (CR 601.2h, 614.12); `None` for any other.
pub(super) fn mana_spent<G: EmitStore + ?Sized>(g: &mut G, c: &Cond, obj: u32) -> Option<u16> {
    of_entering(c).then(|| {
        let n = crate::mana::spent::read(g, None, obj, c.value as u8);
        u16::try_from(n).unwrap_or(u16::MAX)
    })
}

/// The amount of the counted entry or grant `c` when it reads a fact of the turn or the game of the
/// player `ctl` (`None` for any other).
pub(super) fn of_player<G: EmitStore + ?Sized>(g: &mut G, c: &Cond, ctl: u8) -> Option<u16> {
    match counted::parts(c.cmp).0 {
        counted::TALLY => {
            let id = c.value as u16;
            if id & ANY_OPPONENT != 0 {
                return Some(opponents(g, ctl, id & !ANY_OPPONENT, u32::MAX));
            }
            let n = crate::exec::tally::read(g, usize::from(ctl), id).unwrap_or(0);
            Some(u16::try_from(n).unwrap_or(u16::MAX))
        }
        counted::CMDR_CASTS => {
            let n = crate::control::commander::casts(g, ctl);
            Some(u16::try_from(n).unwrap_or(u16::MAX))
        }
        counted::LIFE => {
            let life = g
                .regions()
                .seats
                .get(usize::from(ctl))
                .map_or(0, |s| s.life);
            Some(u16::try_from(life.max(0)).unwrap_or(u16::MAX))
        }
        counted::OPPONENTS_WITH => {
            // Engine point (CR 102.2; wrong): all that the opponents have, not one for each.
            let all = gx_state::mutant::on("enter-opponents-with-adds-up");
            let most = if all { u32::MAX } else { 1 };
            Some(opponents(g, ctl, c.value as u16, most))
        }
        _ => None,
    }
}

/// This turn's tally `id` of the opponents of seat `ctl`, added up (CR 702.54b: the total over
/// all of them), at most `most` of each, 0 for none. What was done to one who left since still counts
/// (CR 800.4i).
pub(crate) fn opponents<G: EmitStore + ?Sized>(g: &mut G, ctl: u8, id: u16, most: u32) -> u16 {
    let seats = crate::exec::seats(g).min(8) as u8;
    let mut total = 0u32;
    for s in 0..seats {
        if s == ctl || crate::exec::tally::forgets_fixed(g, s, id) {
            continue;
        }
        let n = crate::exec::tally::read(g, usize::from(s), id)
            .unwrap_or(0)
            .min(most);
        // Engine point: wrong, the most one opponent took, not the total.
        total = if gx_state::mutant::on("bloodthirst-x-takes-one") {
            total.max(n)
        } else {
            total.saturating_add(n)
        };
    }
    u16::try_from(total).unwrap_or(u16::MAX)
}

/// The tapped permanents controlled by the controller of slot `si` (the wrong
/// engine's read of "the creatures that convoked it", CR 702.51c).
fn tapped_of<G: EmitStore + ?Sized>(g: &mut G, si: usize) -> u16 {
    let r = g.regions();
    let ctl = r.slots.get(si).map_or(0, |s| s.controller());
    let n = r
        .slots
        .iter()
        .enumerate()
        .filter(|&(i, s)| {
            i != si
                && s.controller() == ctl
                && s.zone == gx_state::zone::battlefield(r.n)
                && s.status & gx_state::zone::status::TAPPED != 0
        })
        .count();
    u16::try_from(n).unwrap_or(u16::MAX)
}
