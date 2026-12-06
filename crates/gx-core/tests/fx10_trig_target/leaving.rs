//! Bystander-leaving and protection cases (a pure move out of
//! `fx10_trig_target`).

use super::*;

/// CR 601.2c, 800.4a (T2, #433): the same for a spell's target.
#[test]
fn a_bystander_leaving_never_leaves_a_spell_target_with_no_action() {
    let mut w = W::new(37);
    let a = decision(w.step()).seat;
    let s = (a + 1) % 4;
    let bolt = w.put_in(BOLT, s, zone::hand(usize::from(s)));
    w.put(CARD, (s + 1) % 4);
    let key = mana::key(0, 5, mana::GENERIC);
    let add = Event::new(K::AddMana, 0)
        .with_seat(s)
        .with_c(mana::word(key, 2));
    // The pool is filled while the seat before `s` holds priority, so the
    // decision `s` is posed next lists the spell.
    let d = decision(w.step());
    assert_eq!((d.kind, d.seat), (DecisionKind::Priority, a));
    emit::<Full, Log, St>(&mut w.g, &mut w.d, &mut *w.log, &add, &[]).unwrap();
    let d = decision(w.apply(&d, 0));
    assert_eq!((d.kind, d.seat), (DecisionKind::Priority, s));
    let i = w
        .index_of(&d, class::CAST, bolt.slot)
        .expect("the spell is castable");
    let t = decision(w.apply(&d, i));
    assert_eq!((t.kind, t.answerer, t.count), (DecisionKind::Choose, s, 1));
    assert_eq!(w.posing(&t), Some(FrameKind::Cast));
    w.defer((s + 1) % 4);
    let o = w.apply(&t, 0);
    w.until(o, |w, d| w.posing(d) != Some(FrameKind::Cast));
    let next = w.depart((s + 1) % 4);
    assert!(next.count > 0, "a decision with no action: {next:?}");
    assert_ne!(w.posing(&next), Some(FrameKind::Cast));
}

/// CR 702.11d, 702.16b, 603.3d: a dies trigger's target listing, direct
/// answer check, and stack-stage removal all read the stack object's LKI
/// colours and card types when the source is dead.
#[test]
fn dead_source_trigger_respects_hexproof_from_and_protection() {
    let mut w = W::new(38);
    let s = decision(w.step()).seat;
    let opp = (s + 1) % 4;
    let rat = w.put(RAT, s);
    let sentinel = w.put(SENTINEL, opp);
    let knight = w.put(KNIGHT, opp);
    let bear = w.put(CARD, opp);
    let dmg = Event::new(K::MarkDamage, 0).with_a(rat.to_u32()).with_c(2);
    emit::<Full, Log, St>(&mut w.g, &mut w.d, &mut *w.log, &dmg, &[]).unwrap();
    let d = w.to(|w, d| w.posing(d) == Some(FrameKind::TriggerOrder));
    assert_eq!((d.kind, d.answerer, d.count), (DecisionKind::Choose, s, 1));
    let f = {
        let r = w.g.regions();
        frame_at(r.frames, r.control.used, d.frame).unwrap()
    };
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *w.x);
        let mut cx =
            Ctx::<Full, Log, St, StoreRng>::new(&mut *w.g, &mut *w.d, &mut *w.log, &mut env);
        assert_eq!(
            legal::nth(&mut cx, f, d.kind, 0),
            Some(code(class::CHOOSE, 16 + u32::from(bear.slot)))
        );
    }
    // Direct answer path (`trigger::targets::resume`) rejects both illegal targets.
    for bad in [sentinel.slot, knight.slot] {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *w.x);
        let mut cx =
            Ctx::<Full, Log, St, StoreRng>::new(&mut *w.g, &mut *w.d, &mut *w.log, &mut env);
        let res = trigger::resume(&mut cx, f, d, code(class::CHOOSE, 16 + u32::from(bad)));
        assert_eq!(res, Err(StepError::OutOfRange));
    }
    // Without a legal target, stage rechecks the stack object and drops it (CR 603.3d).
    let mut w2 = W::new(39);
    let s2 = decision(w2.step()).seat;
    let opp2 = (s2 + 1) % 4;
    let rat2 = w2.put(RAT, s2);
    w2.put(SENTINEL, opp2);
    w2.put(KNIGHT, opp2);
    let dmg2 = Event::new(K::MarkDamage, 0).with_a(rat2.to_u32()).with_c(2);
    emit::<Full, Log, St>(&mut w2.g, &mut w2.d, &mut *w2.log, &dmg2, &[]).unwrap();
    let next = decision(w2.step());
    assert_eq!(next.kind, DecisionKind::Priority);
    assert_eq!(w2.stack_len(), 0);
}
