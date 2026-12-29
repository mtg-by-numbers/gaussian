//! `gx-core::control::activate::costs::loyalty::tally`: the uses this turn of
//! an activated ability whose most uses each turn is a count (CR 602.5,
//! 602.5b), kept as one tally for the ability rather than one mark for each
//! use, so the count is not capped by the eight `ACT_COUNT` ids.
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md#linked-ability-record).
//!
//! Two per-turn link rows on the source, whose owner is its `ObjRef` (a new
//! object has none, CR 400.7): `ACT_TALLY_KEY + j`, valued with the routine id,
//! binds slot `j` to the ability, and `ACT_TALLY_N + j` holds its uses. A
//! `LinkSet` of an existing (owner, id) rewrites the value, so each use after
//! the first is one event and two rows hold any count. Only a
//! `spell_legs::MAX_PER_TURN` leg with `MAX_PER_COUNT` reads or writes them;
//! with `COUNT_ONLY` nothing is limited, and the ability itself reads the count as
//! it resolves ([`activated_this_turn`]);
//! a fixed most keeps the `ACT_COUNT` marks. The turn sweep frees both rows.

use gx_state::event::emit::EmitStore;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::super::super::{Ctx, Flow, FrameRef, GameStore, StepError};
use super::super::{PART, Paid};
use crate::marks::link::{
    ACT_TALLY_GRANT_KEY, ACT_TALLY_GRANT_N, ACT_TALLY_KEY, ACT_TALLY_N, ACT_TALLY_SLOTS,
};

/// Link bases and key value for a printed (`grant == 0`) or granted
/// (`grant != 0`, CR 602.5c) count-limited ability.
#[inline]
const fn ids(routine: u16, grant: u16) -> (u16, u16, u16) {
    match grant {
        0 => (ACT_TALLY_KEY, ACT_TALLY_N, routine),
        g => (ACT_TALLY_GRANT_KEY, ACT_TALLY_GRANT_N, g),
    }
}

/// What the source's rows say for one ability.
struct Tally {
    /// The ability's slot, when it was activated this turn.
    slot: Option<u16>,
    /// Its uses this turn (0 with no slot).
    uses: u16,
    /// Bit `j`: slot `j` is bound to some ability of the source this turn.
    taken: u8,
}

/// Index `j` of `link` in the block of [`ACT_TALLY_SLOTS`] ids from `first`.
fn index(link: u16, first: u16) -> Option<u16> {
    link.checked_sub(first).filter(|&j| j < ACT_TALLY_SLOTS)
}

/// The tally of ability `routine` (or its `grant`, CR 602.5c) on the object in
/// `slot`, `None` for an empty slot.
fn scan<G: GameStore>(g: &mut G, slot: u16, routine: u16, grant: u16) -> Option<Tally> {
    let incarnation = g.regions().slots.get(usize::from(slot))?.incarnation;
    let owner = ObjRef { slot, incarnation };
    Some(of(g, owner.to_u32(), routine, grant))
}

/// [`scan`] of the object `owner`, which may be gone: its rows stay until the turn ends.
fn of<G: EmitStore + ?Sized>(g: &mut G, owner: u32, routine: u16, grant: u16) -> Tally {
    let r = g.regions();
    let (key_base, n_base, key_val) = ids(routine, grant);
    let mut t = Tally {
        slot: None,
        uses: 0,
        taken: 0,
    };
    let mut counts = [0u16; ACT_TALLY_SLOTS as usize];
    let rows = crate::marks::used_rows(r.links_free, r.links.len()).filter_map(|i| r.links.get(i));
    for rec in rows.filter(|rec| rec.owner == owner) {
        if let Some(j) = index(rec.link, key_base) {
            t.taken |= 1 << j;
            if rec.value == key_val {
                t.slot = Some(j);
            }
        } else if let Some(c) = index(rec.link, n_base).and_then(|j| counts.get_mut(usize::from(j)))
        {
            *c = rec.value;
        }
    }
    t.uses = t
        .slot
        .and_then(|j| counts.get(usize::from(j)).copied())
        .unwrap_or(0);
    t
}

