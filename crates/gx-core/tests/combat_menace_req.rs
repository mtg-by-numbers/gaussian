//! Regression tests for the block-requirement solver with menace and taxed
//! blockers (CR 509.1b, 509.1c, 509.1d, 702.111b).
//!
//! Four seats; every engine call runs armed with zero allocations.

gx_alloc::install!();

mod combat_support;
use combat_support::*;
use gx_core::control::Topic;

/// Explores every offered blocker path from `d` (rebuilding via `setup`) and
/// asserts that every offered option completes `DeclareBlockers` without
/// hitting `StepError::OutOfRange`.
fn assert_all_offered_paths_complete<F>(setup: F)
where
    F: Fn() -> (W, Decision),
{
    fn dfs<F>(setup: &F, path: &mut Vec<u16>)
    where
        F: Fn() -> (W, Decision),
    {
        let (mut w, mut d) = setup();
        for &choice in path.iter() {
            match w
                .try_apply(&d, choice)
                .unwrap_or_else(|e| panic!("path {path:?} hit apply error: {e:?}"))
            {
                Outcome::Decision(next) if next.kind == DecisionKind::DeclareBlockers => d = next,
                Outcome::Decision(_) => return,
                other => panic!("path {path:?} ended unexpectedly: {other:?}"),
            }
        }
        let codes = w.codes(&d);
        assert!(
            !codes.is_empty(),
            "path {path:?} reached empty DeclareBlockers options"
        );
        for idx in 0..codes.len() {
            path.push(idx as u16);
            dfs(setup, path);
            path.pop();
        }
    }

    dfs(&setup, &mut Vec::new());
}

/// Exact `idx=29` board (`lands=0`): attackers `[BEAR, MENACE_MUST, MUST_PLAIN,
/// LURE_BEAST]`, blockers `[TOLL_GUARD, DUTY_GUARD x3]`. After `DG1 ->
/// LURE_BEAST`, unpayable `TOLL_GUARD` must not satisfy `MENACE_MUST`'s owed
/// menace lower bound, so neither `DG2` nor `DG3` is offered on `MENACE_MUST`
/// and every offered option completes with zero `StepError::OutOfRange`.
#[test]
fn idx_29_menace_must_duty_guards_and_unpayable_toll_guard() {
    let build = || {
        let mut w = W::new(29);
        let a = w.active();
        let def = next_seat(a);
        let bear = w.create(BEAR, a);
        let men = w.create(MENACE_MUST, a);
        let must = w.create(MUST_PLAIN, a);
        let lure = w.create(LURE_BEAST, a);
        let toll = w.create(TOLL_GUARD, def);
        let dg1 = w.create(DUTY_GUARD, def);
        let dg2 = w.create(DUTY_GUARD, def);
        let dg3 = w.create(DUTY_GUARD, def);
        let o = w.declare_attackers(&[(bear, def), (men, def), (must, def), (lure, def)]);
        let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers)
        else {
            panic!("expected declare blockers");
        };
        let dg1_lure = w.block_code(dg1, lure);
        let Outcome::Decision(d1) = w.pick(&d, dg1_lure) else {
            panic!("expected second DeclareBlockers decision");
        };
        assert_eq!(d1.kind, DecisionKind::DeclareBlockers);
        (w, d1, men, must, lure, toll, dg2, dg3)
    };

    let (mut w, d1, men, must, lure, toll, dg2, dg3) = build();
    let codes = w.codes(&d1);
    assert!(!codes.contains(&code(class::DONE, 0)));
    assert!(!codes.contains(&w.block_code(dg2, men)));
    assert!(!codes.contains(&w.block_code(dg3, men)));
    assert!(!codes.contains(&w.block_code(toll, men)));
    assert!(codes.contains(&w.block_code(dg2, must)));
    assert!(codes.contains(&w.block_code(dg3, lure)));

    assert_all_offered_paths_complete(|| {
        let (w, d1, ..) = build();
        (w, d1)
    });
}

/// Exact `idx=4` board (`lands=0`): attackers `[MENACE_PLAIN, MUST_PLAIN,
/// MUST_PLAIN]`, blockers `[BEAR x3, TOLL_GUARD]`. Unpayable `TOLL_GUARD` must
/// not cover `MENACE_PLAIN`'s owed menace lower bound, so no free blocker is
/// offered on `MENACE_PLAIN` at step 0.
#[test]
fn idx_4_plain_menace_two_must_and_unpayable_toll_guard() {
    let mut w = W::new(4);
    let a = w.active();
    let def = next_seat(a);
    let men = w.create(MENACE_PLAIN, a);
    let must1 = w.create(MUST_PLAIN, a);
    let must2 = w.create(MUST_PLAIN, a);
    let b1 = w.create(BEAR, def);
    let b2 = w.create(BEAR, def);
    let b3 = w.create(BEAR, def);
    let toll = w.create(TOLL_GUARD, def);

    let o = w.declare_attackers(&[(men, def), (must1, def), (must2, def)]);
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers) else {
        panic!("expected declare blockers");
    };
    let codes = w.codes(&d);
    assert!(!codes.contains(&code(class::DONE, 0)));
    assert!(!codes.contains(&w.block_code(b1, men)));
    assert!(!codes.contains(&w.block_code(b2, men)));
    assert!(!codes.contains(&w.block_code(b3, men)));
    assert!(!codes.contains(&w.block_code(toll, men)));
    assert!(codes.contains(&w.block_code(b1, must1)));
    assert!(codes.contains(&w.block_code(b2, must2)));

    let c1 = w.block_code(b1, must1);
    let Outcome::Decision(d) = w.pick(&d, c1) else {
        panic!("expected declare blockers");
    };
    let c2 = w.block_code(b2, must2);
    let Outcome::Decision(d) = w.pick(&d, c2) else {
        panic!("expected declare blockers");
    };
    let Outcome::Decision(after) = w.pick(&d, code(class::DONE, 0)) else {
        panic!("expected decision after DONE");
    };
    assert_ne!(after.kind, DecisionKind::DeclareBlockers);
}

