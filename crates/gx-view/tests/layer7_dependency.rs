//! Layer 7 in dependency order (CR 613.8a, 613.8b, 613.8c, 613.4, 613.7):
//! within each sublayer 7a..7d, an effect whose scope reads power or toughness
//! waits for any same-sublayer, same-CDA-class effect that changes power or
//! toughness and alters its scope membership, whatever the timestamps. Across
//! sublayers there is no dependency (613.4); loops fall back to timestamp order
//! (613.8b); waits re-evaluate after each pick (613.8c); without `PT_REACHED`
//! the plain loop runs zero trials; `+1/+1` / `-1/-1` counters still apply
//! after the 7c run (`counter_pt`); more than 32 entries is a counted capacity
//! stall, while more than 32 trial copies are tried window by window (#1994).

gx_alloc::install!();

#[path = "layer7_dependency/prog.rs"]
mod prog;

use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, Store as St};
use gx_view::chars;
use gx_view::derive::{self, DeriveError, ViewId};
use prog::*;

/// CR 613.8a, 613.4c: an older "creatures with power 3 or greater get +0/+1"
/// waits for a newer "creatures get +2/+0"; nothing allocates, rebuild matches,
/// and reverse timestamp order gives the same result.
#[test]
fn older_power_threshold_pump_waits_for_newer_pump() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_BEAR, 0); // 1/1
    create(&mut g, &mut d, 1, CARD_BANNER, 0); // older: power >= 3 gets +0/+1
    create(&mut g, &mut d, 2, CARD_WAR_CHANT, 0); // newer: +2/+0
    let armed = gx_alloc::check::arm();
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(special(&d) & SP_PT_REACHED, SP_PT_REACHED);
    assert_eq!(
        pt(&d, 0),
        (3, 2),
        "613.8a: older Banner waits for newer War Chant"
    );
    assert!(rebuilt_same(&g, &d, &prog, &mut w));

    // Reverse timestamp order: War Chant older, Brute Banner newer.
    let mut g2 = Box::new(St::EMPTY);
    let mut d2 = Box::new(Dv::ZERO);
    create(&mut g2, &mut d2, 0, CARD_BEAR, 0);
    create(&mut g2, &mut d2, 1, CARD_WAR_CHANT, 0); // older
    create(&mut g2, &mut d2, 2, CARD_BANNER, 0); // newer
    pull_all(&g2, &mut d2, &prog, &mut w);
    assert_eq!(pt(&d2, 0), (3, 2));
    assert!(rebuilt_same(&g2, &d2, &prog, &mut w));
}

/// CR 613.4: across sublayers (7b set P/T vs 7c power-filtered modify) there
/// is no dependency: sublayer 7b always applies before 7c whatever the
/// timestamps, `PT_REACHED` stays clear, and zero trials run.
#[test]
fn across_sublayers_there_is_no_dependency_613_4() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.write().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut w = Box::new(Scratch::ZERO);

    // Older 7c power>=3 (+0/+1) and newer 7b set 3/3: 7b runs first -> 3/4.
    let mut g1 = Box::new(St::EMPTY);
    let mut d1 = Box::new(Dv::ZERO);
    create(&mut g1, &mut d1, 0, CARD_BEAR, 0);
    create(&mut g1, &mut d1, 1, CARD_BANNER, 0); // older, 7c
    create(&mut g1, &mut d1, 2, CARD_SET_THREE, 0); // newer, 7b
    #[cfg(debug_assertions)]
    let before = chars::trial_count();
    pull_all(&g1, &mut d1, &prog, &mut w);
    #[cfg(debug_assertions)]
    assert_eq!(
        chars::trial_count() - before,
        0,
        "cross-sublayer pair must run zero trials"
    );
    assert_eq!(special(&d1) & SP_PT_REACHED, 0);
    assert_eq!(pt(&d1, 0), (3, 4));
    assert!(rebuilt_same(&g1, &d1, &prog, &mut w));

    // Older 7b set 3/3 and newer 7c power>=3 (+0/+1): same 3/4.
    let mut g2 = Box::new(St::EMPTY);
    let mut d2 = Box::new(Dv::ZERO);
    create(&mut g2, &mut d2, 0, CARD_BEAR, 0);
    create(&mut g2, &mut d2, 1, CARD_SET_THREE, 0); // older, 7b
    create(&mut g2, &mut d2, 2, CARD_BANNER, 0); // newer, 7c
    pull_all(&g2, &mut d2, &prog, &mut w);
    assert_eq!(special(&d2) & SP_PT_REACHED, 0);
    assert_eq!(pt(&d2, 0), (3, 4));
    assert!(rebuilt_same(&g2, &d2, &prog, &mut w));
}

