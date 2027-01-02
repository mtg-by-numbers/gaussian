//! The M1T-8 lane's lowering (`gx_front::lower::replace_made`; CR 615.1,
//! 615.3, 508.1b): a resolving spell's "prevent all combat damage that would
//! be dealt this turn by non-Spider creatures" lowers to
//! `Effect::CreateShield` with that source filter, and "attacking you" in a
//! filter lowers to `Filter::AttackingPlayer(Relation::You)` — the seat the
//! creature attacks, not merely "attacking" (CR 508.1b). Any other shape of
//! either keeps today's refusal.

gx_alloc::install!();

use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_front::ir::shield::CreatedShield;
use gx_front::ir::value::Value as Num;
use gx_front::json::{Value, parse};
use gx_front::lower::{ability, filter};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The ability's own controller, as the release writes "you".
const YOU: &str = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;

/// A `CreateReplacement` of `event`, with body `body`, `duration` and
/// `limit`.
fn created(event: &str, body: &str, duration: &str, limit: &str) -> Value {
    json(&format!(
        r#"{{"kind":"CreateReplacement","args":{{
            "body":{{"instructions":[{body}]}},
            "duration":{duration:?},
            "event":{event},
            "limit":{limit:?}}}}}"#
    ))
}

/// A `Damage` replacement event.
fn damage(sources: &str, kind: &str, recipients: &str, source_kind: &str) -> String {
    format!(
        r#"{{"Damage":{{"grouping":"SourceRecipient","kind":{kind:?},
            "recipients":{recipients:?},"source_kind":{source_kind:?},
            "sources":{sources},"subject":"Recipient"}}}}"#
    )
}

/// The body of the release's shield: one `ModifyEvent` `PreventDamage`.
const PREVENT: &str = r#"{"kind":"Effect","args":{"operation":{"args":{"change":{"PreventDamage":"All"}},"kind":"ModifyEvent"},"result":4294967294}}"#;

/// "Creatures that are not Spiders", as the release writes it.
const NON_SPIDERS: &str = r#"{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":"Spider","kind":"Subtype"},"kind":"Not"}],"kind":"AllOf"}"#;

/// The source filter the release's shield names: creatures that are not
/// Spiders.
fn non_spiders() -> Filter {
    Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Not(Box::new(Filter::Subtype("Spider".to_owned()))),
    ])
}

/// `ObjectFilter::AttackingDefender { Players: <players> }`.
fn attacking_defender(players: &str) -> String {
    format!(r#"{{"args":{{"Players":{players}}},"kind":"AttackingDefender"}}"#)
}

#[test]
fn the_release_shield_lowers_to_a_created_shield() {
    let op = json(&format!(
        r#"{{"kind":"CreateReplacement","args":{{
            "body":{{"instructions":[{PREVENT}]}},
            "duration":"EndOfTurn",
            "event":{},
            "limit":"UntilExpired"}}}}"#,
        damage(NON_SPIDERS, "Combat", "Any", "Permanent")
    ));
    let got = ability::effect(&op).expect("the shield lowers");
    assert_eq!(
        got,
        Effect::CreateShield(Box::new(CreatedShield {
            sources: non_spiders(),
            combat_only: true,
            gain_prevented: false,
        }))
    );
}

#[test]
fn a_non_combat_shield_is_created_too() {
    let op = created(
        &damage(NON_SPIDERS, "Any", "Any", "Permanent"),
        PREVENT,
        "EndOfTurn",
        "UntilExpired",
    );
    let Effect::CreateShield(shield) = ability::effect(&op).expect("the shield lowers") else {
        panic!("not a shield");
    };
    assert!(!shield.combat_only, "every damage, combat included");
    assert_eq!(shield.sources, non_spiders());
}

#[test]
fn every_other_replacement_keeps_its_refusal() {
    // A limited duration is another effect: today's refusal by the
    // operation's own kind, not a shield.
    for (event, duration, limit) in [
        (
            damage(NON_SPIDERS, "Combat", "Any", "Permanent"),
            "Indefinite",
            "UntilExpired",
        ),
        (
            damage(NON_SPIDERS, "Combat", "Any", "Permanent"),
            "EndOfTurn",
            "NextOccurrence",
        ),
        // One recipient, not any: a different effect.
        (
            damage(
                NON_SPIDERS,
                "Combat",
                r#"{"Objects":{"args":"Creature","kind":"CardType"}}"#,
                "Permanent",
            ),
            "EndOfTurn",
            "UntilExpired",
        ),
        // Only spells, not permanents, as sources.
        (
            damage(NON_SPIDERS, "Combat", "Any", "Spell"),
            "EndOfTurn",
            "UntilExpired",
        ),
        // `source_kind: Any` with a filtered source set stays refused by shape.
        (
            damage(NON_SPIDERS, "Combat", "Any", "Any"),
            "EndOfTurn",
            "UntilExpired",
        ),
    ] {
        let op = created(&event, PREVENT, duration, limit);
        // No shield of this lane: the one record reads it (`replace_made`), or nothing does.
        match ability::effect(&op) {
            Ok(e) => assert!(matches!(e, Effect::MakeReplacement(_)), "{e:?}"),
            Err(r) => assert_eq!(r, "Operation::CreateReplacement"),
        }
    }
}

