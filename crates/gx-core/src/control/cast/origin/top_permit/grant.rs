//! `gx-core::control::cast::origin::top_permit::grant`: the keyword a
//! permission lets a spell cast from the top of the library carry onto the
//! permanent it becomes, until end of turn (CR 611.2c, 400.7, 702.10).
//!
//! The cast is listed in its own mode ([`super::TOP_GRANT`], operand mode
//! [`super::TOP`] with face nibble [`FACE`]) when a granting rule passes the
//! card, so the way the spell was cast, not the permission's later state,
//! decides: the stack object's `cast_as` is the mark. [`entering_row`] runs
//! as such a creature spell resolves into a permanent and writes the
//! per-turn link [`TOP_HASTE`](crate::marks::link::TOP_HASTE) on the object
//! the move makes (CR 400.7); `gx_view::ce::riot` reads it as haste, and the
//! turn sweep frees it when a turn begins, so it ends with the turn (CR 514.2).
//!
//! Cost: one comparison per resolved permanent spell.

use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};

use super::TOP_GRANT;
use crate::control::{Ctx, GameStore};

/// The face nibble of a granting top cast's operand (the printed face is 0).
pub(in crate::control::cast) const FACE: u8 = 1;

/// The `LinkSet` row staged with the entering move of the creature spell in
/// slot `si`, object `o`, moving to `dest`: its haste until end of turn when it
/// was cast in the granting mode; `None` for any other spell.
pub(in crate::control) fn entering_row<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (si, o): (Option<usize>, ObjRef),
    dest: u8,
) -> Option<Event> {
    let prog = cx.env.derive.prog;
    if !prog.has_play_permits() {
        return None;
    }
    let r = cx.g.regions();
    let s = r.slots.get(si?).copied()?;
    let creature = prog.face(s.card, s.face).types & crate::control::combat::ty::CREATURE != 0;
    // The wrong engine (scoped point `TopGrantIgnoresMode`) grants it to every
    // spell cast from the top.
    let mode = s.cast_as == TOP_GRANT
        || (s.cast_as == super::TOP && gx_state::mutant::on("top-grant-ignores-mode"));
    if dest != zone::battlefield(r.n)
        || !mode
        || !creature
        || s.status & (status::TOKEN | status::COPY) != 0
    {
        return None;
    }
    // CR 400.7: the permanent the move makes.
    let me = ObjRef {
        slot: o.slot,
        incarnation: zone::next_incarnation(o.incarnation),
    };
    let link = u32::from(crate::marks::link::TOP_HASTE);
    Some(
        Event::new(K::LinkSet, 0)
            .with_a(me.to_u32())
            .with_b(link | 1 << 16),
    )
}
