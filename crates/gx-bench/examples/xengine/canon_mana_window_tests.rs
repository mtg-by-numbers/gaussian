//! The mana-window shapes the canonical plan pays: which source it takes among
//! the offered codes, what each one is worth, and the two refusals it reports.
//! The harness and the test book live in `canon_mana_tests.rs`.

use super::*;

#[test]
fn ref_order_beats_slot_order_on_land_tie() {
    // Higher slot (305) is created first -> lower canonical ref; lower slot (300)
    // is created second -> higher canonical ref. Canonical ties break by ref.
    let res = run_edge(
        CARD_G_BOLT,
        &[(305, CARD_GLADE), (300, CARD_GLADE)],
        false,
        false,
        false,
    );
    assert!(
        res.slots[0] > res.slots[1],
        "first land must have higher slot"
    );
    assert!(res.refs[0] < res.refs[1], "first land must have lower ref");
    assert!(
        res.tapped[0] && !res.tapped[1],
        "expected lower-ref (higher-slot) land tapped, got tapped={:?} slots={:?} refs={:?}",
        res.tapped,
        res.slots,
        res.refs
    );
}

#[test]
fn flexible_dual_land_and_zero_alloc_mana_window() {
    let res = run_edge(
        CARD_RG_BOLT,
        &[(300, CARD_DORK), (301, CARD_DUAL), (302, CARD_GLADE)],
        false,
        false,
        true,
    );
    assert!(!res.stopped);
    assert!(
        !res.tapped[0] && res.tapped[1] && res.tapped[2],
        "expected dual + land tapped and creature untapped, got {:?}",
        res.tapped
    );
    assert_eq!(
        res.allocs, 0,
        "planned mana window must perform zero heap allocations"
    );
}

#[test]
fn a_branched_source_pays_a_wider_locked_cost_without_a_fallback() {
    // `{2}{G}{G}` needs four units; three `{G}` lands, a `{G}` creature and the
    // five-ability conditional land are on the board. Each of the conditional
    // land's abilities settles its amount in a branch, so the plan must take
    // the unit both arms guarantee (CR 605.3a) or it cannot see the fourth
    // unit at all, falls back to the greedy payment and taps the creature the
    // canonical set leaves alone (CR 601.2g: fewest creature sources). The
    // land proves two units on this board, so it pays two of the four.
    let res = run_edge(
        CARD_BIG,
        &[
            (300, CARD_DORK),
            (301, CARD_GLADE),
            (302, CARD_GLADE),
            (303, CARD_GLADE),
            (304, CARD_COND),
        ],
        false,
        true,
        false,
    );
    assert!(!res.stopped, "the payment must not stop:\n{}", res.trace);
    assert!(
        !res.tapped[0],
        "the canonical set prefers non-creature sources, so the creature stays untapped: {:?}",
        res.tapped
    );
    // The conditional land proves two green units (CR 605.3a), so three
    // sources pay the four units, and of the three `{G}` lands the canonical
    // set takes the two of lowest ref (CR 601.2g: fewest sources, then refs).
    let mut lands = [1usize, 2, 3];
    lands.sort_by_key(|&i| res.refs[i]);
    assert!(
        res.tapped[4] && res.tapped[lands[0]] && res.tapped[lands[1]] && !res.tapped[lands[2]],
        "expected the conditional land and the two lowest-ref lands tapped, got {:?} refs {:?}",
        res.tapped,
        res.refs
    );
    assert!(
        !res.trace.contains("mana plan fallback"),
        "the plan pays this window, so it notes no fallback:\n{}",
        res.trace
    );
}

#[test]
fn a_branched_source_counts_the_unit_both_arms_guarantee() {
    // `{G}{G}` from one `{G}` land and one land whose single ability adds two
    // green units in one arm and one in the other. The plan may count the unit
    // both arms add and no more (CR 605.3a): summing the ability's words would
    // claim three, so it would try to pay with that source alone, the payment
    // would come up a unit short and the window would take the greedy path.
    let res = run_edge(
        CARD_GG,
        &[(300, CARD_BRANCH), (301, CARD_GLADE)],
        false,
        true,
        false,
    );
    assert!(!res.stopped, "the payment must not stop:\n{}", res.trace);
    assert!(
        res.tapped[0] && res.tapped[1],
        "expected both lands tapped, got {:?}",
        res.tapped
    );
    assert!(
        !res.trace.contains("mana plan fallback"),
        "the plan pays this window, so it notes no fallback:\n{}",
        res.trace
    );
}