/// CR 613.8a, 613.4b: within sublayer 7b, an older `SetToughness` filtered on
/// power >= 4 waits for a newer `SetPower 4`.
#[test]
fn within_sublayer_7b_set_toughness_waits_for_set_power() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_BEAR, 0); // 1/1
    create(&mut g, &mut d, 1, CARD_SET_TGH_FIVE_IF_4, 0); // older 7b: power >= 4 -> t=5
    create(&mut g, &mut d, 2, CARD_SET_PWR_FOUR, 0); // newer 7b: p=4
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(special(&d) & SP_PT_REACHED, SP_PT_REACHED);
    assert_eq!(pt(&d, 0), (4, 5));
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}

/// CR 613.8a, 613.4d: within sublayer 7d, `Switch` inside the trial swaps the
/// stack copies: an older `Switch` on power >= 3 waits for a newer `Switch` on
/// all creatures, so a 1/4 swaps to 4/1 and then back to 1/4.
#[test]
fn within_sublayer_7d_switch_trial_swaps_copies() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_TALL_UNIT, 0); // 1/4
    create(&mut g, &mut d, 1, CARD_SWITCH_BIG, 0); // older 7d: switch if power >= 3
    create(&mut g, &mut d, 2, CARD_SWITCH_ALL, 0); // newer 7d: switch all creatures
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(special(&d) & SP_PT_REACHED, SP_PT_REACHED);
    assert_eq!(
        pt(&d, 0),
        (1, 4),
        "613.8a: newer Switch yields 4/1, then older power>=3 Switch swaps back to 1/4"
    );
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}

/// CR 613.8b: two 7c effects each moving a creature into the other's scope
/// form a dependency loop and fall back to timestamp order in both orders.
#[test]
fn a_layer_seven_loop_falls_back_to_timestamp_order() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut w = Box::new(Scratch::ZERO);

    // Order 1: LoopUp (older: power<=2 -> +3/+0) then LoopDown (newer: power>=4 -> -3/+0).
    // LoopUp raises 1/1 -> 4/1; LoopDown drops both 4/1 -> 1/1 and 4/4 -> 1/4.
    let mut g1 = Box::new(St::EMPTY);
    let mut d1 = Box::new(Dv::ZERO);
    create(&mut g1, &mut d1, 0, CARD_BEAR, 0); // 1/1
    create(&mut g1, &mut d1, 1, CARD_BRUTE_UNIT, 0); // 4/4
    create(&mut g1, &mut d1, 2, CARD_LOOP_UP, 0); // older
    create(&mut g1, &mut d1, 3, CARD_LOOP_DOWN, 0); // newer
    pull_all(&g1, &mut d1, &prog, &mut w);
    assert_eq!(pt(&d1, 0), (1, 1));
    assert_eq!(pt(&d1, 1), (1, 4));
    assert!(rebuilt_same(&g1, &d1, &prog, &mut w));

    // Order 2: LoopDown (older) then LoopUp (newer).
    // LoopDown drops 4/4 -> 1/4; LoopUp raises both 1/1 -> 4/1 and 1/4 -> 4/4.
    let mut g2 = Box::new(St::EMPTY);
    let mut d2 = Box::new(Dv::ZERO);
    create(&mut g2, &mut d2, 0, CARD_BEAR, 0); // 1/1
    create(&mut g2, &mut d2, 1, CARD_BRUTE_UNIT, 0); // 4/4
    create(&mut g2, &mut d2, 2, CARD_LOOP_DOWN, 0); // older
    create(&mut g2, &mut d2, 3, CARD_LOOP_UP, 0); // newer
    pull_all(&g2, &mut d2, &prog, &mut w);
    assert_eq!(pt(&d2, 0), (4, 1));
    assert_eq!(pt(&d2, 1), (4, 4));
    assert!(rebuilt_same(&g2, &d2, &prog, &mut w));
}

