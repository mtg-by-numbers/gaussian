//! The rules a resolving effect gave a seat (CR 611.2a): the rows of
//! [`link::TURN_RULE`] (the turn, or until the seat's next turn) and of
//! [`link::GAME_RULE`] (the rest of the game).

use super::{link, used_rows};

/// Bit 15 of a row's value: the rule lasts until its seat's next turn begins
/// (CR 611.2a, 500.1), so the per-turn sweep spares the row and the seat's
/// turn beginning ends it ([`ends_at_turn_start`]).
pub const UNTIL_TURN: u16 = 0x8000;

/// The value of a row: the seat in bits 0 to 2, the rule's kind
/// (`gx_prog::player_rule::kind`) in bits 3 to 6, its number in bits 7 to 14.
///
/// A rule for the turn has a kind below 16 and binds one seat; the compile makes no other
/// (`gx-compile::routine::turn_rule`), and `GRANT_RULE` refuses one (`crate::exec::grant_rule`).
pub const fn pack(seat: u8, kind: u8, n: u8) -> u16 {
    debug_assert!(kind < 16, "a kind that a turn row holds");
    (seat as u16 & 7) | (kind as u16 & 15) << 3 | (n as u16) << 7
}

/// Whether `rec` is a rule row that lasts until its seat's next turn.
pub const fn lasts(rec: &gx_state::store::d05_cast_resolve::LinkedAbilityRecord) -> bool {
    rec.link == super::link::TURN_RULE && rec.value & UNTIL_TURN != 0
}

/// Whether `rec` is a rule row of `seat` that lasts until its next turn:
/// the row that ends as that seat's turn begins (CR 611.2a, 500.1). An attack
/// requirement row is not: it is read during that turn ([`attack_objects`]).
pub const fn ends_at_turn_start(
    rec: &gx_state::store::d05_cast_resolve::LinkedAbilityRecord,
    seat: u8,
) -> bool {
    lasts(rec) && (rec.value & 7) as u8 == seat && !is_attack_row(rec)
}

/// Whether `rec` is a row of `ATTACK_NEXT_TURN` (CR 508.1d, 611.2a).
pub const fn is_attack_row(rec: &gx_state::store::d05_cast_resolve::LinkedAbilityRecord) -> bool {
    rec.link == super::link::TURN_RULE
        && (rec.value >> 3) & 15 == gx_prog::player_rule::kind::ATTACK_OBJECT as u16
}

/// The objects `seat`'s creatures must attack this turn if able (CR 508.1d): the
/// owners of its attack rows that apply now, up to `out.len()`; how many.
pub fn attack_objects<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    seat: u8,
    out: &mut [u32],
) -> usize {
    let r = g.regions();
    if crate::control::step::none_used(r.links_free, r.links.len()) {
        return 0;
    }
    let mut n = 0;
    for rec in used_rows(r.links_free, r.links.len()).filter_map(|i| r.links.get(i)) {
        if is_attack_row(rec)
            && (rec.value & 7) as u8 == seat
            && let Some(o) = out.get_mut(n)
        {
            *o = rec.owner;
            n += 1;
        }
    }
    n
}

/// Runs `f` over the numbers of `seat`'s rows of `kind` under the link id `id`
/// (a rule with no number counts one), from one pass over the used rows, or
/// over none when the pool holds no row at all.
fn numbers<G: gx_state::event::EmitStore + ?Sized, R>(
    g: &mut G,
    id: u16,
    (seat, kind): (u8, u8),
    f: impl FnOnce(&mut dyn Iterator<Item = u16>) -> R,
) -> R {
    let r = g.regions();
    let want = pack(seat, kind, 0) & 0x7F;
    let none = crate::control::step::none_used(r.links_free, r.links.len());
    let mut it = used_rows(r.links_free, if none { 0 } else { r.links.len() })
        .filter_map(|i| r.links.get(i))
        .filter(|rec| rec.link == id && rec.value & 0x7F == want)
        .map(|rec| ((rec.value >> 7) & 0xFF).max(1));
    f(&mut it)
}

/// The sum of the numbers of `seat`'s rows of `kind` for the turn (zero when
/// it has none).
pub fn sum<G: gx_state::event::EmitStore + ?Sized>(g: &mut G, seat: u8, kind: u8) -> u16 {
    numbers(g, link::TURN_RULE, (seat, kind), |rows| {
        // Wrong on purpose under a mutant: two grants count as the larger one.
        if gx_state::mutant::on("turn-rule-counts-once") {
            return rows.max().unwrap_or(0);
        }
        rows.sum()
    })
}

/// Whether `seat` has a row of `kind` that lasts the rest of the game
/// ([`link::GAME_RULE`], CR 611.2a).
pub fn game<G: gx_state::event::EmitStore + ?Sized>(g: &mut G, seat: u8, kind: u8) -> bool {
    numbers(g, link::GAME_RULE, (seat, kind), |rows| {
        rows.next().is_some()
    })
}

/// Whether some turn row of `kind` for `seat` has a number `f` accepts.
pub fn any<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    seat: u8,
    kind: u8,
    f: impl Fn(u16) -> bool,
) -> bool {
    numbers(g, link::TURN_RULE, (seat, kind), |rows| {
        for n in rows {
            if f(n) {
                return true;
            }
        }
        false
    })
}