#[test]
fn a_spells_only_source_is_in_the_plan_for_a_spell() {
    // `{G}{G}` from one `{G}` land and one land whose mana may be spent on
    // spells only: the cast admits that unit (CR 106.6), so the plan taps both
    // instead of leaving the second out and falling back to the greedy payment.
    let res = run_edge(
        CARD_GG,
        &[(300, CARD_ONLY_SPELLS), (301, CARD_GLADE)],
        false,
        true,
        false,
    );
    assert!(!res.stopped, "the payment must not stop:\n{}", res.trace);
    assert!(
        res.tapped[0] && res.tapped[1],
        "expected both lands tapped, got {:?}",
        res.tapped
    );
    assert!(
        !res.trace.contains("mana plan fallback"),
        "the plan pays this window, so it notes no fallback:\n{}",
        res.trace
    );
}

#[test]
fn a_source_whose_abilities_differ_in_restriction_is_in_the_plan() {
    // `{G}{G}` from one `{G}` land and one land with two one-unit abilities, an
    // unrestricted one and a spells-only one: the abilities' restriction classes
    // differ, which the plan must read as alternatives of the one source, not
    // refuse the window (CR 106.6, 605.3a).
    let res = run_edge(
        CARD_GG,
        &[(300, CARD_CAVERN), (301, CARD_GLADE)],
        false,
        true,
        false,
    );
    assert!(!res.stopped, "the payment must not stop:\n{}", res.trace);
    assert!(
        res.tapped[0] && res.tapped[1],
        "expected both lands tapped, got {:?}",
        res.tapped
    );
    assert!(
        !res.trace.contains("mana plan fallback"),
        "the plan pays this window, so it notes no fallback:\n{}",
        res.trace
    );
}

#[test]
fn tap_reserve_bar_excludes_source_from_mana_plan() {
    // CARD_RELIC has lower ref than CARD_GLADE and can tap for {G}, but its own
    // `{1}, {T}` activation reserves it via `Bar`, so CARD_GLADE pays `{1}` and
    // CARD_RELIC pays `{T}`.
    let res = run_edge(
        CARD_FILLER,
        &[(300, CARD_RELIC), (301, CARD_GLADE)],
        true,
        false,
        false,
    );
    assert!(!res.stopped);
    assert!(res.refs[0] < res.refs[1]);
    assert!(
        res.tapped[0] && res.tapped[1],
        "expected relic ({{T}} cost) and glade ({{1}} mana) both tapped, got {:?}",
        res.tapped
    );
}

#[test]
fn cap_exceeded_falls_back_and_notes_exception_without_stopping() {
    let board: Vec<(u32, u16)> = (0..25u32).map(|k| (300 + k, CARD_GLADE)).collect();
    // A source with a counter is like no other, so none is spare.
    let how = (false, true, false);
    let res = run_book_after(&EdgeBook::new(), CARD_G_BOLT, &board, how, |s, _, b| {
        b.slots.iter().for_each(|&slot| put_counters(s, slot, 9, 1));
    });
    assert!(
        !res.stopped,
        "mana plan cap fallback must be a note, not a stop"
    );
    assert_eq!(
        res.tapped.iter().filter(|&&t| t).count(),
        1,
        "expected exactly one land tapped via fallback"
    );
    assert!(
        res.tapped[0],
        "expected lowest-ref land tapped via fallback"
    );
    let has_note = res.trace.lines().any(|line| {
        matches!(
            parse_line(line),
            Ok(Record::Exception(e))
                if e.class == ExceptionClass::Unencodable && e.detail == "mana plan fallback: cands"
        )
    });
    assert!(
        has_note,
        "expected unencodable fallback note in trace:\n{}",
        res.trace
    );
}

#[test]
fn a_tap_and_sacrifice_source_is_the_plans_second_pass() {
    // `{G}` with one source on offer: a land whose `{T}` ability sacrifices it
    // (CR 605.1a, 701.21a). No set of `{T}`-only sources pays, so the second
    // pass admits it, once (CR 601.2g).
    let res = run_edge(CARD_G_BOLT, &[(300, CARD_SAC)], false, true, false);
    assert!(!res.stopped, "the payment must not stop:\n{}", res.trace);
    assert!(
        !res.trace.contains("mana plan fallback"),
        "the plan pays this window, so it notes no fallback:\n{}",
        res.trace
    );
}

