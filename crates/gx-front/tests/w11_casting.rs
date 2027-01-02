//! The casting family (`gx_front::lower::casting`): a flashback permission, a
//! spell's own cost reduction and a mana-only additional cost lower to
//! `Ability::Casting` (CR 702.34a, 601.2f, 601.2b, 118.9); conditional costs, costs
//! with parts that are not mana and alternative costs are refused by shape.
//! The casting family edits this file alone.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{casting};
use gx_ir::ability::Ability;
use gx_ir::casting::{Casting, FlashCost};
use gx_ir::cost::CostPart;
use gx_ir::effect::Mana;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn lowered(x: &str) -> Casting {
    match casting::ability(&json(x)) {
        Some(Ok(Ability::Casting(c))) => *c,
        other => panic!("not a casting ability: {other:?}"),
    }
}

fn refusal(x: &str) -> String {
    match casting::ability(&json(x)) {
        Some(Err(e)) => e,
        other => panic!("not refused: {other:?}"),
    }
}

const OWNER: &str = r#"{"args":{"kind":"Source"},"kind":"OwnerOf"}"#;
const REQUIRE: &str = r#"{"args":[{"args":"Instant","kind":"CardType"},{"args":"Sorcery","kind":"CardType"}],"kind":"AnyOf"}"#;

/// A flashback permission with `cost` (the parts' JSON) from the owner's graveyard.
fn permission(cost: &str, origin: &str, zone: &str, leave: &str, require: &str) -> String {
    format!(
        r#"{{"Permission":{{"cost":{{"parts":[{cost}]}},"from":{{"Players":{{"players":{{"args":{OWNER},"kind":"One"}},"zone":"{zone}"}}}},"leave_stack":"{leave}","origin":"{origin}","player":{OWNER},"require":{require}}}}}"#
    )
}

fn flashback(cost: &str) -> String {
    permission(cost, "Flashback", "Graveyard", "Exile", REQUIRE)
}

const THREE_RED: &str = r#"{"Mana":[{"Generic":3},{"Color":"Red"}]}"#;

/// CR 702.34a: "Flashback {3}{R}".
#[test]
fn a_flashback_at_a_written_cost_lowers() {
    assert_eq!(
        lowered(&flashback(THREE_RED)),
        Casting::Flashback(FlashCost::Mana(vec![(None, 3), (Some(Mana::R), 1)]))
    );
}

