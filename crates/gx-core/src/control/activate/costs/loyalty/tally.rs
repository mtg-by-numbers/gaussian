//! `gx-core::control::activate::costs::loyalty::tally`: the uses this turn of
//! an activated ability whose most uses each turn is a count (CR 602.5,
//! 602.5b), or that counts them itself (`COUNT_ONLY`), kept for the ability in
//! binary, so neither the count nor how many such abilities an object has is
//! capped by a range of ids.
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md#linked-ability-record).
//!
//! One per-turn link row for each set bit of the count, on the source, whose owner is its `ObjRef` (a new
//! object has none, CR 400.7), one for each `(owner, id, value)` (`LINK_BY_VALUE`):
//!
//! | ids | row | value |
//! |---|---|---|
//! | [`ACT_TALLY`] `+ b`, 0x7E10 to 0x7E1F | bit `b` of the count of a printed ability | its routine id |
//! | [`ACT_TALLY_GRANT`] `+ b`, 0x7EB0 to 0x7EBF | bit `b` of the count of a given one (CR 602.5c) | the key of its grant |
//! | [`ACT_TALLY_OF`], 0x7EC0 | on an ability on the stack: the given one it is, for [`activated_this_turn`] | the same key |
//!
//! One more use frees the rows of the set bits below the lowest clear one and writes that one: about two events
//! a use. Only a `spell_legs::MAX_PER_TURN` leg with `MAX_PER_COUNT` reads or writes them;
//! with `COUNT_ONLY` nothing is limited, and the ability itself reads the count as
//! it resolves ([`activated_this_turn`]); a fixed most keeps the `ACT_COUNT` marks. The turn sweep frees the rows.
//! What stays limited is the table of link rows that all marks share: with no [`room`] left in it such an ability is
//! not offered.

use gx_state::event::emit::{EmitStore, LINK_BY_VALUE};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::super::super::{Ctx, Flow, FrameRef, GameStore, StepError};
use super::super::{PART, Paid};
use crate::marks::link::{ACT_TALLY, ACT_TALLY_BITS, ACT_TALLY_GRANT, ACT_TALLY_OF};

/// The first link id and the value of the rows of a printed (`grant == 0`) or given
/// (`grant != 0`, CR 602.5c) ability.
#[inline]
const fn key(routine: u16, grant: u16) -> (u16, u16) {
    match grant {
        0 => (ACT_TALLY, routine),
        g => (ACT_TALLY_GRANT, g),
    }
}

/// The uses this turn of one ability.
struct Tally {
    /// How many.
    uses: u16,
    /// The row of each set bit of `uses`.
    rows: [u16; ACT_TALLY_BITS as usize],
}

/// The tally of ability `routine` (or its `grant`, CR 602.5c) on the object `owner`, which may be gone: its rows
/// stay until the turn ends.
fn of<G: EmitStore + ?Sized>(g: &mut G, owner: u32, routine: u16, grant: u16) -> Tally {
    let r = g.regions();
    let (first, value) = key(routine, grant);
    // Wrong engine (CR 113.2c): all such abilities of an object have one count.
    let any = gx_state::mutant::on("counted-abilities-share-a-count");
    let mut t = Tally {
        uses: 0,
        rows: [0; ACT_TALLY_BITS as usize],
    };
    for i in crate::marks::used_rows(r.links_free, r.links.len()) {
        let Some(rec) = r.links.get(i).filter(|rec| rec.owner == owner) else {
            continue;
        };
        let bit = rec.link.wrapping_sub(first);
        if (rec.value == value || any)
            && let Some(row) = t.rows.get_mut(usize::from(bit))
        {
            (*row, t.uses) = (i as u16, t.uses | 1 << bit);
        }
    }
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
    let grant = crate::marks::link_value(g, on, ACT_TALLY_OF);
    let n = of(g, src, routine, grant).uses;
    // Wrong engine (CR 602.2): the activation that resolves is not in the count.
    if gx_state::mutant::on("activations-less-this-one") {
        return Some(u32::from(n.saturating_sub(1)));
    }
    Some(u32::from(n))
}

/// How many times the ability `routine` (or its `grant`, CR 602.5c) of `slot`'s
/// object was activated this turn (CR 602.5b), for a leg whose most is a count. With no [`room`] to count one more
/// use it can't be activated: every use is spent.
pub(in super::super) fn uses<G: GameStore>(g: &mut G, slot: u16, routine: u16, grant: u16) -> u16 {
    let Some(s) = g.regions().slots.get(usize::from(slot)) else {
        return 0;
    };
    let incarnation = s.incarnation;
    if !room(g) {
        return u16::MAX;
    }
    of(g, ObjRef { slot, incarnation }.to_u32(), routine, grant).uses
}

/// Whether the table of link rows has room for one more use: the row of a bit and the note on the ability.
fn room<G: GameStore>(g: &mut G) -> bool {
    g.regions().link_room()
}

/// Pays a leg that counts the uses of its ability on `src` (CR
/// 602.5b, 602.5c): the count was read as the ability was begun (`limit_spent`),
/// so this only records one more use. With `only` nothing limits the ability (`COUNT_ONLY`), and
/// one that was given notes on the ability on the stack which it is ([`ACT_TALLY_OF`]).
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
    let tally = live.then(|| of(cx.g, src.to_u32(), routine, grant));
    if tally.as_ref().is_some_and(|t| t.uses == u16::MAX) {
        return Ok(Paid::Fail);
    }
    cx.set(f.at as usize + PART, 1, u64::from(next))?;
    if let Some(t) = tally {
        let b = cx.batch()?;
        let (first, value) = key(routine, grant);
        // The carry: 0111 becomes 1000.
        let low = t.uses.trailing_ones() as usize;
        // Wrong engine (CR 602.5b): the carried bits stay.
        let lost = gx_state::mutant::on("counted-use-carry-lost");
        for &row in t.rows.iter().take(low).filter(|_| !lost) {
            cx.emit_with(&Event::new(K::LinkClear, b).with_c(u32::from(row)), &[])?;
        }
        set(cx, b, src, first + low as u16, value)?;
        if only && grant != 0 {
            let o = super::super::super::targets::stack_obj(cx, f);
            set(cx, b, o, ACT_TALLY_OF, grant)?;
        }
    }
    Ok(Paid::On(Flow::Continue))
}

/// Writes the link row `(on, link, value)` in batch `b`.
fn set<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    b: u16,
    on: ObjRef,
    link: u16,
    value: u16,
) -> Result<(), StepError> {
    let ev = Event::new(K::LinkSet, b)
        .with_a(on.to_u32())
        .with_b(u32::from(link) | (u32::from(value) << 16))
        .with_cause(LINK_BY_VALUE);
    cx.emit_with(&ev, &[])?;
    Ok(())
}