#[test]
fn a_window_a_tap_only_set_pays_never_takes_the_sacrifice_source() {
    // The first pass finds the land, so the sacrifice source is not offered to
    // the plan and is left on the battlefield untapped.
    let res = run_edge(
        CARD_G_BOLT,
        &[(300, CARD_SAC), (301, CARD_GLADE)],
        false,
        true,
        false,
    );
    assert!(!res.stopped, "the payment must not stop:\n{}", res.trace);
    assert!(
        !res.tapped[0] && res.tapped[1],
        "expected only the plain land tapped, got {:?}",
        res.tapped
    );
    assert!(
        !res.trace.contains("mana plan fallback"),
        "the plan pays this window:\n{}",
        res.trace
    );
}

#[test]
fn a_two_unit_proved_arm_alone_pays_the_locked_cost_without_a_fallback() {
    // `{G}{G}` with a `{G}` creature and the five-ability conditional land. The
    // land's green ability proves two units on this board (CR 605.3a), so it
    // pays alone, and the canonical set has one source and no creature (CR
    // 601.2g). The per-key minimum of its two arms is one unit, with which no
    // set of fewer than both sources pays and the plan used to find none.
    let res = run_edge(
        CARD_GG,
        &[(300, CARD_DORK), (301, CARD_COND)],
        false,
        true,
        false,
    );
    assert!(!res.stopped, "the payment must not stop:\n{}", res.trace);
    assert!(
        !res.trace.contains("mana plan fallback"),
        "the plan pays this window, so it notes no fallback:\n{}",
        res.trace
    );
    assert!(
        !res.tapped[0] && res.tapped[1],
        "expected the conditional land alone tapped, got {:?}",
        res.tapped
    );
}

#[test]
fn the_only_source_with_a_two_unit_arm_pays_a_two_unit_cost() {
    let res = run_edge(CARD_GG, &[(300, CARD_COND)], false, true, false);
    assert!(!res.stopped, "the payment must not stop:\n{}", res.trace);
    assert!(
        !res.trace.contains("mana plan fallback"),
        "the plan pays this window, so it notes no fallback:\n{}",
        res.trace
    );
    assert!(res.tapped[0], "expected the conditional land tapped");
}

#[test]
fn a_mana_ability_with_a_mana_cost_is_planned_with_the_source_that_pays_it() {
    // `{3}` with a creature whose `{T}` ability costs `{U}` and adds `{C}{C}{C}`
    // (CR 605.1a), and one Island: the lands alone cannot pay, so the creature
    // and the Island that pays its cost are one source (CR 601.2g, 605.3a).
    let res = run_edge(
        CARD_THREE,
        &[(300, CARD_WIZ), (301, CARD_ISLE)],
        false,
        true,
        false,
    );
    assert!(!res.stopped, "the payment must not stop:\n{}", res.trace);
    assert_eq!(res.tapped, [true, true], "{}", res.trace);
    assert!(
        !res.trace.contains("mana plan fallback"),
        "the plan pays this window, so it notes no fallback:\n{}",
        res.trace
    );
}

#[test]
fn the_costed_source_taps_the_fewest_sources_and_the_lowest_ref_payer() {
    // Two Islands: the creature plus one Island pay `{3}`, and the Island with
    // the lower ref is the one that pays its cost.
    let res = run_edge(
        CARD_THREE,
        &[(300, CARD_WIZ), (301, CARD_ISLE), (302, CARD_ISLE)],
        false,
        true,
        false,
    );
    assert!(!res.stopped, "the payment must not stop:\n{}", res.trace);
    assert_eq!(res.tapped, [true, true, false], "{}", res.trace);
    assert!(
        !res.trace.contains("mana plan fallback"),
        "no fallback:\n{}",
        res.trace
    );
}

#[test]
fn lands_that_pay_leave_the_costed_creature_untapped() {
    // Three Islands pay `{3}` alone: fewest creature sources, so the creature
    // is not used even though it would tap fewer sources (CR 601.2g).
    let res = run_edge(
        CARD_THREE,
        &[
            (300, CARD_WIZ),
            (301, CARD_ISLE),
            (302, CARD_ISLE),
            (303, CARD_ISLE),
        ],
        false,
        true,
        false,
    );
    assert!(!res.stopped, "the payment must not stop:\n{}", res.trace);
    assert_eq!(res.tapped, [false, true, true, true], "{}", res.trace);
    assert!(
        !res.trace.contains("mana plan fallback"),
        "no fallback:\n{}",
        res.trace
    );
}

