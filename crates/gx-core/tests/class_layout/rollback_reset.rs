//! Class level rollback and zone-change reset (CR 717.2a, 400.7): a pure move
//! out of `class_layout`.

use super::*;

#[test]
fn class_level_rollback_is_byte_equal() {
    let mut w = World::new(0xC1A5_5718);
    let bear = w.put_bf(BEAR, 0);
    let cls = w.put_bf(CLASS_CARD, 0);
    assert_eq!(w.pt(bear.slot), (3, 2));
    assert_eq!(w.trig_count(cls.slot), 1);

    let snap = w.g.clone();
    let armed = gx_alloc::check::arm();

    let mark = open_mark::<J, (), St>(&mut *w.g, &()).unwrap();
    let b = w.g.header.batch_next;
    let ev = Event::new(K::SetFace, b)
        .with_a(cls.to_u32())
        .with_c(3)
        .with_cause(face_change::CLASS_LEVEL);
    emit::<J, (), St>(&mut *w.g, &mut *w.d, &mut (), &ev, &[]).unwrap();
    assert_eq!(class_level(w.g.slots[usize::from(cls.slot)].ctl_base), 3);
    assert_eq!(w.pt(bear.slot), (5, 6));
    assert_eq!(w.trig_count(cls.slot), 4);

    let mut scratch_ev = [Event::ZERO; 4];
    let scratch_w = [0u16; 8];
    rollback::<J, (), St>(
        &mut *w.g,
        &mut *w.d,
        &mut (),
        mark,
        &mut scratch_ev,
        &scratch_w,
    )
    .unwrap();
    assert!(*w.g == *snap, "store must be byte-equal after rollback");
    assert_eq!(class_level(w.g.slots[usize::from(cls.slot)].ctl_base), 1);
    assert_eq!(w.pt(bear.slot), (3, 2));
    assert_eq!(w.trig_count(cls.slot), 1);
    let _ = close_mark::<St>(&mut *w.g, mark);
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn class_level_resets_on_zone_change_and_is_not_copiable() {
    let mut w = World::new(0xC1A5_5719);
    let armed = gx_alloc::check::arm();
    let up = w.drive_to(|_, d| d.kind == DecisionKind::Priority);
    let seat = up.seat;

    let bear = w.put_bf(BEAR, seat);
    let cls = w.put_bf(CLASS_CARD, seat);
    for _ in 0..4 {
        w.put_bf(FOREST, seat);
    }
    let dec = w.drive_to(|g, d| {
        d.kind == DecisionKind::Priority && d.seat == seat && g.turn_plan.cursor == id::MAIN1
    });

    // Raise original to level 3.
    let bar_l2 = code(class::ACTIVATE, activate::operand(cls.slot, 1));
    let bar_l3 = code(class::ACTIVATE, activate::operand(cls.slot, 3));
    let dec = w.take(dec, bar_l2);
    let dec = w.resolve_stack(dec);
    let dec = w.take(dec, bar_l3);
    let _dec = w.resolve_stack(dec);
    assert_eq!(class_level(w.g.slots[usize::from(cls.slot)].ctl_base), 3);
    assert_eq!(w.pt(bear.slot), (5, 6));

    // A second permanent copying CLASS_CARD enters at level 1 (CR 717.2b).
    let copy = w.put_bf(CLASS_CARD, seat);
    w.put_bf(FOREST, seat);
    assert_eq!(class_level(w.g.slots[usize::from(copy.slot)].ctl_base), 1);
    // Original gives +3/+4, copy at level 1 gives +1/+0 -> bear is 6/6.
    assert_eq!(w.pt(bear.slot), (6, 6));

    let dec = w.drive_to(|g, d| {
        d.kind == DecisionKind::Priority && d.seat == seat && g.turn_plan.cursor == id::MAIN2
    });
    assert!(
        w.legal(&dec)
            .contains(&code(class::ACTIVATE, activate::operand(copy.slot, 1))),
        "copy's Level 2 bar should be activatable at level 1"
    );
    assert!(
        !w.legal(&dec)
            .contains(&code(class::ACTIVATE, activate::operand(copy.slot, 2)))
    );

    // Move original to graveyard and back to battlefield: level resets to 1 (CR 400.7, 717.2b).
    let gy_ref = w.move_obj(cls, zone::graveyard(usize::from(seat)));
    let returned = w.move_obj(gy_ref, zone::battlefield(4));
    assert_eq!(
        class_level(w.g.slots[usize::from(returned.slot)].ctl_base),
        1
    );
    // Two level-1 Classes give +1/+0 each -> bear is 4/2.
    assert_eq!(w.pt(bear.slot), (4, 2));
    assert_eq!(armed.disarm(), 0);
}
