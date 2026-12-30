//! `gx-core::control::cast::origin::prepared`: the copy of a prepared
//! permanent's prepare spell, cast from exile (CR 723.3c, 601.3, 601.2i,
//! 707.10a).
//!
//! The copy waits in exile with a `marks::link::PREPARED_COPY` row valued with
//! the permanent's link tag (`exec::prepare`). It is offered to the permanent's
//! controller now, read from the permanent each listing, so a change of control
//! moves the right with no new mark, and to nobody else (not the copy's owner,
//! unless they control the permanent). It is offered while the permanent is on
//! the battlefield, phased in and prepared; its timing and cost are its own
//! (face 1's: a sorcery waits for the main phase and an empty stack, CR 601.3).
//!
//! The cast operand is the impulse mode ([`super::EXILE_PERMIT`]) with face
//! nibble [`FACE`]; [`begin`] turns it into face 1 cast from exile. As the cast
//! becomes a spell the permanent stops being prepared, in the same batch as
//! the move to the stack ([`unprepare`], CR 601.2i), so a cast that is taken
//! back (CR 734.1) leaves the permanent prepared and the copy in exile.
//!
//! Cost: nothing when the links pool holds no `PREPARED_COPY` row (one bitmap
//! test per listing); else one pass over the used rows and, for a row of a
//! live copy, one walk of the slots.

use gx_state::event::{Event, EventKind as K, designation};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};

use super::super::{Listing, SlotWalk, operand};
use crate::control::sba::prepared::{Pools, permanent_of};
use crate::control::{Ctx, GameStore};
use crate::legal::{Sink, class, code};
use crate::marks::link::PREPARED_COPY;
use crate::marks::used_rows;

/// The face nibble that marks the impulse mode's cast as the prepared copy's
/// (foretell's is 1, plot's 2, the held permission's 3 and 4).
pub const FACE: u8 = 5;

/// The face of a card with a prepare spell that the spell is (CR 723.1).
const SPELL_FACE: u8 = 1;

/// The controller and object of the live prepared permanent the exile object
/// `copy` is the copy of (CR 723.3c); `None` for any other object.
fn controller_of<G: GameStore>(g: &mut G, copy: ObjRef) -> Option<(u8, ObjRef)> {
    let r = g.regions();
    let s = r.slots.get(usize::from(copy.slot))?;
    if s.incarnation != copy.incarnation
        || s.zone != zone::exile(r.n)
        || s.status & status::COPY == 0
    {
        return None;
    }
    permanent_of(
        Pools::new(r.slots, r.links, r.links_free, r.facts, r.n),
        copy,
    )
}

/// Adds to `walk` the slots of the copies of prepare spells `seat` may cast now:
/// the copy of a prepared permanent `seat` controls (CR 723.3c).
pub(super) fn slots<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    walk: &mut SlotWalk,
) {
    if !crate::marks::any_mark(cx.g, PREPARED_COPY) {
        return;
    }
    let rows = cx.g.regions().links.len();
    for i in 0..rows {
        let r = cx.g.regions();
        let Some(rec) = r.links.get(i) else {
            continue;
        };
        let used = used_rows(r.links_free, rows).any(|u| u == i);
        if used && rec.link == PREPARED_COPY {
            let copy = ObjRef::from_u32(rec.owner);
            if offered(cx.g, seat, copy.slot) {
                walk.insert(copy.slot);
            }
        }
    }
}

/// Whether the object in `slot` is a prepare-spell copy `seat` may cast now.
pub(super) fn offered<G: GameStore>(g: &mut G, seat: u8, slot: u16) -> bool {
    let Some(inc) = g
        .regions()
        .slots
        .get(usize::from(slot))
        .map(|s| s.incarnation)
    else {
        return false;
    };
    let me = ObjRef {
        slot,
        incarnation: inc,
    };
    // The wrong engine (scoped point `PreparedCopyCastableByOwner`) offers the
    // copy to its owner, whoever controls the permanent.
    if gx_state::mutant::on("prepared-copy-castable-by-owner") {
        return controller_of(g, me).is_some()
            && g.regions()
                .slots
                .get(usize::from(slot))
                .is_some_and(|s| s.owner() == seat);
    }
    controller_of(g, me).is_some_and(|(c, _)| c == seat)
}

/// Pushes the cast of the prepare-spell copy `(slot, card)` for `seat` when it is
/// castable now, at face 1's own timing and for its mana cost or another that a rule gives (CR 118.9, 723.3c,
/// 601.3); `false` when the sink is full.
pub(super) fn push<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card): (u16, u16),
    sink: &mut Sink,
    memo: &mut Listing<MODS, FLEX>,
) -> bool {
    if !offered(cx.g, seat, slot) {
        return true;
    }
    let prog = cx.env.derive.prog;
    let Some(mut spell) = prog.spell(card, SPELL_FACE) else {
        return true;
    };
    // Engine point (CR 723.1): the prepare spell is cast at any time.
    if gx_state::mutant::on("prepare-spell-timing-ignored") {
        spell.timing = gx_prog::spell::Timing::Instant;
    }
    if !super::own_ways(cx, seat, (slot, card, SPELL_FACE), &spell, memo) {
        return true;
    }
    sink.push(code(class::CAST, operand(slot, FACE, super::EXILE_PERMIT)))
}

/// The face and cast-as mode a cast operand's `(face, cast_as)` opens a frame
/// with: the prepared copy's (face nibble [`FACE`] under the impulse mode) is
/// face 1 cast from exile; any other is unchanged.
pub(in crate::control::cast) const fn begin(face: u8, cast_as: u8) -> (u8, u8) {
    if cast_as == super::EXILE_PERMIT && face == FACE {
        (SPELL_FACE, cast_as)
    } else {
        (face, cast_as)
    }
}

/// The `Undesignate` of the prepared permanent whose copy is the spell `ev`
/// puts on the stack (CR 601.2i, 723.3c); `None` for any other cast.
pub(in crate::control::cast) fn unprepare<G: GameStore>(
    g: &mut G,
    copy: ObjRef,
    mode: u8,
) -> Option<Event> {
    if mode != super::EXILE_PERMIT
        || gx_state::mutant::on("prepared-stays-after-cast")
        || !crate::marks::any_mark(g, PREPARED_COPY)
    {
        return None;
    }
    let (_, perm) = controller_of(g, copy)?;
    Some(
        Event::new(K::Undesignate, 0)
            .with_a(perm.to_u32())
            .with_c(u32::from(designation::PREPARED)),
    )
}