#[test]
fn a_hybrid_way_a_tap_only_set_pays_beats_an_earlier_way_only_a_sacrifice_source_pays() {
    // `{1}{G/U}` (CR 107.4e) with a green source that sacrifices itself and two
    // blue lands. The first way, green, is payable only with the sacrifice
    // source, so the announce takes the second way, blue: the plan taps the two
    // lands and keeps the source (grain rule 2; CR 601.2b, 601.2g).
    let mut book = EdgeBook::new();
    book.hybrid = [FlexPip::hybrid(4, 1)];
    let res = run_book(
        &book,
        CARD_HYBRID,
        &[(300, CARD_SAC), (301, CARD_ISLE), (302, CARD_ISLE)],
        (false, true, false),
    );
    assert!(!res.stopped, "the payment must not stop:\n{}", res.trace);
    assert_eq!(
        res.tapped,
        [false, true, true],
        "only the lands are tapped:\n{}",
        res.trace
    );
}

#[test]
fn a_hybrid_with_no_tap_only_way_takes_its_first_way_and_the_sacrifice_source() {
    // The same cast with one blue land: no way is paid without the source, so
    // the first way, green, is taken and the source pays it.
    let mut book = EdgeBook::new();
    book.hybrid = [FlexPip::hybrid(4, 1)];
    let res = run_book(
        &book,
        CARD_HYBRID,
        &[(300, CARD_SAC), (301, CARD_ISLE)],
        (false, true, false),
    );
    assert!(!res.stopped, "the payment must not stop:\n{}", res.trace);
    // The source is sacrificed, not tapped, so only the land shows as tapped.
    assert_eq!(res.tapped, [false, true], "{}", res.trace);
}

#[path = "canon_mana_window_3727_book.rs"]
mod book_3727;

mod plan_3727 {
    use super::book_3727::*;
    use super::*;

    #[test]
    fn a_conditional_one_or_two_source_unproved_by_static_scan_pays_two_without_fallback() {
        let b = [(300, DORK_G), (301, COND_ONE_OR_TWO), (302, FOREST)];
        assert_clean(
            &run_3727(SP_GGG, &b, |s, _, bd| put_counters(s, bd.slots[1], 9, 1)),
            &[false, true, true],
        );
        assert_clean(&run_3727(SP_GGG, &b, |_, _, _| {}), &[true, true, true]);
    }

    #[test]
    fn a_costed_source_whose_amount_equals_its_power_pays_without_fallback() {
        assert_clean(
            &run_3727(
                SP_THREE,
                &[(300, COSTED_POWER), (301, ISLAND)],
                |_, _, _| {},
            ),
            &[true, true],
        );
    }

    #[test]
    fn a_costed_source_whose_amount_equals_greatest_power_pays_without_fallback() {
        let b = [(300, COSTED_MAX_POWER), (301, BEAST_3), (302, ISLAND)];
        assert_clean(&run_3727(SP_THREE, &b, |_, _, _| {}), &[true, false, true]);
    }

    #[test]
    fn a_conditional_source_beside_a_second_stage_source_uses_its_own_window_code() {
        assert_clean(
            &run_3727(SP_GB, &[(300, TAP_SAC), (301, SPLIT_UB)], |_, _, _| {}),
            &[true, true],
        );
    }

    #[test]
    fn two_forage_sources_sharing_one_food_do_not_overcommit_and_rollback() {
        let b = [
            (300, FORAGE_WU),
            (301, FORAGE_WU),
            (302, FOOD),
            (303, PLAINS),
            (304, PLAINS),
        ];
        assert_clean(
            &run_3727(SP_WWUU, &b, |_, _, _| {}),
            &[true, false, false, true, true],
        );
    }

    #[test]
    fn two_forage_sources_sharing_three_graveyard_cards_do_not_overcommit_and_rollback() {
        let b = [
            (300, FORAGE_WU),
            (301, FORAGE_WU),
            (302, FOOD),
            (303, PLAINS),
            (304, PLAINS),
        ];
        assert_clean(
            &run_3727(SP_WWUU, &b, |s, _, bd| {
                move_to_yard_and_fill(s, bd.slots[2], 2)
            }),
            &[true, false, false, true, true],
        );
        assert_clean(
            &run_3727(SP_WWUU, &b, |s, _, bd| {
                move_to_yard_and_fill(s, bd.slots[2], 5)
            }),
            &[true, true, false, false, false],
        );
    }

    #[test]
    fn a_forage_source_with_life_cost_and_a_mana_food_plan_without_fallback() {
        assert_clean(
            &run_3727(SP_GG, &[(300, FORAGE_LIFE), (301, FOOD)], |_, _, _| {}),
            &[true, false],
        );
        assert_clean(
            &run_3727(
                SP_THREE,
                &[(300, FORAGE_GG), (301, MANA_FOOD)],
                |_, _, _| {},
            ),
            &[true, false],
        );
    }
}
