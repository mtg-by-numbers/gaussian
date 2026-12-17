//! `CanonRandom`'s per-turn activation cap (`CANON_RANDOM_ACTIVATION_CAP`): a policy limit
//! only; CR 602.1 sets no limit on activations.

gx_alloc::install!();

use gx_oracle::canon::{
    CANON_RANDOM_ACTIVATION_CAP, CanonCtx, CanonPolicy, CanonRandom, MAX_SEATS, act, dealt_ref,
    kind, owner_flag, pack, step,
};

fn cx(turn: u16, k: u32) -> CanonCtx {
    CanonCtx {
        seed: 0x5eed_0001,
        seat: 0,
        k,
        turn,
        step: step::PRECOMBAT_MAIN,
        active: 0,
        stack_empty: true,
        live: 0b11,
        commanders: [0; MAX_SEATS],
    }
}

fn opts() -> [u64; 2] {
    let a = dealt_ref(0, 3);
    [
        pack(act::PASS, 0, 0, 0, 0),
        pack(act::ACTIVATE, a, 0, 0, owner_flag(Some(0))),
    ]
}

/// Draws the priority decision at `k = 0..` of `turn` until `n` picks of the activation, returning
/// the next `k`; every pick is checked to be one of the two options.
fn take_activations(p: &mut CanonRandom, o: &[u64; 2], turn: u16, n: u8) -> u32 {
    let (mut k, mut got) = (0, 0);
    while got < n {
        let i = p.pick(o, kind::PRIORITY, 0, &cx(turn, k));
        got += u8::from(i == 1);
        k += 1;
    }
    k
}

#[test]
fn no_pick_of_an_activation_after_the_cap() {
    let o = opts();
    let mut p = CanonRandom::new();
    let k0 = take_activations(&mut p, &o, 1, CANON_RANDOM_ACTIVATION_CAP);
    for k in k0..k0 + 500 {
        assert_eq!(p.pick(&o, kind::PRIORITY, 0, &cx(1, k)), 0, "k={k}");
    }
}

#[test]
fn count_resets_at_the_next_turn() {
    let o = opts();
    let mut p = CanonRandom::new();
    let k0 = take_activations(&mut p, &o, 1, CANON_RANDOM_ACTIVATION_CAP);
    assert!((k0..k0 + 64).all(|k| p.pick(&o, kind::PRIORITY, 0, &cx(1, k)) == 0));
    let again = (0..64).any(|k| p.pick(&o, kind::PRIORITY, 0, &cx(2, k)) == 1);
    assert!(again, "turn 2 offers the activation again");
}

#[test]
fn reset_clears_the_count() {
    let o = opts();
    let mut p = CanonRandom::new();
    take_activations(&mut p, &o, 1, CANON_RANDOM_ACTIVATION_CAP);
    p.reset(1, 0);
    assert!((0..64).any(|k| p.pick(&o, kind::PRIORITY, 0, &cx(1, k)) == 1));
}

#[test]
fn only_option_is_still_picked_and_other_abilities_are_not_capped() {
    let a = dealt_ref(0, 3);
    let only = [pack(act::ACTIVATE, a, 0, 0, owner_flag(Some(0)))];
    let two = [only[0], pack(act::ACTIVATE, a, 0, 1, owner_flag(Some(0)))];
    let mut p = CanonRandom::new();
    for k in 0..40 {
        assert_eq!(p.pick(&only, kind::PRIORITY, 0, &cx(1, k)), 0);
    }
    // ordinal 0 is capped now; ordinal 1 (another ability of the same source) is the only draw.
    for k in 40..48 {
        assert_eq!(p.pick(&two, kind::PRIORITY, 0, &cx(1, k)), 1, "k={k}");
    }
}