/// How often the activated ability on the stack `on` was activated this turn (CR 602.2): the tally
/// its cost keeps ([`gx_prog::spell_legs::COUNT_ONLY`]), on its source as it is or last was. A copy
/// of the ability reads the same count, and is not in it (CR 707.10). `None` for anything else.
pub(crate) fn activated_this_turn<G: EmitStore + ?Sized>(g: &mut G, on: u32) -> Option<u32> {
    use gx_state::event::push_ability::ACTIVATED;
    let r = g.regions();
    let si = gx_state::store::resolve(r.slots, ObjRef::from_u32(on))?;
    let s = r.slots.get(usize::from(si))?;
    if s.stack_source == 0 || s.cast_flags & ACTIVATED == 0 {
        return None;
    }
    let (src, routine) = (s.stack_source, s.stack_ability);
    // CR 113.2c: a given ability reads the count of its own grant.
    let n = match crate::marks::link_value(g, on, ACT_TALLY_GRANT_N) {
        0 => of(g, src, routine, 0).uses,
        j => crate::marks::link_value(g, src, ACT_TALLY_GRANT_N + (j - 1)),
    };
    Some(u32::from(n))
}

/// How many times the ability `routine` (or its `grant`, CR 602.5c) of `slot`'s
/// object was activated this turn (CR 602.5b), for a leg whose most is a count.
pub(in super::super) fn uses<G: GameStore>(g: &mut G, slot: u16, routine: u16, grant: u16) -> u16 {
    scan(g, slot, routine, grant).map_or(0, |t| t.uses)
}

/// Pays a count-limited "no more than N times each turn" leg on `src` (CR
/// 602.5b, 602.5c): the count was read as the ability was begun (`limit_spent`),
/// so this only records one more use. It fails only when the source already has
/// [`ACT_TALLY_SLOTS`] other count-limited abilities used this turn, or the
/// tally is full. With `only` nothing limits the ability (`COUNT_ONLY`), so that is the counted stall, and
/// one that was given notes which slot is its own, for [`activated_this_turn`]: a row `ACT_TALLY_GRANT_N` on
/// the ability on the stack, valued with the slot plus one.
pub(in super::super) fn pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    src: ObjRef,
    (routine, grant, only): (u16, u16, bool),
    next: u8,
) -> Result<Paid, StepError> {
    // CR 113.7a, 602.2b: as in `pay_once_ever`, a sacrificed source has no
    // mark to write.
    let live = gx_state::store::resolve(cx.g.regions().slots, src).is_some();
    let (key_base, n_base, key_val) = ids(routine, grant);
    let write = match live.then(|| scan(cx.g, src.slot, routine, grant)).flatten() {
        None => None,
        Some(t) => {
            let free = (0..ACT_TALLY_SLOTS).find(|j| t.taken & (1 << j) == 0);
            let (Some(j), Some(n)) = (t.slot.or(free), t.uses.checked_add(1)) else {
                return if only {
                    Err(super::super::grant::untold())
                } else {
                    Ok(Paid::Fail)
                };
            };
            Some((t.slot.is_none(), j, n))
        }
    };
    cx.set(f.at as usize + PART, 1, u64::from(next))?;
    if let Some((fresh, j, n)) = write {
        let b = cx.batch()?;
        if fresh {
            set(cx, b, src, key_base + j, key_val)?;
        }
        set(cx, b, src, n_base + j, n)?;
        if only && grant != 0 {
            let o = super::super::super::targets::stack_obj(cx, f);
            set(cx, b, o, ACT_TALLY_GRANT_N, j + 1)?;
        }
    }
    Ok(Paid::On(Flow::Continue))
}

/// Writes `value` to `src`'s link row `link` in batch `b` (`LinkSet` keyed by
/// owner and id, so an existing row takes the new value).
fn set<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    b: u16,
    src: ObjRef,
    link: u16,
    value: u16,
) -> Result<(), StepError> {
    let ev = Event::new(K::LinkSet, b)
        .with_a(src.to_u32())
        .with_b(u32::from(link) | (u32::from(value) << 16));
    cx.emit_with(&ev, &[])?;
    Ok(())
}
