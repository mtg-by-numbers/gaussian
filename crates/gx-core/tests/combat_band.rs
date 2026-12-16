//! The band choice at the declaration of attackers (CR 508.1e, 702.22c,
//! 702.22d): who may lead, who may join, and where the ids land.
//!
//! Four seats; every engine call runs armed with zero allocations.

gx_alloc::install!();

mod combat_support;
use combat_support::*;
use gx_core::control::combat;

/// The band id in `o`'s combatant row, `None` without a row.
fn band_of(w: &mut W, o: ObjRef) -> Option<u8> {
    (0..combat::n_rows(&mut *w.g))
        .filter_map(|i| combat::row(&mut *w.g, i))
        .find(|c| c.obj == o.to_u32())
        .map(|c| c.bits_band & 0xF)
}

/// The `CHOOSE` code naming `o`'s attacker row.
fn pick(w: &mut W, o: ObjRef) -> u32 {
    let i = (0..combat::n_rows(&mut *w.g))
        .position(|i| combat::row(&mut *w.g, i).is_some_and(|c| c.obj == o.to_u32()))
        .unwrap();
    code(class::CHOOSE, i as u32 + 1)
}

fn close() -> u32 {
    code(class::CHOOSE, 0)
}

fn asked(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) if d.kind == DecisionKind::Choose => d,
        other => panic!("expected the band choice: {other:?}"),
    }
}

/// Two creatures with banding and one without, all on one seat: any bander
/// may lead, the plain one may join once, and closing needs two members.
#[test]
fn a_band_takes_banders_and_one_other() {
    let mut w = W::new(31);
    let a = w.active();
    let def = next_seat(a);
    let (b1, b2) = (w.create(BANDER, a), w.create(BANDER, a));
    let (p1, p2) = (w.create(BEAR, a), w.create(BEAR, a));
    let d = asked(w.declare_attackers(&[(b1, def), (b2, def), (p1, def), (p2, def)]));
    let lead = [pick(&mut w, b1), pick(&mut w, b2)];
    assert_eq!(
        w.codes(&d),
        [close(), lead[0], lead[1]],
        "only a creature with banding leads"
    );
    let d = asked(w.pick(&d, lead[0]));
    // One member: no close; the other bander and either plain creature join.
    let want = [pick(&mut w, b2), pick(&mut w, p1), pick(&mut w, p2)];
    assert_eq!(w.codes(&d), want);
    let d = asked(w.pick(&d, want[1]));
    // Two members: close, or the other bander; the second plain one is out.
    assert_eq!(w.codes(&d), [close(), want[0]]);
    // Closed: b2 is left, and p2 would be a second creature without banding in
    // no band at all, so only b2 may lead; it has no bandmate left but p2.
    let d = asked(w.pick(&d, close()));
    let last = pick(&mut w, b2);
    assert_eq!(w.codes(&d), [close(), last]);
    let o = w.pick(&d, close());
    assert!(!matches!(&o, Outcome::Decision(d) if d.kind == DecisionKind::Choose));
    assert_eq!(band_of(&mut w, b1), Some(1));
    assert_eq!(band_of(&mut w, p1), Some(1));
    assert_eq!(band_of(&mut w, b2), Some(0));
    assert_eq!(band_of(&mut w, p2), Some(0));
}

/// Creatures declared against different seats are never in one band
/// (CR 702.22d), so with banders apart no choice is asked.
#[test]
fn a_band_attacks_one_target() {
    let mut w = W::new(32);
    let a = w.active();
    let (b1, b2) = (w.create(BANDER, a), w.create(BANDER, a));
    let o = w.declare_attackers(&[(b1, next_seat(a)), (b2, next_seat(next_seat(a)))]);
    assert!(!matches!(o, Outcome::Decision(d) if d.kind == DecisionKind::Choose));
    assert_eq!(band_of(&mut w, b1), Some(0));
}

