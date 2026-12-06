//! Departures in the middle of an `Sba` pass and the pass's set walk (docs/hld/09-sba.md
//! "Algorithms"; CR 704.3, 704.5j, 704.5m, 800.4a, 117.5, 514.3a). Invented cards only. Every engine
//! call runs armed with zero allocations.
//!
//! - A legend whose control a departure hands back to its owner is decided by the owner's 704.5j
//!   choice, not by the pass (issue 348).
//! - A seat that concedes at its commander offer does not cost the next SBA check (issue 386).
//! - The same in the cleanup, at a 704.5j legend choice (#503).
//! - The pass's set walk yields no bit at or past the slot high-water mark (#535).

#![allow(dead_code)]
gx_alloc::install!();

include!("w9_sba_support/world.rs");

/// Issue 348, CR 704.5j, 800.4a: seat 2 controls seat 1's stolen legend and
/// its own of the same name, while seat 1 holds a third. Seat 2 concedes at
/// its 704.5j choice: its legend ceases, the control effect ends and the
/// stolen legend returns to seat 1. Seat 1 now controls two legends of one
/// name and is asked which to keep; the pass does not decide for it.
#[test]
fn a_legend_returned_by_a_departure_is_its_owners_choice() {
    let mut w = n4::W::new(33, 0);
    let stolen = w.create(LEGEND, 1);
    w.steal(0, stolen, 2);
    let own = w.create(LEGEND, 2);
    let held = w.create(LEGEND, 1);
    let armed = gx_alloc::check::arm();
    let d = w.to_sba_choice();
    assert_eq!((d.seat, d.kind, d.count), (2, DecisionKind::Choose, 2));
    assert!(w.with(|cx| game::leave(cx, 1 << 2).unwrap()));
    let o = w.step();
    assert_eq!(armed.disarm(), 0);
    let Outcome::Decision(e) = o else {
        panic!("{o:?}");
    };
    assert_eq!(w.zone(own), zone::NONE, "800.4a: it ceased");
    assert_eq!(w.zone(stolen), zone::battlefield(4), "800.4a: it returned");
    assert_eq!(w.posing(&e), Some(FrameKind::Sba), "704.5j: still a choice");
    assert_eq!((e.seat, e.kind, e.count), (1, DecisionKind::Choose, 2));
    let armed = gx_alloc::check::arm();
    let o = w.apply(&e, 0);
    assert_eq!(armed.disarm(), 0);
    let Outcome::Decision(next) = o else {
        panic!("{o:?}");
    };
    assert_eq!(next.kind, DecisionKind::Priority, "the choice is made once");
    let kept = [stolen, held]
        .iter()
        .filter(|&&o| w.zone(o) == zone::battlefield(4))
        .count();
    assert_eq!(kept, 1, "one kept, the other to its owner's graveyard");
    assert!(
        [stolen, held]
            .iter()
            .any(|&o| w.zone(o) == zone::graveyard(1))
    );
}

/// Issue 386, CR 117.5, 704.3, 800.4a: seat 1 concedes while the `Sba`
/// frame holds its commander offer. The departure leaves seat 2's Aura,
/// which enchanted seat 1's creature, attached to nothing: the Aura goes
/// to its owner's graveyard before any seat receives priority.
#[test]
fn a_concession_at_the_commander_offer_keeps_the_next_check() {
    let mut w = n4::W::new(34, 0);
    let host = w.create(BEAR, 1);
    let aura = w.create(AURA, 2);
    w.em(Event::new(K::Attach, 0)
        .with_a(aura.to_u32())
        .with_b(host.to_u32()));
    w.dead_commander(1);
    let armed = gx_alloc::check::arm();
    let offer = w.to_sba_choice();
    assert_eq!(
        (offer.seat, offer.kind),
        (1, DecisionKind::Choose),
        "903.9a"
    );
    assert!(w.with(|cx| game::leave(cx, 1 << 1).unwrap()));
    let o = w.step();
    assert_eq!(armed.disarm(), 0);
    let Outcome::Decision(next) = o else {
        panic!("{o:?}");
    };
    assert_eq!(next.kind, DecisionKind::Priority);
    assert_eq!(w.zone(host), zone::NONE, "800.4a");
    assert_eq!(w.zone(aura), zone::graveyard(2), "704.5m before priority");
}