/// CR 613.8c: waits re-evaluate after each application. War Chant (oldest:
/// +2/+0), ChainMid (middle: power >= 5 -> +0/+1), ChainTop (newest: power >= 3
/// -> +2/+0). At step 1, ChainTop does not reach the 1/1 bear yet so ChainMid
/// does not wait for it; War Chant applies first (bear -> 3/1), after which
/// ChainTop reaches the bear and ChainMid waits for ChainTop -> 5/2.
#[test]
fn waits_are_reevaluated_after_each_application_613_8c() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_BEAR, 0); // 1/1
    create(&mut g, &mut d, 1, CARD_WAR_CHANT, 0); // oldest: +2/+0
    create(&mut g, &mut d, 2, CARD_CHAIN_MID, 0); // middle: power >= 5 -> +0/+1
    create(&mut g, &mut d, 3, CARD_CHAIN_TOP, 0); // newest: power >= 3 -> +2/+0
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(
        pt(&d, 0),
        (5, 2),
        "613.8c: after War Chant applies, ChainMid waits for ChainTop"
    );
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}

/// Without a dependent pair (`PT_REACHED` clear), `walk_layers` takes the plain
/// loop and runs zero trials. Adding a power-reading consumer beside a writer
/// sets `PT_REACHED` and runs trials.
#[test]
fn a_game_without_pt_reach_takes_the_plain_loop() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.write().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_BEAR, 0); // 1/1
    create(&mut g, &mut d, 1, CARD_WAR_CHANT, 0); // +2/+0
    create(&mut g, &mut d, 2, CARD_ANTHEM, 0); // +1/+1
    #[cfg(debug_assertions)]
    let before = chars::trial_count();
    pull_all(&g, &mut d, &prog, &mut w);
    #[cfg(debug_assertions)]
    assert_eq!(
        chars::trial_count() - before,
        0,
        "plain loop must run no trial when PT_REACHED is clear"
    );
    assert_eq!(special(&d) & SP_PT_REACHED, 0);
    assert_eq!(pt(&d, 0), (4, 2));

    // Adding a power-filtered consumer and a writer newer than it sets
    // PT_REACHED and runs trials. (A consumer newer than every writer is taken
    // last without one.)
    create(&mut g, &mut d, 3, CARD_BANNER, 0);
    create(&mut g, &mut d, 4, CARD_WAR_CHANT, 0);
    #[cfg(debug_assertions)]
    let before_dep = chars::trial_count();
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(special(&d) & SP_PT_REACHED, SP_PT_REACHED);
    #[cfg(debug_assertions)]
    assert!(
        chars::trial_count() > before_dep,
        "dependent pair must run trial"
    );
    assert_eq!(pt(&d, 0), (6, 3));
}

/// `Op::ModPtCount` counts objects by types (fixed by layer 4), so it is a
/// producer of power in layer 7c: an older power-threshold static waits for it.
#[test]
fn mod_pt_count_is_a_provider_of_power_in_7c() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_BEAR, 0); // 1/1
    create(&mut g, &mut d, 1, CARD_BEAR, 0); // 1/1 (2 creatures -> +2/+0)
    create(&mut g, &mut d, 2, CARD_BANNER, 0); // older: power >= 3 -> +0/+1
    create(&mut g, &mut d, 3, CARD_COUNT_PUMP, 0); // newer: ModPtCount +1/+0 per creature
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(special(&d) & SP_PT_REACHED, SP_PT_REACHED);
    assert_eq!(
        pt(&d, 0),
        (3, 2),
        "613.8a: older Banner waits for newer ModPtCount"
    );
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}

/// A newer layer-7c resolution record (`CeRecord`, +2/+0 to the bear) is a
/// provider for an older power-filtered static.
#[test]
fn resolution_pump_record_is_a_provider_for_older_static() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let bear = create(&mut g, &mut d, 0, CARD_BEAR, 0); // 1/1
    create(&mut g, &mut d, 1, CARD_BANNER, 0); // older static: power >= 3 -> +0/+1
    add_record(&mut g, &mut d, bear, bear, ROUTINE_PUMP_REC, 0); // newer record: +2/+0
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(special(&d) & SP_PT_REACHED, SP_PT_REACHED);
    assert_eq!(pt(&d, 0), (3, 2));
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}

