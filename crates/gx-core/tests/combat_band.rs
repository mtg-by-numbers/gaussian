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

/// Two creatures with banding and two without, all on one seat: the lowest
/// row with banding leads and lists every other attacker; the plain one joins
/// once; the other bander leads next, over the unbanded ones only.
#[test]
fn a_band_takes_banders_and_one_other() {
    let mut w = W::new(31);
    let a = w.active();
    let def = next_seat(a);
    let (b1, b2) = (w.create(BANDER, a), w.create(BANDER, a));
    let (p1, p2) = (w.create(BEAR, a), w.create(BEAR, a));
    let d = asked(w.declare_attackers(&[(b1, def), (b2, def), (p1, def), (p2, def)]));
    let want = [pick(&mut w, b2), pick(&mut w, p1), pick(&mut w, p2)];
    assert_eq!(
        w.codes(&d),
        [close(), want[0], want[1], want[2]],
        "b1 leads: every other attacker, never itself"
    );
    let d = asked(w.pick(&d, want[1]));
    // Two members: done, or the other bander; the second plain one is out.
    assert_eq!(w.codes(&d), [close(), want[0]]);
    // Closed: b2 leads next, over the unbanded p2 only.
    let d = asked(w.pick(&d, close()));
    assert_eq!(w.codes(&d), [close(), want[2]]);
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

/// A leader declined (`DONE` first) forms no band and is not asked again; the
/// next leader is a higher row (CR 508.1e).
#[test]
fn a_declined_leader_forms_no_band() {
    let mut w = W::new(34);
    let a = w.active();
    let def = next_seat(a);
    let (b1, b2, p1) = (w.create(BANDER, a), w.create(BANDER, a), w.create(BEAR, a));
    let d = asked(w.declare_attackers(&[(b1, def), (b2, def), (p1, def)]));
    let d = asked(w.pick(&d, close()));
    // b2 leads now; b1, the earlier leader, is still a possible bandmate.
    assert_eq!(w.codes(&d), [close(), pick(&mut w, b1), pick(&mut w, p1)]);
    let o = w.pick(&d, close());
    assert!(!matches!(&o, Outcome::Decision(d) if d.kind == DecisionKind::Choose));
    assert_eq!(band_of(&mut w, b1), Some(0));
    assert_eq!(band_of(&mut w, b2), Some(0));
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

/// Declares each of `blockers` on `att`; the last block ends the declaration.
fn block_all(w: &mut W, att: ObjRef, blockers: &[ObjRef]) -> Outcome {
    let mut d = w.to(DecisionKind::DeclareBlockers);
    for (n, &b) in blockers.iter().enumerate() {
        let c = block_code(w, b, att);
        let o = w.pick(&d, c);
        match o {
            Outcome::Decision(next) if n + 1 < blockers.len() => d = next,
            o => return o,
        }
    }
    unreachable!()
}

fn life(w: &W, s: u8) -> i32 {
    w.g.seats[s as usize].life
}

/// CR 702.22j, 510.1c: a trampler blocked by one banding creature puts all its
/// damage on it; the defending player has no overflow recipient, so nothing is asked.
#[test]
fn trampler_blocked_by_one_bander_asks_nothing() {
    let mut w = W::new(37);
    let (a, def) = (w.active(), next_seat(w.active()));
    let st = w.create(TRAMPLER, a);
    let bander = w.create(BANDER, def);
    let _ = w.declare_attackers(&[(st, def)]);
    let o = block_all(&mut w, st, &[bander]);
    // Pass priority through the damage step: a `Choose` would be the bug.
    let mut o = o;
    for _ in 0..4 {
        o = w.until(o, |_, d| matches!(d.kind, DecisionKind::Choose | DecisionKind::Priority));
        let Outcome::Decision(d) = &o else { panic!("{o:?}") };
        assert_ne!(d.kind, DecisionKind::Choose, "nothing to divide with one blocker");
        let d = *d;
        o = w.apply(&d, 0);
    }
    assert_eq!(life(&w, def), 20, "no trample excess reaches the defending player");
    assert!(!on_bf(&w, bander));
}

/// CR 702.22j: with two blockers the defending player divides among them only:
/// every point may stay on the blockers, and the player takes none.
#[test]
fn trampler_blocked_by_two_offers_the_defender_blockers_only() {
    let mut w = W::new(38);
    let (a, def) = (w.active(), next_seat(w.active()));
    let st = w.create(TRAMPLER, a);
    let (bander, bear) = (w.create(BANDER, def), w.create(BEAR, def));
    let _ = w.declare_attackers(&[(st, def)]);
    let o = block_all(&mut w, st, &[bander, bear]);
    let d = asked(w.until(o, |_, d| d.kind == DecisionKind::Choose));
    assert_eq!(d.seat, def);
    let amounts: Vec<u32> = (0..=3).map(|n| code(class::CHOOSE, n)).collect();
    assert_eq!(w.codes(&d), amounts, "no lethal floor on the first blocker (510.1c)");
    let o = w.pick(&d, code(class::CHOOSE, 2));
    let _ = w.until(o, |_, d| d.kind == DecisionKind::Priority);
    assert_eq!(life(&w, def), 20, "the rest went to the last blocker");
    assert!(!on_bf(&w, bander) && w.g.slots[bear.slot as usize].damage == 1);
}

/// CR 702.19b: without banding the trampler's controller assigns, lethal first.
#[test]
fn trampler_blocked_without_banding_keeps_the_excess() {
    let mut w = W::new(39);
    let (a, def) = (w.active(), next_seat(w.active()));
    let st = w.create(TRAMPLER, a);
    let bear = w.create(BEAR, def);
    let _ = w.declare_attackers(&[(st, def)]);
    let o = block_all(&mut w, st, &[bear]);
    let d = asked(w.until(o, |_, d| d.kind == DecisionKind::Choose));
    assert_eq!(d.seat, a);
    let amounts: Vec<u32> = (2..=3).map(|n| code(class::CHOOSE, n)).collect();
    assert_eq!(w.codes(&d), amounts, "lethal to the blocker first");
    let o = w.pick(&d, code(class::CHOOSE, 2));
    let _ = w.until(o, |_, d| d.kind == DecisionKind::Priority);
    assert_eq!(life(&w, def), 19);
}
