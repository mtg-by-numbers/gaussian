//! `gx-core::act::combat_skip`: a batch that cannot touch a combatant skips
//! the combat check (10 "Combat check", CR 506.4, 702.26b; #394, D-P3).
//!
//! A batch whose every row moves a card between hidden or public zones
//! outside play (library, hand, graveyard, exile), and whose moved cards
//! have no static ability that functions outside the battlefield, changes
//! no combatant's types, controller, attachment or phasing: no layer-2 or
//! layer-4 source enters or leaves play through it, and an Aura or
//! Equipment on a combatant is on the battlefield. It needs no combatant
//! set: such a move cannot be a combatant by construction. Every other
//! batch takes the check as before.

use gx_state::event::EmitStore;
use gx_state::event::{Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::zone::{self, ZoneKind};
use gx_view::ce::part::Program;

/// Whether zone `z` at `n` seats is a zone outside play a move among which
/// touches no combatant: a library, a hand, a graveyard, exile.
fn outside_play(z: u8, n: usize) -> bool {
    matches!(
        zone::kind(z, n),
        ZoneKind::Library | ZoneKind::Hand | ZoneKind::Graveyard | ZoneKind::Exile
    )
}

/// Whether card `card` face `face` has no static ability that functions
/// outside the battlefield (`Static::zones` 0, CR 604.5).
fn battlefield_statics_only(prog: &dyn Program, card: u16, face: u8) -> bool {
    prog.statics(card, face).iter().all(|s| s.zones == 0)
}

/// The slot, source zone and destination zone of a move row, if it is one:
/// a `ZoneMove` of a live object, or a `Draw` of its seat's top card (`a`
/// names it, library to hand).
fn move_of<G: EmitStore>(g: &mut G, ev: &Event) -> Option<(usize, u8, u8)> {
    let r = g.regions();
    let si = usize::from(gx_state::store::resolve(r.slots, ObjRef::from_u32(ev.a))?);
    let from = r.slots.get(si)?.zone;
    match ev.event_kind()? {
        K::ZoneMove => Some((si, from, zone::unpack_dest(ev.c()).0)),
        K::Draw => Some((si, from, zone::hand(usize::from(from) / 3))),
        _ => None,
    }
}

/// Whether no row of `rows` can touch a combatant (see the module): every
/// row moves a card between zones outside play, and the card has no
/// static ability that functions outside the battlefield. A `Draw` from an
/// empty library moves nothing and is not such a row (the check runs).
pub(super) fn cannot_touch_combat<G: EmitStore>(
    g: &mut G,
    prog: &dyn Program,
    rows: &[Event],
) -> bool {
    !rows.is_empty()
        && rows.iter().all(|ev| {
            let Some((si, from, to)) = move_of(g, ev) else {
                return false;
            };
            let r = g.regions();
            let n = r.n;
            r.slots.get(si).is_some_and(|s| {
                outside_play(from, n)
                    && outside_play(to, n)
                    && battlefield_statics_only(prog, s.card, s.face)
            })
        })
}
