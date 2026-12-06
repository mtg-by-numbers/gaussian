//! A seat that concedes at the cleanup discard, trigger ordering and the
//! target and cost choices (CR 514.1, 800.4a): the tail of `leave_offer.rs`,
//! sharing its harness.

use super::*;

/// CR 514.1, 800.4a: a seat concedes at the cleanup discard (a `Choose`
/// frame): its turn goes on without it.
#[test]
fn a_seat_that_concedes_at_the_cleanup_discard_is_asked_nothing() {
    let (mut w, _) = W::new(18);
    let a = gx_core::control::step::active(&mut *w.g);
    for _ in 0..5 {
        w.put(CARD, a, zone::hand(a as usize));
    }
    let d = w.to(|w, d| d.kind == DecisionKind::Choose && w.posing(d) == Some(FrameKind::Choose));
    assert_eq!(d.seat, a);
    w.concede(&d);
}

/// CR 603.3b, 800.4d: a seat concedes while ordering its triggers; its
/// rows are dropped and the game goes on.
#[test]
fn a_seat_that_concedes_ordering_triggers_is_asked_nothing() {
    let (mut w, _) = W::new(19);
    let bf = zone::battlefield(n4::N);
    w.put(gx_view::trig_index::stub::DEATH_WATCH, 1, bf);
    w.put(gx_view::trig_index::stub::DEATH_WATCH, 1, bf);
    let v = w.put(CARD, 3, bf);
    w.em(Event::new(K::MarkDamage, 0).with_a(v.to_u32()).with_c(2));
    let d = w.to(|_, d| d.kind == DecisionKind::TriggerOrder);
    assert_eq!(d.seat, 1);
    w.concede(&d);
}

/// CR 602.2b, 601.2c, 800.4a: the seat activating an ability concedes while
/// choosing its target. The activation is rolled back before the departure
/// and no `Activate` frame, nor the ability, survives it.
#[test]
fn a_seat_that_concedes_choosing_an_activation_target_leaves_no_frame() {
    let (mut w, d0) = W::new(21);
    let s = d0.seat;
    let bf = zone::battlefield(n4::N);
    let z = w.put(ZAPPER, s, bf);
    w.put(CARD, (s + 1) % 4, bf);
    w.put(CARD, (s + 2) % 4, bf);
    let d = w.priority_of(s);
    let i = w
        .index_ability(&d, class::ACTIVATE, z.slot)
        .expect("the ability is listed");
    let t = decision(w.apply(&d, i));
    assert_eq!((t.kind, t.answerer), (DecisionKind::Choose, s));
    assert_eq!(w.posing(&t), Some(FrameKind::Activate));
    assert!(w.has_frame(FrameKind::Activate));
    w.concede_seat(s, |w| {
        assert!(!w.has_frame(FrameKind::Activate), "the activation is gone")
    });
}

/// CR 602.2b, 701.21a, 800.4a: the seat activating an ability concedes
/// while choosing what to sacrifice for its cost.
#[test]
fn a_seat_that_concedes_choosing_an_activation_cost_leaves_no_frame() {
    let (mut w, d0) = W::new(22);
    let s = d0.seat;
    let bf = zone::battlefield(n4::N);
    let z = w.put(SACKER, s, bf);
    w.put(CARD, s, bf);
    w.put(CARD, s, bf);
    let d = w.priority_of(s);
    let i = w
        .index_ability(&d, class::ACTIVATE, z.slot)
        .expect("the ability is listed");
    let c = decision(w.apply(&d, i));
    assert_eq!((c.kind, c.answerer), (DecisionKind::Choose, s));
    assert_eq!(w.posing(&c), Some(FrameKind::Activate));
    w.concede_seat(s, |w| {
        assert!(!w.has_frame(FrameKind::Activate), "the activation is gone")
    });
}

/// CR 603.3d, 800.4a: the controller of a trigger concedes while choosing
/// its target (the `TriggerOrder` frame past its ordering stage); the row's
/// stack object ceased with it and the placing goes on.
#[test]
fn a_seat_that_concedes_choosing_a_trigger_target_is_asked_nothing() {
    let (mut w, _) = W::new(24);
    let bf = zone::battlefield(n4::N);
    w.put(WATCHER, 1, bf);
    w.put(CARD, 2, bf);
    let v = w.put(CARD, 3, bf);
    w.em(Event::new(K::MarkDamage, 0).with_a(v.to_u32()).with_c(2));
    let d = w.to(|w, d| w.posing(d) == Some(FrameKind::TriggerOrder));
    assert_eq!((d.kind, d.answerer), (DecisionKind::Choose, 1));
    assert!(w.pc_of(&d).is_some_and(|pc| pc >= TARGET_PC));
    w.concede(&d);
}

/// CR 704.5j, 800.4a: a seat that is not choosing concedes while another
/// answers its legend-rule choice. The choice is posed again and answers.
#[test]
fn a_bystanders_concession_keeps_a_legend_choice_answerable() {
    let (mut w, _) = W::new(25);
    let bf = zone::battlefield(n4::N);
    w.put(LEGEND, 1, bf);
    w.put(LEGEND, 1, bf);
    let d = w.to(|w, d| w.posing(d) == Some(FrameKind::Sba));
    assert_eq!((d.kind, d.answerer), (DecisionKind::Choose, 1));
    let next = w.depart(3, |_| {});
    assert_eq!(w.posing(&next), Some(FrameKind::Sba));
    assert_eq!(next.answerer, 1, "the same seat chooses again");
    assert_ne!(next.tag, d.tag, "the choice is posed again");
    w.play_on(next, 3);
}