/// CR 702.34a: "Flashback: its mana cost".
#[test]
fn a_flashback_at_the_printed_cost_lowers() {
    assert_eq!(
        lowered(&flashback(r#"{"ManaCostOf":{"kind":"Source"}}"#)),
        Casting::Flashback(FlashCost::Printed)
    );
}

/// A flashback whose cost has a part that is not mana is refused by shape.
#[test]
fn a_flashback_with_another_cost_part_is_refused() {
    let sac = r#"{"Sacrifice":{"choose":{"Exactly":{"args":1,"kind":"Constant"}},"objects":{"kind":"Any"}}}"#;
    assert_eq!(refusal(&flashback(sac)), "shape:flashback cost");
    let two = format!(
        r#"{{"Permission":{{"cost":{{"parts":[{THREE_RED},{sac}]}},"from":{{"Players":{{"players":{{"args":{OWNER},"kind":"One"}},"zone":"Graveyard"}}}},"leave_stack":"Exile","origin":"Flashback","player":{OWNER},"require":{REQUIRE}}}}}"#
    );
    assert_eq!(refusal(&two), "shape:flashback cost");
}

/// Another origin, zone, destination or card kind is not flashback (CR 702.34a).
#[test]
fn a_permission_that_is_not_flashback_is_refused() {
    let p = |origin, zone, leave, require| permission(THREE_RED, origin, zone, leave, require);
    assert_eq!(
        refusal(&p("BeamMeUp", "Graveyard", "Exile", REQUIRE)),
        "shape:cast permission"
    );
    assert_eq!(
        refusal(&p("Flashback", "Exile", "Exile", REQUIRE)),
        "shape:cast permission"
    );
    assert_eq!(
        refusal(&p("Flashback", "Graveyard", "Graveyard", REQUIRE)),
        "shape:cast permission"
    );
    let creature = r#"{"args":"Creature","kind":"CardType"}"#;
    assert_eq!(
        refusal(&p("Flashback", "Graveyard", "Exile", creature)),
        "shape:cast permission"
    );
}

/// CR 107.4e, 702.34a: a hybrid symbol in a flashback cost is kept as one choice of two colours.
#[test]
fn a_flashback_with_a_hybrid_symbol_lowers() {
    let hybrid = r#"{"Mana":[{"Hybrid":["White","Black"]}]}"#;
    let Casting::Flashback(FlashCost::Cost(cost)) = lowered(&flashback(hybrid)) else {
        panic!("not a flashback at a cost of its own");
    };
    let [CostPart::Mana(mana)] = cost.parts.as_slice() else {
        panic!("not one mana part: {:?}", cost.parts);
    };
    assert_eq!((mana.flex.len(), mana.pips, mana.generic), (1, [0; 6], 0));
}

/// A symbol that no reader names in a flashback cost is refused by shape.
#[test]
fn a_flashback_symbol_no_reader_names_is_refused() {
    let unknown = r#"{"Mana":[{"NoSuchSymbol":1}]}"#;
    assert_eq!(refusal(&flashback(unknown)), "shape:flashback cost");
}

/// CR 601.2f, 118.7: "This spell costs {1} less".
#[test]
fn a_reduction_of_the_spell_itself_lowers() {
    let x = r#"{"ReduceCost":[{"amount":{"args":1,"kind":"Constant"},"color":null}]}"#;
    assert_eq!(lowered(x), Casting::ReduceSelf(vec![(None, 1)]));
    let red = r#"{"ReduceCost":[{"amount":{"args":2,"kind":"Constant"},"color":"Red"}]}"#;
    assert_eq!(lowered(red), Casting::ReduceSelf(vec![(Some(Mana::R), 2)]));
}

/// CR 601.2f, 118.7a: an amount that is a number no reader names keeps that
/// number's own refusal.
#[test]
fn a_reduction_that_counts_is_refused() {
    let x = r#"{"ReduceCost":[{"amount":{"args":{"kind":"AbilityController"},"kind":"DevotionTo"},"color":null}]}"#;
    assert_eq!(refusal(x), "Expr::DevotionTo");
}

/// CR 601.2f, 700.8: "costs {1} less for each creature in your party" lowers to a
/// value reduction of the controller's party size; the compiler serves only that
/// value and refuses any other by name (`engine:value reduction`).
#[test]
fn a_party_reduction_lowers_to_a_value() {
    let x = r#"{"ReduceCost":[{"amount":{"args":{"kind":"AbilityController"},"kind":"PartySize"},"color":null}]}"#;
    assert!(matches!(lowered(x), Casting::ReduceByValue(_)));
}

/// CR 601.2b, 601.2f: an additional cost of mana only joins the total.
#[test]
fn a_mana_only_additional_cost_lowers() {
    let x = r#"{"AdditionalCost":{"cost":{"parts":[{"Mana":[{"Generic":2}]}]},"optional":false,"repetition":"Once"}}"#;
    assert_eq!(lowered(x), Casting::AdditionalMana(vec![(None, 2)]));
}

/// An additional cost with a part that is not mana, or an optional one, is refused by shape.
#[test]
fn an_additional_cost_with_other_parts_is_refused() {
    let sac = r#"{"AdditionalCost":{"cost":{"parts":[{"Sacrifice":{"choose":{"Exactly":{"args":1,"kind":"Constant"}},"objects":{"kind":"Any"}}}]},"optional":false,"repetition":"Once"}}"#;
    assert_eq!(refusal(sac), "shape:additional cost parts");
    let optional = r#"{"AdditionalCost":{"cost":{"parts":[{"Mana":[{"Generic":2}]}]},"optional":true,"repetition":"Once"}}"#;
    assert_eq!(refusal(optional), "shape:additional cost parts");
}

/// Conditional costs are refused by shape; a keyword cost branch (kicker)
/// too. An alternative cost now lowers (see `alternative_cost.rs`).
#[test]
fn conditional_costs_are_refused() {
    let cond = r#"{"If":{"condition":{"kind":"Always"},"rule":{"ReduceCost":[]}}}"#;
    assert_eq!(refusal(cond), "Condition::Always");
    let branch = r#"{"cost":{"parts":[]},"keyword":"Kicker","paid":{}}"#;
    assert_eq!(refusal(branch), "shape:conditional cast cost");
}

/// Any other casting rule (spending mana as any type) is not this family's:
/// `None`, today's refusal by its kind.
#[test]
fn other_casting_rules_are_not_ours() {
    assert!(casting::ability(&json(r#""SpendAsThoughAnyType""#)).is_none());
}

/// CR 601.3c, 702.8a: "as though it had flash if you pay {2} more"
/// (`9f5277e8`) lowers to `Casting::FlashFor` with the surcharge; a flash
/// rule whose cost is not mana refuses by name.
#[test]
fn flash_for_more_lowers_to_its_surcharge() {
    let x = r#"{"Flash":{"additional_cost":{"parts":[{"Mana":[{"Generic":2}]}]}}}"#;
    assert_eq!(lowered(x), Casting::FlashFor(vec![(None, 2)]));
    assert_eq!(
        refusal(r#"{"Flash":{"additional_cost":null}}"#),
        "shape:flash cost"
    );
}
