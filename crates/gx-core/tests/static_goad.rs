//! A static "is goaded" (CR 701.15b): the creature must attack, and may not
//! attack the controller of the permanent with the static while another player
//! is open. The goader is that controller now, counts once (CR 701.15d), and
//! the goad ends with the static. Four seats.

gx_alloc::install!();

mod combat_support;
use combat_support::*;

/// The seats a creature may attack in a declare-attackers decision, and
/// whether it may stop without attacking.
fn offer(w: &mut W, d: &Decision, o: ObjRef) -> ([bool; 4], bool) {
    let codes = w.codes(d);
    (
        core::array::from_fn(|s| codes.contains(&W::attack_code(o, s as u32))),
        codes.contains(&code(class::DONE, 0)),
    )
}

/// Seats in turn order from the active one.
fn seats(w: &mut W) -> (u8, u8, u8, u8) {
    let a = w.active();
    let (b, c) = (next_seat(a), next_seat(next_seat(a)));
    (a, b, c, next_seat(c))
}

/// Red before the fix: a goaded creature (by a static) was offered its goader.
/// An Aura of s1 on a creature of the active seat: it must attack and avoids s1.
#[test]
fn a_creature_goaded_by_a_static_avoids_the_controller_of_the_source() {
    let mut w = W::new(311);
    let (a, s1, s2, s3) = seats(&mut w);
    let (atk, aura) = (w.create(BEAR, a), w.create(GOAD_AURA, s1));
    w.g.slots[usize::from(aura.slot)].attached = atk.to_u32();
    let d = w.to(DecisionKind::DeclareAttackers);
    let (at, done) = offer(&mut w, &d, atk);
    assert!(!done && !at[usize::from(s1)] && at[usize::from(s2)] && at[usize::from(s3)], "{at:?}");
}

/// Two statics of one player, or a static and a goad record of it, are one goad
/// (CR 701.15d); a static of each of two players avoids both (CR 701.15c).
#[test]
fn one_goader_counts_once_and_two_goaders_avoid_both() {
    // Two Auras of s1, one of s2, and a tax on s3: s1 and s2 are the free targets.
    let mut w = W::new(314);
    let (a, s1, s2, s3) = seats(&mut w);
    let (atk, x1, x2, y) = (
        w.create(BEAR, a),
        w.create(GOAD_AURA, s1),
        w.create(GOAD_AURA, s1),
        w.create(GOAD_AURA, s2),
    );
    for au in [x1, x2, y] {
        w.g.slots[usize::from(au.slot)].attached = atk.to_u32();
    }
    let _tax = w.create(TAX_WARD, s3);
    let d = w.to(DecisionKind::DeclareAttackers);
    let (at, done) = offer(&mut w, &d, atk);
    assert!(!done && at[usize::from(s1)] && at[usize::from(s2)], "equal goads: {at:?}");

    // Two goaders, no tax: only the player who goads it not is open.
    let mut w = W::new(315);
    let (a, s1, s2, s3) = seats(&mut w);
    let (atk, x, y) = (w.create(BEAR, a), w.create(GOAD_AURA, s1), w.create(GOAD_AURA, s2));
    for au in [x, y] {
        w.g.slots[usize::from(au.slot)].attached = atk.to_u32();
    }
    let d = w.to(DecisionKind::DeclareAttackers);
    let (at, _) = offer(&mut w, &d, atk);
    assert!(at[usize::from(s3)] && !at[usize::from(s1)] && !at[usize::from(s2)], "{at:?}");
}
