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
//!
//! A `Draw` row names its card at emit time, not in its own operands (CR
//! 121.2): the k-th draw of a seat in the batch takes the k-th card from
//! that library's top as the batch found it, and a row that moves a card
//! into or out of a library before a draw makes that order stale.

use gx_state::event::EmitStore;
use gx_state::event::emit::kind_of;
use gx_state::event::{Event, EventKind as K};
use gx_state::store::{self, ObjRef};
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

/// Whether card `card`, showing `face` with status bits `status`, has no
/// static ability that functions outside the battlefield on a face it shows
/// after the move either: an uncarried object takes its main face back on a
/// move (CR 400.7, `reset_transient`), and a Prototype permanent's face 1
/// uses its printed face's abilities (CR 719.3b, `chars::printed_face`).
fn card_battlefield_statics_only(prog: &dyn Program, card: u16, face: u8, status: u16) -> bool {
    let eff = gx_view::chars::printed_face(prog, card, face);
    if !battlefield_statics_only(prog, card, eff) {
        return false;
    }
    if face != 0 && eff != 0 && status & gx_state::zone::status::CARRIED == 0 {
        return battlefield_statics_only(prog, card, 0);
    }
    true
}

/// Whether no row of `rows` can touch a combatant (see the module): every
/// row moves a card between zones outside play, and the card has no
/// static ability that functions outside the battlefield on the faces it
/// shows. A `Draw` from an empty library moves nothing and is not such a
/// row (the check runs), and neither is one the batch's own library moves
/// make unnamed.
pub(super) fn cannot_touch_combat<G: EmitStore>(
    g: &mut G,
    prog: &dyn Program,
    rows: &[Event],
) -> bool {
    if rows.is_empty() {
        return false;
    }
    let n = g.regions().n;
    // Per-seat draws seen so far in the batch (CR 121.2): the k-th draw of
    // a seat takes its library's k-th card.
    let mut draws = [0usize; 8];
    // Bit `seat` set while an earlier row of the batch moves a card into or
    // out of that seat's library, so the library order is stale.
    let mut lib_dirty = 0u8;
    for ev in rows {
        match kind_of(ev.kind) {
            Some(K::ZoneMove) => {
                let Some(si) =
                    store::resolve(g.regions().slots, ObjRef::from_u32(ev.a)).map(usize::from)
                else {
                    return false;
                };
                let r = g.regions();
                let Some(s) = r.slots.get(si) else {
                    return false;
                };
                let (from, to) = (s.zone, zone::unpack_dest(ev.c()).0);
                if !(outside_play(from, n)
                    && outside_play(to, n)
                    && card_battlefield_statics_only(prog, s.card, s.face, s.status))
                {
                    return false;
                }
                if zone::kind(from, n) == ZoneKind::Library {
                    lib_dirty |= 1 << (usize::from(from) / 3);
                }
                if zone::kind(to, n) == ZoneKind::Library {
                    lib_dirty |= 1 << (usize::from(to) / 3);
                }
            }
            Some(K::Draw) => {
                let seat = usize::from(ev.seat());
                let Some(&k) = draws.get(seat).filter(|_| seat < n) else {
                    return false;
                };
                if let Some(d) = draws.get_mut(seat) {
                    *d += 1;
                }
                if lib_dirty & (1 << seat) != 0 {
                    return false;
                }
                let obj = super::draw_nth(g, ev.seat(), k, &[]);
                if obj == 0 {
                    return false;
                }
                let Some(si) =
                    store::resolve(g.regions().slots, ObjRef::from_u32(obj)).map(usize::from)
                else {
                    return false;
                };
                let r = g.regions();
                let Some(s) = r.slots.get(si) else {
                    return false;
                };
                if s.zone != zone::library(seat)
                    || !outside_play(zone::hand(seat), n)
                    || !card_battlefield_statics_only(prog, s.card, s.face, s.status)
                {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}