/// CR 509.1c: with `lands=1`, attackers `[MENACE_MUST, MUST_PLAIN]`, blockers
/// `[TOLL_GUARD, BEAR, BEAR]`, after `BEAR_1 -> MENACE_MUST`, the free partner
/// `BEAR_2 -> MENACE_MUST` must be offered alongside optional
/// `TOLL_GUARD -> MENACE_MUST` and finish without tapping the land.
#[test]
fn payable_taxed_blocker_does_not_force_payment_for_owed_menace() {
    let mut w = W::new(509);
    let a = w.active();
    let def = next_seat(a);
    let men = w.create(MENACE_MUST, a);
    let must = w.create(MUST_PLAIN, a);
    let toll = w.create(TOLL_GUARD, def);
    let b1 = w.create(BEAR, def);
    let b2 = w.create(BEAR, def);
    let spring = w.create(SPRING_G, def);

    let o = w.declare_attackers(&[(men, def), (must, def)]);
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers) else {
        panic!("expected declare blockers");
    };
    let c1 = w.block_code(b1, men);
    let Outcome::Decision(d) = w.pick(&d, c1) else {
        panic!("expected owed-menace DeclareBlockers");
    };
    assert_eq!(d.kind, DecisionKind::DeclareBlockers);
    let codes = w.codes(&d);
    assert!(!codes.contains(&code(class::DONE, 0)));
    assert!(codes.contains(&w.block_code(b2, men)));
    assert!(codes.contains(&w.block_code(toll, men)));

    let c2 = w.block_code(b2, men);
    let Outcome::Decision(d) = w.pick(&d, c2) else {
        panic!("expected DeclareBlockers");
    };
    let Outcome::Decision(after) = w.pick(&d, code(class::DONE, 0)) else {
        panic!("expected decision after DONE");
    };
    assert_ne!(after.kind, DecisionKind::DeclareBlockers);
    assert_ne!(after.topic, Topic::Mana);
    assert_eq!(w.g.slots[spring.slot as usize].status & status::TAPPED, 0);
}

/// CR 509.1b, 509.1c, 509.1d, 702.111b: with `lands=1`, attackers
/// `[MENACE_MUST, MUST_PLAIN]`, blockers `[TOLL_GUARD, TOLL_GUARD, BEAR]`,
/// after `TOLL_GUARD_1 -> MENACE_MUST` spends the only mana, `BEAR ->
/// MENACE_MUST` must be offered and finish paying `{1}` with no
/// `StepError::OutOfRange`.
#[test]
fn two_taxed_blockers_one_land_never_dead_ends() {
    let mut w = W::new(702);
    let a = w.active();
    let def = next_seat(a);
    let men = w.create(MENACE_MUST, a);
    let must = w.create(MUST_PLAIN, a);
    let tg1 = w.create(TOLL_GUARD, def);
    let tg2 = w.create(TOLL_GUARD, def);
    let bear = w.create(BEAR, def);
    let spring = w.create(SPRING_G, def);

    let o = w.declare_attackers(&[(men, def), (must, def)]);
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers) else {
        panic!("expected declare blockers");
    };
    let c1 = w.block_code(tg1, men);
    let Outcome::Decision(d) = w.pick(&d, c1) else {
        panic!("expected owed-menace DeclareBlockers");
    };
    assert_eq!(d.kind, DecisionKind::DeclareBlockers);
    let codes = w.codes(&d);
    assert!(!codes.contains(&code(class::DONE, 0)));
    assert!(codes.contains(&w.block_code(bear, men)));
    assert!(!codes.contains(&w.block_code(tg2, men)));

    let c2 = w.block_code(bear, men);
    let Outcome::Decision(d) = w.pick(&d, c2) else {
        panic!("expected mana window");
    };
    assert_eq!(d.kind, DecisionKind::Choose);
    assert_eq!(d.topic, Topic::Mana);
    let tap = code(
        class::MANA,
        gx_core::control::activate::operand(spring.slot, 0),
    );
    let Outcome::Decision(after) = w.pick(&d, tap) else {
        panic!("expected post-block decision");
    };
    assert_ne!(after.kind, DecisionKind::DeclareBlockers);
    assert_ne!(w.g.slots[spring.slot as usize].status & status::TAPPED, 0);
    assert_eq!(gx_core::mana::pool(&mut *w.g, def), [0; emana::CELLS]);
}