#[test]
fn a_body_that_is_not_one_prevention_is_no_shield() {
    for body in [
        // Nothing is changed.
        r#"{"kind":"Effect","args":{"operation":{"args":{"change":"Cancel"},"kind":"ModifyEvent"}}}"#,
        // Two instructions, so the event is not simply prevented.
        r#"{"kind":"Effect","args":{"operation":{"args":{"change":{"PreventDamage":"All"}},"kind":"ModifyEvent"}}}"#,
    ] {
        let body = if body.contains("PreventDamage") {
            format!(
                "{body},{}",
                body.replace(r#"{"PreventDamage":"All"}"#, r#""Cancel""#)
            )
        } else {
            body.to_owned()
        };
        let op = created(
            &damage(NON_SPIDERS, "Combat", "Any", "Permanent"),
            &body,
            "EndOfTurn",
            "UntilExpired",
        );
        assert_eq!(
            ability::effect(&op).expect_err("refused"),
            "Operation::CreateReplacement"
        );
    }
}

#[test]
fn attacking_you_is_the_seat_the_creature_attacks() {
    let got = filter::filter(&json(&format!(
        r#"{{"args":[{{"args":"Creature","kind":"CardType"}},{}],"kind":"AllOf"}}"#,
        attacking_defender(YOU)
    )))
    .expect("the filter lowers");
    assert_eq!(
        got,
        Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::AttackingPlayer(Relation::You),
        ])
    );
}

#[test]
fn another_defender_set_refuses_by_shape() {
    // "Attacking an opponent" is a seat other than yours; every other set is
    // not a seat the defender word names.
    let opponents = r#"{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}"#;
    let got = filter::filter(&json(&attacking_defender(opponents))).expect("lowers");
    assert_eq!(got, Filter::AttackingPlayer(Relation::Opponent));
    // Of every player it is you or an opponent (CR 102.2): a planeswalker that is attacked is neither.
    let all = r#"{"args":{"kind":"All"},"kind":"All"}"#;
    let got = filter::filter(&json(&attacking_defender(all))).expect("lowers");
    let each = [Relation::You, Relation::Opponent].map(Filter::AttackingPlayer);
    assert_eq!(got, Filter::AnyOf(each.to_vec()));
    let targets = r#"{"args":0,"kind":"Targets"}"#;
    let got = filter::filter(&json(&attacking_defender(targets))).expect_err("refused");
    assert_eq!(got, "shape:attacking defender");
}

#[test]
fn the_token_count_is_the_creatures_attacking_you() {
    let filter = format!(
        r#"{{"args":[{{"args":"Creature","kind":"CardType"}},{}],"kind":"AllOf"}}"#,
        attacking_defender(YOU)
    );
    let amount = format!(
        r#"{{"args":{{"args":{{"filter":{filter},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}},"kind":"Zone"}},"kind":"CountObjects"}}"#
    );
    let recipe = r#"{"Defined":{"abilities":[],"abilities_of":null,"card_types":["Creature"],"chosen_color":false,"chosen_creature_type":false,"colors":["Green"],"name":"FromSubtypes","power_toughness":[{"args":1,"kind":"Constant"},{"args":2,"kind":"Constant"}],"subtypes":["Spider"],"supertypes":[]}}"#;
    let op = json(&format!(
        r#"{{"kind":"CreateTokens","args":{{"entry":{{"controller":null,"counters":[],"states":[],"tapped":false}},"players":{YOU},"tokens":[{{"amount":{amount},"recipe":{recipe}}}]}}}}"#
    ));
    let Effect::CreateTokens(t) = ability::effect(&op).expect("the token count lowers") else {
        panic!("not a token creation");
    };
    assert_eq!(t.who, PlayerRef::You);
    assert_eq!(
        t.count,
        Num::Count(Box::new(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            // The zone's `Permanent` and the counted filter, as the shared
            // `Zone` lowering joins them.
            filter: Filter::AllOf(vec![
                Filter::Permanent,
                Filter::AllOf(vec![
                    Filter::Type(CardType::Creature),
                    Filter::AttackingPlayer(Relation::You),
                ]),
            ]),
        }))
    );
    let _ = PlayerSet::One(PlayerRef::You);
}

