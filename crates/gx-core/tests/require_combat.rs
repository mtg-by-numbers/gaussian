//! Filtered lure (`Kind::LureRequire` with `Check::by`, CR 509.1c) and
//! host-controller attack requirements (`Kind::AttackHostController`, CR 508.1d).

gx_alloc::install!();

mod combat_support;
use combat_support::*;

fn block_codes(w: &mut W, attackers: &[(ObjRef, u8)]) -> (Decision, Vec<u32>) {
    let o = w.declare_attackers(attackers);
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers) else {
        panic!("expected declare blockers");
    };
    let codes = w.codes(&d);
    (d, codes)
}

#[test]
fn filtered_lure_requires_only_matching_blockers() {
    let mut w = W::new(91);
    let (a, def) = (w.active(), next_seat(w.active()));
    let (lured, ground) = (w.create(FLYING_LURE, a), w.create(BEAR, def));
    let (_, codes) = block_codes(&mut w, &[(lured, def)]);
    assert!(codes.contains(&code(class::DONE, 0)), "ground blocker is not required by flying lure");
    assert!(codes.contains(&w.block_code(ground, lured)));
}

#[test]
fn filtered_lure_forces_flyer_then_allows_done_with_ground_blocker() {
    let mut w = W::new(92);
    let (a, def) = (w.active(), next_seat(w.active()));
    let (lured, flyer, ground) = (w.create(FLYING_LURE, a), w.create(FLYING_BIRD, def), w.create(BEAR, def));
    let (d, codes) = block_codes(&mut w, &[(lured, def)]);
    assert!(!codes.contains(&code(class::DONE, 0)), "flyer must block flying lure");
    let Outcome::Decision(after) = w.pick(&d, w.block_code(flyer, lured)) else {
        panic!("expected declare blockers");
    };
    let after_codes = w.codes(&after);
    assert!(after_codes.contains(&code(class::DONE, 0)), "ground blocker is not required after flyer blocks");
    assert!(after_codes.contains(&w.block_code(ground, lured)));
}

#[test]
fn filtered_lure_solver_maximizes_with_must_be_blocked() {
    let mut w = W::new(93);
    let (a, def) = (w.active(), next_seat(w.active()));
    let (lured, must) = (w.create(FLYING_LURE, a), w.create(MUST_PLAIN, a));
    let (flyer, ground) = (w.create(FLYING_BIRD, def), w.create(BEAR, def));
    let (_, codes) = block_codes(&mut w, &[(lured, def), (must, def)]);
    assert!(!codes.contains(&code(class::DONE, 0)));
    assert!(codes.contains(&w.block_code(flyer, lured)));
    assert!(codes.contains(&w.block_code(ground, must)));
    assert!(!codes.contains(&w.block_code(flyer, must)));
    assert!(!codes.contains(&w.block_code(ground, lured)));
}

#[test]
fn host_controller_attack_forces_host_controller_or_frees_own_creatures() {
    let mut w = W::new(94);
    let (a, s1, s2, s3) = (w.active(), next_seat(w.active()), next_seat(next_seat(w.active())), next_seat(next_seat(next_seat(w.active()))));
    let (atk, host, aura) = (w.create(BEAR, a), w.create(BEAR, s2), w.create(HOST_MARK, a));
    w.g.slots[usize::from(aura.slot)].attached = host.to_u32();
    let d = w.to(DecisionKind::DeclareAttackers);
    let codes = w.codes(&d);
    assert!(!codes.contains(&code(class::DONE, 0)), "creature must attack host's controller");
    assert!(codes.contains(&W::attack_code(atk, u32::from(s2))));
    assert!(!codes.contains(&W::attack_code(atk, u32::from(s1))));
    assert!(!codes.contains(&W::attack_code(atk, u32::from(s3))));

    // Attached to active seat's own creature: cannot attack self, so DONE and all opponents are legal.
    let mut w2 = W::new(95);
    let (a, s1, s2) = (w2.active(), next_seat(w2.active()), next_seat(next_seat(w2.active())));
    let (atk, aura) = (w2.create(BEAR, a), w2.create(HOST_MARK, s1));
    w2.g.slots[usize::from(aura.slot)].attached = atk.to_u32();
    let d = w2.to(DecisionKind::DeclareAttackers);
    let codes = w2.codes(&d);
    assert!(codes.contains(&code(class::DONE, 0)));
    assert!(codes.contains(&W::attack_code(atk, u32::from(s1))));
    assert!(codes.contains(&W::attack_code(atk, u32::from(s2))));
}

#[test]
fn host_controller_attack_respects_tax_must_attack_and_two_auras() {
    // Taxed host controller never forces payment on a plain creature.
    let mut w = W::new(96);
    let (a, s1, s2) = (w.active(), next_seat(w.active()), next_seat(next_seat(w.active())));
    let (plain, host, aura) = (w.create(BEAR, a), w.create(BEAR, s1), w.create(HOST_MARK, a));
    w.g.slots[usize::from(aura.slot)].attached = host.to_u32();
    let _tax = w.create(TAX_WARD, s1);
    let d = w.to(DecisionKind::DeclareAttackers);
    let codes = w.codes(&d);
    assert!(codes.contains(&code(class::DONE, 0)));
    assert!(codes.contains(&W::attack_code(plain, u32::from(s2))));

    // With MustAttack + payable tax on host controller, DONE is withheld; both s2 (free) and s1 (paid) are legal.
    let mut w2 = W::new(97);
    let (a, s1, s2) = (w2.active(), next_seat(w2.active()), next_seat(next_seat(w2.active())));
    let (must, host, aura) = (w2.create(MUST_FREE, a), w2.create(BEAR, s1), w2.create(HOST_MARK, a));
    w2.g.slots[usize::from(aura.slot)].attached = host.to_u32();
    let (_tax, _l1, _l2) = (w2.create(TAX_WARD, s1), w2.create(SPRING_G, a), w2.create(SPRING_G, a));
    let d = w2.to(DecisionKind::DeclareAttackers);
    let codes = w2.codes(&d);
    assert!(!codes.contains(&code(class::DONE, 0)));
    assert!(codes.contains(&W::attack_code(must, u32::from(s1))));
    assert!(codes.contains(&W::attack_code(must, u32::from(s2))));

    // Two Auras on two opponents: either opponent legal, third opponent and DONE withheld.
    let mut w3 = W::new(98);
    let (a, s1, s2, s3) = (w3.active(), next_seat(w3.active()), next_seat(next_seat(w3.active())), next_seat(next_seat(next_seat(w3.active()))));
    let (atk, h1, h2) = (w3.create(BEAR, a), w3.create(BEAR, s1), w3.create(BEAR, s2));
    let (a1, a2) = (w3.create(HOST_MARK, a), w3.create(HOST_MARK, a));
    w3.g.slots[usize::from(a1.slot)].attached = h1.to_u32();
    w3.g.slots[usize::from(a2.slot)].attached = h2.to_u32();
    let d = w3.to(DecisionKind::DeclareAttackers);
    let codes = w3.codes(&d);
    assert!(!codes.contains(&code(class::DONE, 0)));
    assert!(codes.contains(&W::attack_code(atk, u32::from(s1))));
    assert!(codes.contains(&W::attack_code(atk, u32::from(s2))));
    assert!(!codes.contains(&W::attack_code(atk, u32::from(s3))));
}