/// Pins the existing counter timing (`counter_pt` runs after the sublayer 7c
/// entry loop):
/// - A 7c power-reading filter (Brute Banner, power >= 3 -> +0/+1) does NOT see
///   `+1/+1` counters on the creature: a 1/1 with two `+1/+1` counters misses
///   the 7c filter and ends up 3/3 (not 3/4).
/// - A 7d power-reading filter (`Switch`, power >= 3) runs after `counter_pt`
///   and DOES see `+1/+1` counters: a 1/2 with two `+1/+1` counters becomes 3/4
///   at the end of 7c, then switches in 7d to 4/3.
#[test]
fn counters_apply_after_7c_entries_pinned() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut w = Box::new(Scratch::ZERO);

    // 7c filter does not see +1/+1 counters (even with PT_REACHED active).
    let mut g1 = Box::new(St::EMPTY);
    let mut d1 = Box::new(Dv::ZERO);
    let bear = create(&mut g1, &mut d1, 0, CARD_BEAR, 0); // 1/1
    add_plus_counters(&mut g1, &mut d1, bear, 2); // +2/+2 in counter_pt
    create(&mut g1, &mut d1, 1, CARD_BANNER, 0); // 7c: power >= 3 -> +0/+1
    pull_all(&g1, &mut d1, &prog, &mut w);
    assert_eq!(
        pt(&d1, 0),
        (3, 3),
        "counter_pt runs after 7c entries, so 7c power filter does not see +1/+1 counters"
    );
    assert!(rebuilt_same(&g1, &d1, &prog, &mut w));

    // 7d filter runs after counter_pt and sees +1/+1 counters.
    let mut g2 = Box::new(St::EMPTY);
    let mut d2 = Box::new(Dv::ZERO);
    let odd = create(&mut g2, &mut d2, 0, CARD_ODD_UNIT, 0); // 1/2
    add_plus_counters(&mut g2, &mut d2, odd, 2); // 3/4 after counter_pt
    create(&mut g2, &mut d2, 1, CARD_SWITCH_BIG, 0); // 7d: switch if power >= 3
    pull_all(&g2, &mut d2, &prog, &mut w);
    assert_eq!(
        pt(&d2, 0),
        (4, 3),
        "7d runs after counter_pt, so 7d power filter sees +1/+1 counters"
    );
    assert!(rebuilt_same(&g2, &d2, &prog, &mut w));
}

/// An incremental refresh that dirties only a 4/4 still observes a 7b
/// dependency caused by a 1/1 on the board (whose membership in "power >= 3 ->
/// 5/5" changes under "all -> 3/3") and matches a full rebuild.
#[test]
fn incremental_refresh_matches_rebuild_across_cluster() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_BEAR, 0); // 1/1: moves into older's scope after newer
    let brute = create(&mut g, &mut d, 1, CARD_BRUTE_UNIT, 0); // 4/4
    create(&mut g, &mut d, 2, CARD_SET_FIVE_IF_BIG, 0); // older 7b: power >= 3 -> 5/5
    create(&mut g, &mut d, 3, CARD_SET_THREE, 0); // newer 7b: all -> 3/3
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(pt(&d, 0), (5, 5));
    assert_eq!(pt(&d, 1), (5, 5));

    // Dirty only the 4/4 with a +1/+1 counter.
    add_plus_counters(&mut g, &mut d, brute, 1);
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(pt(&d, 1), (6, 6));
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}

/// CR 613.8a, 613.6, 613.7: parts of one multi-part effect never depend on each
/// other. An older multi-part 7b static (base 5/5 for a creature with power and
/// toughness 2 or less) and a newer single-part 7b static (base power 1) apply
/// in timestamp order: 5/5, then power 1. A spurious cycle between the two parts
/// lets the newer static jump ahead and ends 5/5.
#[test]
fn multi_part_layer7_effect_does_not_depend_on_itself() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut w = Box::new(Scratch::ZERO);
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    create(&mut g, &mut d, 0, CARD_BEAR, 0); // 1/1
    create(&mut g, &mut d, 1, CARD_SET_FIVE_IF_SMALL, 0); // older, two 7b parts
    create(&mut g, &mut d, 2, CARD_SET_PWR_ONE, 0); // newer 7b: base power 1
    let armed = gx_alloc::check::arm();
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        pt(&d, 0),
        (1, 5),
        "613.6: one multi-part effect (5/5), then base power 1"
    );
    assert!(rebuilt_same(&g, &d, &prog, &mut w));

    // A lone multi-part 7b static is no pair: `PT_REACHED` stays clear.
    let mut g2 = Box::new(St::EMPTY);
    let mut d2 = Box::new(Dv::ZERO);
    create(&mut g2, &mut d2, 0, CARD_BEAR, 0);
    create(&mut g2, &mut d2, 1, CARD_SET_FIVE_IF_SMALL, 0);
    pull_all(&g2, &mut d2, &prog, &mut w);
    assert_eq!(special(&d2) & SP_PT_REACHED, 0, "613.6: not a pair");
    assert_eq!(pt(&d2, 0), (5, 5));
}