/// "Prevent all damage that would be dealt by creatures this turn. You gain
/// life equal to the damage prevented this way." (CR 615.5): the body's
/// `GainLife` of the prevented amount is the shield's rider.
#[test]
fn a_prevention_with_a_life_gain_rider_lowers_to_a_rider_shield() {
    let gain = r#"{"kind":"Effect","args":{"operation":{"args":{"amount":{"args":0,"kind":"Performed"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"GainLife"},"result":4294967295}}"#;
    let event = damage(
        r#"{"args":"Creature","kind":"CardType"}"#,
        "Any",
        "Any",
        "Permanent",
    );
    let prevent = PREVENT.replace("4294967294", "0");
    let body = format!("{prevent},{gain}");
    let got = ability::effect(&created(&event, &body, "EndOfTurn", "UntilExpired"))
        .expect("the shield lowers");
    assert_eq!(
        got,
        Effect::CreateShield(Box::new(CreatedShield {
            sources: Filter::Type(CardType::Creature),
            combat_only: false,
            gain_prevented: true,
        }))
    );
    // A rider that is not the prevented amount keeps today's refusal.
    let other = gain.replace(
        r#""args":0,"kind":"Performed""#,
        r#""args":3,"kind":"Constant""#,
    );
    let body = format!("{prevent},{other}");
    assert!(ability::effect(&created(&event, &body, "EndOfTurn", "UntilExpired")).is_err());
}

/// "Prevent all combat damage that would be dealt this turn" (CR 615.1, 615.3,
/// 510.2): `source_kind: Any` with `sources: Any` lowers to `CreatedShield`
/// with `Filter::Any`.
#[test]
fn all_combat_damage_with_any_source_kind_lowers() {
    let any = r#"{"kind":"Any"}"#;
    let op = created(
        &damage(any, "Combat", "Any", "Any"),
        PREVENT,
        "EndOfTurn",
        "UntilExpired",
    );
    assert_eq!(
        ability::effect(&op).expect("all-combat-damage shield lowers"),
        Effect::CreateShield(Box::new(CreatedShield {
            sources: Filter::Any,
            combat_only: true,
            gain_prevented: false,
        }))
    );
    let any_dmg = created(
        &damage(any, "Any", "Any", "Any"),
        PREVENT,
        "EndOfTurn",
        "UntilExpired",
    );
    assert_eq!(
        ability::effect(&any_dmg).expect("all-damage shield lowers"),
        Effect::CreateShield(Box::new(CreatedShield {
            sources: Filter::Any,
            combat_only: false,
            gain_prevented: false,
        }))
    );
    // CR 105.2, 615.1: "prevent all damage that sources of the chosen color
    // would deal this turn" lowers each colour arm to `Filter::Colour`.
    let red = r#"{"args":"Red","kind":"Color"}"#;
    let red_dmg = created(
        &damage(red, "Any", "Any", "Any"),
        PREVENT,
        "EndOfTurn",
        "UntilExpired",
    );
    assert_eq!(
        ability::effect(&red_dmg).expect("colour-filtered shield lowers"),
        Effect::CreateShield(Box::new(CreatedShield {
            sources: Filter::Colour(gx_front::ir::filter::Colour::R),
            combat_only: false,
            gain_prevented: false,
        }))
    );
}

/// `ObjectFilter::AttackingDefender { PlayersAndPlaneswalkers: <players> }`
/// (CR 508.1b, 506.4c): "attacking you or a planeswalker you control" of the
/// release's target filter `52bd4331-67b6-4eb8-9566-e00359889fc6`.
fn attacking_defender_or_walkers(players: &str) -> String {
    format!(r#"{{"args":{{"PlayersAndPlaneswalkers":{players}}},"kind":"AttackingDefender"}}"#)
}

#[test]
fn attacking_you_or_your_planeswalker_is_its_own_filter() {
    let got = filter::filter(&json(&format!(
        r#"{{"args":[{{"args":"Creature","kind":"CardType"}},{}],"kind":"AllOf"}}"#,
        attacking_defender_or_walkers(YOU)
    )))
    .expect("the filter lowers");
    assert_eq!(
        got,
        Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::AttackingPlayerOrWalker(Relation::You),
        ])
    );
}

#[test]
fn the_wider_filter_for_opponents_lowers_and_all_players_stays_refused() {
    // Opponents and their planeswalkers (a0753b28-e693-4f5b-a4e4-846e933058d3).
    let got = filter::filter(&json(&attacking_defender_or_walkers(
        r#"{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}"#,
    )))
    .expect("the filter lowers");
    assert_eq!(got, Filter::AttackingPlayerOrWalker(Relation::Opponent));
    // Every player: no relation of the atom.
    let got = filter::filter(&json(&attacking_defender_or_walkers(
        r#"{"args":{"kind":"All"},"kind":"All"}"#,
    )))
    .expect_err("refused");
    assert_eq!(got, "shape:attacking defender");
}
