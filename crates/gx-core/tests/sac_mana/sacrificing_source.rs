//! A mana ability that sacrifices its source, under automatic payment and
//! in the payment window (CR 601.2g, 601.2h, 605.3a, 701.21a): the tail of
//! `sac_mana.rs`, sharing its harness.

use super::*;

/// CR 601.2h, 602.5a, 601.2g: "{G}{G}, {T}: draw" on a source that also taps
/// for `{G}`, a forest and a gem of five colours. The activation's own source
/// cannot pay for it, so the only plan is the forest's green and the gem's
/// green: the window lists the gem's green ability and no other colour (the
/// reserved source's `{G}` is not left in the count), and the payment ends
/// with the relay tapped by its cost and the gem sacrificed.
#[test]
fn the_reserved_source_is_not_counted_for_a_sacrificing_ability() {
    let mut w = World::new(&[RELAY, FOREST, GEM], true);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let (relay, forest, gem) = (at(seat, 0), at(seat, 1), at(seat, 2));
    let act = code(class::ACTIVATE, operand(relay as u16, 1));
    let pick = w
        .index_of(&d, act)
        .expect("listed: forest and gem pay {G}{G}");
    let win = decision(w.apply(&d, pick));
    assert_eq!(win.kind, DecisionKind::Choose, "the window");
    assert!(w.index_of(&win, mana_code(forest, 0)).is_some());
    assert!(w.index_of(&win, mana_code(relay, 0)).is_none(), "reserved");
    for k in [0, 1, 2, 3] {
        assert!(
            w.index_of(&win, mana_code(gem, k)).is_none(),
            "colour {k} cannot pay {{G}}{{G}}"
        );
    }
    let green = w.index_of(&win, mana_code(gem, 4)).expect("green pays");
    let mut o = w.apply(&win, green);
    for _ in 0..4 {
        let x = decision(o);
        if x.kind == DecisionKind::Priority {
            break;
        }
        assert_eq!(x.kind, DecisionKind::Choose);
        let f = w.index_of(&x, mana_code(forest, 0));
        let done = w.index_of(&x, code(class::DONE, 0));
        o = w.apply(&x, f.or(done).expect("the forest, then DONE"));
    }
    let p = decision(o);
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat));
    assert!(w.in_graveyard(gem), "602.2b");
    assert!(w.tapped(relay) && w.tapped(forest));
    assert_eq!(w.stack_len(), 1);
    assert_eq!(armed.disarm(), 0);
}

/// CR 601.2g, 605.3a: a mana ability that pays life is held to "the total stays
/// payable" like any other. "{T}: add {G}" and "{T}, pay half your life: add {R}"
/// on one permanent: the window of a `{G}` cost lists the first alone, that of a
/// `{1}` cost both.
#[test]
fn a_mana_ability_that_pays_life_is_offered_where_it_pays() {
    for (cost, green, life) in [(4, true, false), (GENERIC, true, true)] {
        let mut p = [0u8; 8];
        p[cost] = 1;
        let mut w = World::costing(&[MULTI], false, p);
        let armed = gx_alloc::check::arm();
        let d = w.priority();
        let m = at(d.seat, 0);
        let cast = w.find(&d, class::CAST).expect("listed");
        let win = decision(w.apply(&d, cast));
        assert_eq!(win.kind, DecisionKind::Choose, "the window");
        let listed = [0, 1].map(|i| w.index_of(&win, mana_code(m, i)).is_some());
        assert_eq!(listed, [green, life], "{cost}");
        assert_eq!(armed.disarm(), 0);
    }
}

/// CR 601.2h, 701.21a, 106.1 under automatic payment: two gems of five
/// colours and an `{R}` cost: exactly one gem is sacrificed, for red.
#[test]
fn autopay_sacrifices_one_source_for_the_colour_the_cost_needs() {
    let mut w = World::with_autopay(&[GEM, GEM], true, red(1, 0), true);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let (g0, g1) = (at(d.seat, 0), at(d.seat, 1));
    let cast = w.find(&d, class::CAST).expect("listed");
    let p = decision(w.apply(&d, cast));
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, d.seat));
    assert!(w.in_graveyard(g0), "the lowest slot paid");
    assert!(!w.in_graveyard(g1), "the second gem is kept");
    assert_eq!(w.pool_units(d.seat), 0, "the red paid the {{R}}");
    assert_eq!(w.stack_len(), 1);
    assert_eq!(armed.disarm(), 0);
}

/// CR 601.2h, 701.21a: "{1}, sacrifice this: draw" on a permanent whose own
/// ability is "sacrifice this: add {W}". Alone it is not listed (its mana
/// would be spent with the permanent); with a Mountain it is, and the window
/// offers the Mountain only.
#[test]
fn an_activation_that_sacrifices_its_source_cannot_pay_with_it() {
    let mut w = World::new(&[SELFSAC], true);
    let d = w.priority();
    let act = code(class::ACTIVATE, operand(at(d.seat, 0) as u16, 1));
    assert!(w.index_of(&d, act).is_none(), "its own mana cannot pay it");

    let mut w = World::new(&[SELFSAC, MOUNTAIN], true);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let (s, m) = (at(seat, 0), at(seat, 1));
    let act = code(class::ACTIVATE, operand(s as u16, 1));
    let pick = w.index_of(&d, act).expect("listed through the Mountain");
    let win = decision(w.apply(&d, pick));
    assert_eq!(win.kind, DecisionKind::Choose, "the window");
    assert!(w.index_of(&win, mana_code(m, 0)).is_some());
    assert!(w.index_of(&win, mana_code(s, 0)).is_none(), "not its own");
    let i = w.index_of(&win, mana_code(m, 0)).unwrap();
    let p = decision(w.apply(&win, i));
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat));
    assert!(w.in_graveyard(s) && w.tapped(m));
    assert_eq!(w.stack_len(), 1);
    assert_eq!(armed.disarm(), 0);
}
