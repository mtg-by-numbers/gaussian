//! The rule family's attack restrictions that name a defender
//! (`gx_front::lower::rule`, CR 508.1c, 802.3a): "can't attack you" lowers to
//! `CantAttackYou`, with `walkers` exactly when the card says "or planeswalkers
//! you control"; "can't attack unless defending player controls [a permanent]"
//! to `CantAttackUnless` of that permanent's filter. Everything else refuses
//! by shape.

gx_alloc::install!();

use gx_front::ir::change::Change;
use gx_front::ir::filter::Filter;
use gx_front::ir::rule::Rule;
use gx_front::json;
use gx_front::lower::rule;

fn change(attack: &str) -> Result<Change, String> {
    let text = format!(r#"{{"kind":"Rule","args":{{"Prohibit":{{"Attack":{attack}}}}}}}"#);
    rule::change(&json::parse(text.as_bytes()).expect("valid json")).expect("the rule family's")
}

const YOU: &str = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;

/// The release's shape of "unless defending player controls [filter]".
fn unless(filter: &str) -> String {
    format!(
        r#"{{"DefendingPlayers":{{"args":{{"binding":0,"condition":{{"args":{{"args":{{"left":{{"args":{{"args":{{"filter":{filter},"kind":"Permanent","scope":{{"Players":{{"players":{{"args":{{"args":0,"kind":"Bound"}},"kind":"One"}},"zone":"Battlefield"}}}}}},"kind":"Zone"}},"kind":"CountObjects"}},"test":{{"args":{{"comparison":"GreaterOrEqual","value":{{"args":1,"kind":"Constant"}}}},"kind":"Compare"}}}},"kind":"Compare"}},"kind":"Not"}}}},"kind":"Matching"}}}}"#
    )
}

#[test]
fn you_is_the_seat_alone_and_with_planeswalkers_is_both() {
    assert_eq!(
        change(&format!(r#"{{"Players":{YOU}}}"#)),
        Ok(Change::Rule(Box::new(Rule::CantAttackYou {
            walkers: false,
            owner: false
        })))
    );
    assert_eq!(
        change(&format!(r#"{{"PlayersAndPlaneswalkers":{YOU}}}"#)),
        Ok(Change::Rule(Box::new(Rule::CantAttackYou {
            walkers: true,
            owner: false
        })))
    );
}

/// CR 108.3, 508.1c: "can't attack its owner or planeswalkers its owner controls".
#[test]
fn the_owner_of_the_source_is_not_its_controller() {
    let owner = r#"{"args":{"args":{"kind":"Source"},"kind":"OwnerOf"},"kind":"One"}"#;
    for (set, walkers) in [("Players", false), ("PlayersAndPlaneswalkers", true)] {
        assert_eq!(
            change(&format!(r#"{{"{set}":{owner}}}"#)),
            Ok(Change::Rule(Box::new(Rule::CantAttackYou {
                walkers,
                owner: true
            })))
        );
    }
}

#[test]
fn unless_lowers_to_the_permanent_filter() {
    let island = unless(r#"{"args":"Island","kind":"Subtype"}"#);
    assert_eq!(
        change(&island),
        Ok(Change::Rule(Box::new(Rule::CantAttackUnless(
            Filter::Subtype("Island".into())
        ))))
    );
}

#[test]
fn another_defender_set_or_condition_refuses() {
    let owner =
        r#"{"Players":{"args":{"args":{"args":0,"kind":"Bound"},"kind":"OwnerOf"},"kind":"One"}}"#;
    assert_eq!(change(owner), Err("shape:rule attack who".into()));
    // At most so many is no quality of a player.
    let seven = unless(r#"{"args":"Island","kind":"Subtype"}"#).replace(
        r#""args":1,"kind":"Constant""#,
        r#""args":7,"kind":"Constant""#,
    );
    let few = seven.replace("GreaterOrEqual", "LessOrEqual");
    assert_ne!(few, seven);
    assert_eq!(change(&few), Err("shape:rule attack unless".into()));
    // Not bound to the defending player.
    let other = unless(r#"{"args":"Island","kind":"Subtype"}"#)
        .replace(r#""args":0,"kind":"Bound""#, r#""args":1,"kind":"Bound""#);
    assert_eq!(change(&other), Err("shape:rule attack unless".into()));
}