/// #1994 (CR 613.8a): a provider over more than 32 objects is tried window
/// by window, not stalled: with 70 bears (a member past every window edge)
/// the older Banner still waits for the newer War Chant on each bear,
/// nothing allocates, and a rebuild matches.
#[test]
fn more_than_thirty_two_trial_copies_are_tried_in_windows() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    for i in 0..70u32 {
        create(&mut g, &mut d, i, CARD_BEAR, 0);
    }
    create(&mut g, &mut d, 70, CARD_BANNER, 0);
    create(&mut g, &mut d, 71, CARD_WAR_CHANT, 0);
    let armed = gx_alloc::check::arm();
    let r = derive::pull(&*g, &mut *d, &prog, &mut *w, ViewId::Chars);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(r.err(), None);
    for si in [0, 31, 32, 63, 64, 69] {
        assert_eq!(pt(&d, si), (3, 2), "613.8a: bear {si}");
    }
    pull_all(&g, &mut d, &prog, &mut w);
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}

/// More than 32 layer-7c entries in one dependency run returns a counted
/// capacity stall.
#[test]
fn more_than_thirty_two_layer_seven_entries_returns_capacity_error() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_BEAR, 0);
    create(&mut g, &mut d, 1, CARD_BANNER, 0);
    for i in 0..64u32 {
        create(&mut g, &mut d, 2 + i, CARD_WAR_CHANT, 0);
    }
    let r = derive::pull(&*g, &mut *d, &prog, &mut *w, ViewId::Chars);
    assert_eq!(r.err(), Some(DeriveError::Capacity(ViewId::Chars)));
}

/// CR 613.8a, 613.7: a multi-part layer-7b effect (`SetPower(5)` + `SetToughness(5)`)
/// is one atomic dependency node: an older dependent effect ("creatures with
/// power >= 4 have base toughness 1") waits for BOTH parts and then overwrites
/// toughness to 1 (`5/1`), rather than running between the two parts (`5/5`).
#[test]
fn multipart_set_power_and_toughness_applies_atomically_before_dependent_effect() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_BEAR, 0); // 1/1
    create(&mut g, &mut d, 1, CARD_SET_TGH_ONE_IF_4, 0); // older: power >= 4 -> toughness 1
    create(&mut g, &mut d, 2, CARD_SET_FIVE_TWO_PARTS, 0); // newer 2-part: SetPower(5) + SetToughness(5)
    let armed = gx_alloc::check::arm();
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(special(&d) & SP_PT_REACHED, SP_PT_REACHED);
    assert_eq!(
        pt(&d, 0),
        (5, 1),
        "613.8a: both parts of newer 5/5 effect apply before older power>=4 toughness-1 effect"
    );
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}

/// CR 613.8a: a multi-part layer-7b effect (`SetPower(5)` + `SetToughness(5)`)
/// is trial-applied as one whole effect, so an older effect reading BOTH power
/// and toughness (`power >= 4 && toughness >= 4` -> base P/T 2/2) depends on it
/// and applies after it (`2/2`), not before (`5/5`).
#[test]
fn joint_power_and_toughness_multipart_dependency_applies_provider_first() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_BEAR, 0); // 1/1
    create(&mut g, &mut d, 1, CARD_SET_TWO_IF_BIG_PT, 0); // older: power>=4 && toughness>=4 -> 2/2
    create(&mut g, &mut d, 2, CARD_SET_FIVE_TWO_PARTS, 0); // newer 2-part: SetPower(5) + SetToughness(5)
    let armed = gx_alloc::check::arm();
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(special(&d) & SP_PT_REACHED, SP_PT_REACHED);
    assert_eq!(
        pt(&d, 0),
        (2, 2),
        "613.8a: joint P+T trial sees 5/5 satisfies power>=4 && toughness>=4"
    );
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}
