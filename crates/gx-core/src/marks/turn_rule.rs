//! The rules a resolving effect gave a seat until end of turn (CR 611.2a), the
//! rows of [`link::TURN_RULE`].

use super::{link, used_rows};

/// Bit 15 of a row's value: the rule lasts until its seat's next turn begins
/// (CR 611.2a, 500.1), so the per-turn sweep spares the row and the seat's
/// turn beginning ends it ([`ends_at_turn_start`]).
pub const UNTIL_TURN: u16 = 0x8000;

/// The value of a row: the seat in bits 0 to 2, the rule's kind
/// (`gx_prog::player_rule::kind`) in bits 3 to 6, its number in bits 7 to 14.
pub const fn pack(seat: u8, kind: u8, n: u8) -> u16 {
    (seat as u16 & 7) | (kind as u16 & 15) << 3 | (n as u16) << 7
}

/// Whether `rec` is a rule row that lasts until its seat's next turn.
pub const fn lasts(rec: &gx_state::store::d05_cast_resolve::LinkedAbilityRecord) -> bool {
    rec.link == super::link::TURN_RULE && rec.value & UNTIL_TURN != 0
}

/// Whether `rec` is a rule row of `seat` that lasts until its next turn:
/// the row that ends as that seat's turn begins (CR 611.2a, 500.1).
pub const fn ends_at_turn_start(
    rec: &gx_state::store::d05_cast_resolve::LinkedAbilityRecord,
    seat: u8,
) -> bool {
    lasts(rec) && (rec.value & 7) as u8 == seat
}

/// The sum of the numbers of `seat`'s rows of `kind` (zero when it has none;
/// a rule with no number counts one), from one pass over the used rows or
/// one bitmap test when the pool holds no row at all.
pub fn sum<G: gx_state::event::EmitStore + ?Sized>(g: &mut G, seat: u8, kind: u8) -> u16 {
    let r = g.regions();
    if crate::control::step::none_used(r.links_free, r.links.len()) {
        return 0;
    }
    let want = pack(seat, kind, 0) & 0x7F;
    let rows = used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .filter(|rec| rec.link == link::TURN_RULE && rec.value & 0x7F == want)
        .map(|rec| ((rec.value >> 7) & 0xFF).max(1));
    // Wrong on purpose under a mutant: two grants count as the larger one.
    if gx_state::mutant::on("turn-rule-counts-once") {
        return rows.max().unwrap_or(0);
    }
    rows.sum()
}
