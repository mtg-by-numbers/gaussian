//! Unless payments as something resolves (CR 118.12, 601.2h): the sources `canon_map::unless_payers` lets pay one
//! (#3913). Included by `test_canon_map.rs`; never links the third-party engine.

use super::*;

/// A tap an option names, as a payment step takes it.
fn tap(source: u16, produces: &[usize]) -> PaySource {
    PaySource { opt: true, ..src(source, produces) }
}

/// The sources the rule pays an unless cost from, every one of them mana that may pay it.
fn payers(sources: &[PaySource], costed: &[bool]) -> Vec<PaySource> {
    let pays = vec![true; sources.len()];
    sources.iter().zip(unless_payers(sources, costed, &pays)).filter(|(_, keep)| *keep).map(|(s, _)| *s).collect()
}

/// The engine owes {1} more of an unless {2} with one green floating: what it owes is already net of that green. Counted
/// again, the green pays the rest; the payment was posed, chosen, found unpayable and declined (CR 118.12), where
/// gaussian, which asks a payment only when it can be paid, asked nothing.
#[test]
fn unless_owed_net_of_the_pool_counts_floating_mana_once() {
    let one = Owed { generic: 1, ..Owed::default() };
    let floating = src(POOL_REF, &[G]);
    assert!(has_payable_plan(&one, &[], &[floating], &[], 20), "counted a second time, the floating green pays");
    assert_eq!(unless_payers(&[floating], &[false], &[true]), [false]);
    assert!(!has_payable_plan(&one, &[], &payers(&[floating], &[false]), &[], 20));
    // A land the engine offers to tap still pays it, and is the one step.
    let forest = tap(0x10, &[G]);
    let kept = payers(&[floating, forest], &[false, false]);
    assert_eq!(kept, [forest]);
    assert_eq!(plan_payment(&one, &kept), Some(vec![(0, None)]));
    // Mana that cannot pay a cost that is no cast's or activation's (CR 106.6) is none either.
    assert_eq!(unless_payers(&[forest], &[false], &[false]), [false]);
}

/// {1} owed and the only source a land that turns one red or green into two (`{R/G}, {T}`): as a free tap it pays, the
/// engine takes the activation back (nothing pays its cost) and asks again, without end. Its units are costed, so no
/// plain payer, and the costed planner finds nothing for its cost: the payment cannot be made and is not asked.
#[test]
fn unless_mana_ability_that_costs_mana_pays_only_through_its_cost() {
    let one = Owed { generic: 1, ..Owed::default() };
    let two = vec![color_bit(R) | color_bit(G); 2];
    let half = |c: usize| {
        let mut colored = [0; 5];
        colored[c] = 1;
        CostedSource { source: 0x20, creature: false, cost: Owed { colored, ..Owed::default() }, yields: two.clone(), taps: true, cap: 1 }
    };
    let filters = [half(R), half(G)];
    let land = [tap(0x20, &[R, G]), tap(EXTRA_REF + 1, &[R, G])];
    assert!(has_payable_plan(&one, &[], &land, &[], 20), "as a free tap it pays");
    assert_eq!(unless_payers(&land, &[true, true], &[true, true]), [false, false]);
    assert!(!has_payable_plan(&one, &[], &payers(&land, &[true, true]), &filters, 20));
    // Beside a forest, the forest pays the {1} alone and the land is not tapped.
    let forest = tap(0x10, &[G]);
    let kept = payers(&[forest, land[0], land[1]], &[false, true, true]);
    assert_eq!(kept, [forest]);
    assert_eq!(plan_payment(&one, &kept), Some(vec![(0, None)]));
    // Owed {2}, the forest pays the land's cost and the land pays the {2} (CR 605.3a).
    let two_owed = Owed { generic: 2, ..Owed::default() };
    assert!(!has_payable_plan(&two_owed, &[], &kept, &[], 20));
    assert!(has_payable_plan(&two_owed, &[], &kept, &filters, 20));
}
