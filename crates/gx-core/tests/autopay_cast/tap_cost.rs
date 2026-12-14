//! Automatic payment through a source whose cost taps other permanents (CR
//! 602.2b, 601.2g, 118.10; 05 "Automatic payment"): the rule taps permanents
//! that make no mana, and poses the window when only a mana source could pay.

use super::*;

impl Book {
    /// "Red Binder" taps one untapped permanent, "Red Pair" two, with `{T}`.
    pub(super) fn binder(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let n = if card == PAIR { 2 } else { 1 };
        let costs: &[Leg] = match n {
            1 => &[Leg { kind: leg::TAP_UNTAPPED, n: 1, filter: Filter::ANY }],
            _ => &[Leg { kind: leg::TAP_UNTAPPED, n: 2, filter: Filter::ANY }],
        };
        (i == 0).then_some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add,
                consts: &KR,
                routine: 100 + 8 * card,
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        })
    }
}

/// Casts the first spell offered on `board` for `{R}{1}`: the decision after it,
/// the world and the caster's slots, tapped or not.
fn cast(board: &[u16]) -> Option<(World, Decision, u8)> {
    let mut w = World::new(RED_ONE, true, board);
    let (next, seat) = w.cast()?;
    Some((w, next, seat))
}

fn taps(w: &World, seat: u8, n: usize) -> Vec<bool> {
    (0..n as u32).map(|k| w.tapped(src(seat, k))).collect()
}

/// The idle permanent pays the source's tap, the land pays the `{1}`, and no
/// decision is posed.
#[test]
fn a_permanent_that_makes_no_mana_pays_the_tap() {
    let (w, next, seat) = cast(&[BINDER, MOSS, IDLE]).expect("offered");
    assert!(w.committed(&next, seat));
    assert_eq!(taps(&w, seat, 3), [true, true, true]);
}

/// The idle permanent is tapped even when it comes first in slot order.
#[test]
fn the_idle_permanent_is_chosen_before_a_land() {
    let (w, next, seat) = cast(&[IDLE, BINDER, MOSS, MOSS]).expect("offered");
    assert!(w.committed(&next, seat));
    assert_eq!(taps(&w, seat, 4), [true, true, true, false]);
}

/// Two permanents pay a tap of two, each one of them idle.
#[test]
fn a_tap_of_two_is_paid_by_two_idle_permanents() {
    let (w, next, seat) = cast(&[PAIR, MOSS, IDLE, IDLE]).expect("offered");
    assert!(w.committed(&next, seat));
    assert_eq!(taps(&w, seat, 4), [true, true, true, true]);
}

/// With one land only, the cost would take the land the `{1}` needs: no cast.
#[test]
fn one_land_cannot_pay_both_the_tap_and_the_generic_mana() {
    assert!(cast(&[BINDER, MOSS]).is_none());
}

/// A tap only a mana source could pay is the seat's: the cast is offered, the
/// window is posed and not paid by the rule.
#[test]
fn a_tap_only_a_source_could_pay_is_left_to_the_seat() {
    let (w, next, seat) = cast(&[BINDER, MOSS, MOSS]).expect("offered");
    assert!(!w.committed(&next, seat));
    assert_eq!(next.kind, DecisionKind::Choose);
}