/// A creature without banding alone is no leader, and no band is asked about
/// while nothing attacking has banding (CR 702.22c).
#[test]
fn no_banding_asks_nothing() {
    let mut w = W::new(33);
    let a = w.active();
    let def = next_seat(a);
    let (p1, p2) = (w.create(BEAR, a), w.create(BEAR, a));
    let o = w.declare_attackers(&[(p1, def), (p2, def)]);
    assert!(!matches!(o, Outcome::Decision(d) if d.kind == DecisionKind::Choose));
}

/// A bander declined alone stays out of every band: the choice may end with
/// the close when two have joined, and answering `close()` with one is refused.
#[test]
fn a_band_of_one_cannot_close() {
    let mut w = W::new(34);
    let a = w.active();
    let def = next_seat(a);
    let (b1, p1) = (w.create(BANDER, a), w.create(BEAR, a));
    let d = asked(w.declare_attackers(&[(b1, def), (p1, def)]));
    let lead = pick(&mut w, b1);
    let d = asked(w.pick(&d, lead));
    assert!(!w.codes(&d).contains(&close()), "one member cannot close");
    assert!(w.try_apply(&d, 0).is_ok(), "the partner joins");
}

fn block_code(w: &mut W, blk: ObjRef, att: ObjRef) -> u32 {
    let row = (0..combat::n_rows(&mut *w.g))
        .position(|i| combat::row(&mut *w.g, i).is_some_and(|c| c.obj == att.to_u32()))
        .unwrap();
    code(class::BLOCK, combat::operand(blk.slot, row as u32))
}

fn on_bf(w: &W, o: ObjRef) -> bool {
    let s = w.g.slots[o.slot as usize];
    s.incarnation == o.incarnation && s.zone == zone::battlefield(n4::N)
}

/// CR 702.22j: defending player assigns an attacker's damage when blocked by banding.
#[test]
fn banding_blocker_lets_defender_assign_attacker_damage() {
    let mut w = W::new(35);
    let (a, def) = (w.active(), next_seat(w.active()));
    let ox = w.create(TOWERING_OX, a);
    let (bander, bear) = (w.create(BANDER, def), w.create(BEAR, def));
    let _ = w.declare_attackers(&[(ox, def)]);
    let d = w.to(DecisionKind::DeclareBlockers);
    let c = block_code(&mut w, bander, ox);
    let Outcome::Decision(d) = w.pick(&d, c) else { panic!("blockers") };
    let c = block_code(&mut w, bear, ox);
    let o = w.pick(&d, c);
    let d = asked(w.until(o, |_, d| d.kind == DecisionKind::Choose));
    assert_eq!(d.seat, def, "defending player assigns attacker damage (702.22j)");
    let o = w.pick(&d, code(class::CHOOSE, 3));
    let _ = w.until(o, |_, d| d.kind == DecisionKind::Priority);
    assert!(!on_bf(&w, bander) && on_bf(&w, bear) && w.g.slots[bear.slot as usize].damage == 0);
}

/// CR 702.22k, 510.1d: active player assigns a blocker's damage when blocking banding.
#[test]
fn banding_attacker_lets_active_player_assign_blocker_damage() {
    let mut w = W::new(36);
    let (a, def) = (w.active(), next_seat(w.active()));
    let (bander, bear) = (w.create(BANDER, a), w.create(BEAR, a));
    let ox = w.create(TOWERING_OX, def);
    let d = asked(w.declare_attackers(&[(bander, def), (bear, def)]));
    let c = pick(&mut w, bander);
    let d = asked(w.pick(&d, c));
    let c = pick(&mut w, bear);
    let d = asked(w.pick(&d, c));
    let _ = w.pick(&d, close());
    let d = w.to(DecisionKind::DeclareBlockers);
    let c = block_code(&mut w, ox, bear);
    let o = w.pick(&d, c);
    let d = asked(w.until(o, |_, d| d.kind == DecisionKind::Choose));
    assert_eq!(d.seat, a, "active player assigns blocker damage (702.22k)");
    let o = w.pick(&d, code(class::CHOOSE, 3));
    let _ = w.until(o, |_, d| d.kind == DecisionKind::Priority);
    assert!(!on_bf(&w, bear) && on_bf(&w, bander) && w.g.slots[bander.slot as usize].damage == 0);
}