/// #503; CR 514.3a, 704.3, 704.5j, 704.5m, 800.4a. In the cleanup, the
/// 514.3a check asks seat L which of its two legends to keep. L concedes at
/// that choice: its legends and its creature cease, so the rebuilt pass
/// performs nothing, and seat O's Aura, which enchanted L's creature, is on
/// nothing. The cleanup checks again, puts the Aura into O's graveyard and
/// gives the active seat priority in the cleanup (514.3a), not the next
/// turn's first priority.
#[test]
fn a_concession_at_a_cleanup_legend_choice_keeps_the_next_check() {
    let mut w = n4::W::new(35, 0);
    let o = w.step();
    let o = w.until(o, |w, d| {
        let a = step::active(&mut *w.g);
        d.kind == DecisionKind::Priority
            && w.g.turn_plan.cursor == step::id::END
            && d.seat == (a + N4 - 1) % N4
    });
    let Outcome::Decision(last) = o else {
        panic!("{o:?}");
    };
    let a = step::active(&mut *w.g);
    let (leaver, other) = ((a + 1) % N4, (a + 2) % N4);
    let host = w.create(BEAR, leaver);
    let aura = w.create(AURA, other);
    w.em(Event::new(K::Attach, 0)
        .with_a(aura.to_u32())
        .with_b(host.to_u32()));
    let pair = [w.create(LEGEND, leaver), w.create(LEGEND, leaver)];
    let o = w.apply(&last, 0);
    // Discards to hand size (514.1) answer entry 0.
    let o = w.until(o, |w, d| w.posing(d) == Some(FrameKind::Sba));
    let Outcome::Decision(choice) = o else {
        panic!("{o:?}");
    };
    assert_eq!(w.g.turn_plan.cursor, step::id::CLEANUP);
    assert_eq!(
        (choice.seat, choice.kind, choice.count),
        (leaver, DecisionKind::Choose, 2),
        "704.5j"
    );
    let armed = gx_alloc::check::arm();
    assert!(w.with(|cx| game::leave(cx, 1 << leaver).unwrap()));
    let o = w.step();
    assert_eq!(armed.disarm(), 0);
    let Outcome::Decision(next) = o else {
        panic!("{o:?}");
    };
    assert!(pair.iter().all(|&l| w.zone(l) == zone::NONE), "800.4a");
    assert_eq!(w.zone(host), zone::NONE, "800.4a");
    assert_eq!(
        w.g.turn_plan.cursor,
        step::id::CLEANUP,
        "514.3a: priority in the cleanup"
    );
    assert_eq!((next.seat, next.kind), (a, DecisionKind::Priority));
    assert_eq!(w.zone(aura), zone::graveyard(other as usize), "704.5m");
}

/// #535 item 3: `sba::bits` yields the set bits below `hi` and none at or
/// past it, also those in the last 64-slot word it reads.
#[test]
fn the_set_walk_stops_at_the_high_water_mark() {
    let mut set = [0u8; 16];
    for i in [0usize, 5, 63, 64, 69, 70, 100, 127] {
        set[i / 8] |= 1 << (i % 8);
    }
    let walk = |set: &[u8], hi: usize| {
        let mut out = [usize::MAX; 8];
        let armed = gx_alloc::check::arm();
        let mut n = 0;
        for (o, i) in out.iter_mut().zip(gx_core::control::sba::bits(set, hi)) {
            *o = i;
            n += 1;
        }
        assert_eq!(armed.disarm(), 0);
        out[..n].to_vec()
    };
    assert_eq!(walk(&set, 70), [0, 5, 63, 64, 69]);
    assert_eq!(walk(&set, 64), [0, 5, 63]);
    assert_eq!(walk(&set, 1), [0]);
    assert!(walk(&set, 0).is_empty());
    assert_eq!(walk(&set, 128), [0, 5, 63, 64, 69, 70, 100, 127]);
    // A set whose last word is short (12 bytes).
    assert_eq!(walk(&set[..12], 96), [0, 5, 63, 64, 69, 70]);
}

/// Seats at four.
const N4: u8 = 4;

/// D23, CR 704.5h, 704.5k: the deathtouch seen set has its own index (the 24th
/// set); index 7 is the world rule's.
#[test]
fn the_seen_set_has_its_own_index_and_704_5k_has_7() {
    assert_eq!(OBJ_CHECKS, 24);
    assert_eq!(obj::DEATHTOUCH_SEEN, 23);
    assert_ne!(OBJ_BUILT & (1 << obj::DEATHTOUCH_SEEN), 0);
    assert_eq!(obj::WORLD, 7);
    assert_ne!(OBJ_BUILT & (1 << 7), 0);
    assert!(SeatCheck::TeamLife.summary_bit().trailing_zeros() as usize >= OBJ_CHECKS);
}
