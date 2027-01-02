//! Schema 240 (grammar v0.19.x and v0.20.x) spellings and refusals:
//! - `ObjectFilter::HasBasicLandType` lowers as the five basic land types (CR 305.6),
//! - `replace_dies` accepts the explicit `IsCard` / `AnyOf[IsCard, Token]` forms,
//! - `m1p_reveal` lowers `ExileLibraryUntil` + `ExileUntilMatches` chains,
//! - `m1_t15` accepts `SelectionConstraint::CanMoveTo` matching the following
//!   battlefield `Move` (restricting the pick to permanent cards, CR 608.2d),
//! - unlowered schema 240 shapes refuse by kind name.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::{Ability, Repl};
use gx_front::ir::effect::{Destination, Effect, KEPT};
use gx_front::ir::filter::{CardType, Filter, ObjSet, PlayerRef, Relation, Zone};
use gx_front::ir::library::{ExileStop, Library};
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

fn face(card: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(card.as_bytes()).expect("sample JSON parses"),
    }
}

fn spell(instructions: &str) -> String {
    format!(
        r#"{{"abilities":[{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{instructions}]}}}},"kind":"Spell"}}],"characteristics":{{"card_types":["Sorcery"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{{"Generic":1}}],"power_toughness":null,"subtypes":[],"supertypes":[]}}}}"#
    )
}

fn gy_exile(objects: &str) -> String {
    format!(
        r#"{{"abilities":[{{"args":{{"active":"Battlefield","body":{{"instructions":[{{"args":{{"operation":{{"args":{{"change":{{"SetDestination":"Exile"}}}},"kind":"ModifyEvent"}},"result":0}},"kind":"Effect"}}]}},"event":{{"ZoneChange":{{"from":null,"objects":{objects},"to":"Graveyard"}}}}}},"kind":"Replacement"}}],"characteristics":{{"card_types":["Enchantment"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{{"Generic":1}}],"power_toughness":null,"subtypes":[],"supertypes":[]}}}}"#
    )
}

#[test]
fn has_basic_land_type_lowers_to_the_five_basic_land_subtypes() {
    let f = lower::filter::filter(&json::parse(br#"{"kind":"HasBasicLandType"}"#).unwrap())
        .expect("HasBasicLandType lowers");
    assert_eq!(
        f,
        Filter::AnyOf(
            ["Forest", "Island", "Mountain", "Plains", "Swamp"]
                .into_iter()
                .map(|s| Filter::Subtype(s.into()))
                .collect()
        )
    );
}

#[test]
fn s240_graveyard_replacement_card_filters_lower() {
    let cases = [
        (
            r#"{"args":[{"args":[{"kind":"IsCard"},{"kind":"Token"}],"kind":"AnyOf"},{"args":{"kind":"All"},"kind":"OwnedBy"}],"kind":"AllOf"}"#,
            Filter::Any,
        ),
        (
            r#"{"args":[{"args":[{"args":"Instant","kind":"CardType"},{"args":"Sorcery","kind":"CardType"}],"kind":"AnyOf"},{"args":{"kind":"All"},"kind":"OwnedBy"},{"kind":"IsCard"}],"kind":"AllOf"}"#,
            Filter::AllOf(vec![
                Filter::AnyOf(vec![
                    Filter::Type(CardType::Instant),
                    Filter::Type(CardType::Sorcery),
                ]),
                Filter::Any,
                Filter::Not(Box::new(Filter::Token)),
            ]),
        ),
        (
            r#"{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"Shared":"Battlefield"},"kind":"InZone"},"kind":"Not"},{"args":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"},"kind":"OwnedBy"},{"kind":"IsCard"}],"kind":"AllOf"}"#,
            Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Not(Box::new(Filter::Zone(Zone::Battlefield))),
                Filter::Owner(Relation::Opponent),
            ]),
        ),
    ];
    for (objects, want) in cases {
        let c = lower::lower(&face(&gy_exile(objects))).expect("s240 graveyard repl lowers");
        assert_eq!(
            c.abilities,
            vec![Ability::Replacement(Repl::ToGraveyardInstead {
                objects: want,
                to: Destination::Exile, uncycled: false,
            })]
        );
    }
}

#[test]
fn exile_library_until_lowers_with_the_cast_of_the_found_card_or_alone() {
    let head = r#"{"args":{"operation":{"args":{"actor":{"kind":"AbilityController"},"library":{"kind":"AbilityController"},"stop":{"Matching":{"count":{"args":1,"kind":"Constant"},"filter":{"args":{"args":"Land","kind":"CardType"},"kind":"Not"}}}},"kind":"ExileLibraryUntil"},"result":0},"kind":"Effect"}"#;
    let stay = spell(&format!(
        r#"{head},{{"args":{{"body":{{"instructions":[{{"args":{{"operation":{{"args":{{"action":"CastSpell","actor":{{"args":{{"kind":"AbilityController"}},"kind":"One"}},"cards":{{"args":0,"kind":"ExileUntilMatches"}},"count":{{"Exactly":{{"args":1,"kind":"Constant"}}}},"group":null,"terms":{{"cast_filter":null,"condition":null,"cost":"Free","during":null,"effects":[],"face_down":null,"flash":false,"into_exile":false,"limit":null,"may_look":false,"spend_as":null,"then":null}}}},"kind":"PlayCards"}},"result":1}},"kind":"Effect"}}]}},"decider":{{"kind":"AbilityController"}}}},"kind":"Optional"}}"#
    ));
    let Ability::Spell(body) = &lower::lower(&face(&stay)).expect("stay-exile").abilities[0] else {
        panic!("expected spell");
    };
    let until = |found| {
        Effect::Library(Box::new(Library::ExileUntil {
            player: PlayerRef::You,
            stop: ExileStop::Found(Filter::Not(Box::new(Filter::Type(CardType::Land)))),
            found,
            rest: None,
        }))
    };
    let shown = format!("{:?}", body.effects);
    assert_eq!(body.effects[0], until(Some(KEPT)), "{shown}");
    assert!(
        shown.contains("PlayCards { set: Moved(128), copies: None, free: true, instead: None, by: You, count: 1"),
        "{shown}"
    );
    let Ability::Spell(body) = &lower::lower(&face(&spell(head))).expect("alone").abilities[0]
    else {
        panic!("expected spell");
    };
    assert_eq!(body.effects, vec![until(None)]);
}

#[test]
fn choose_objects_can_move_to_battlefield_offers_permanent_cards_wherever_they_go() {
    let bf = r#"{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":false},"controller":{"Player":{"kind":"AbilityController"}}}}"#;
    let paired = spell(&format!(
        r#"{{"args":{{"operation":{{"args":{{"amount":{{"args":4,"kind":"Constant"}},"players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}}}},"kind":"Mill"}},"result":0}},"kind":"Effect"}},{{"args":{{"operation":{{"args":{{"constraints":[{{"CanMoveTo":{{"destination":{bf}}}}}],"count":{{"AsManyAsCan":{{"args":1,"kind":"Constant"}}}},"objects":{{"args":{{"filter":{{"kind":"Any"}},"objects":{{"args":{{"phase":"After","result":0}},"kind":"Transition"}}}},"kind":"Matching"}},"player":{{"kind":"AbilityController"}}}},"kind":"ChooseObjects"}},"result":1}},"kind":"Effect"}},{{"args":{{"operation":{{"args":{{"destination":{bf},"objects":{{"args":1,"kind":"Selected"}},"qualifiers":[]}},"kind":"Move"}},"result":2}},"kind":"Effect"}}"#
    ));
    let Ability::Spell(body) = &lower::lower(&face(&paired)).expect("paired").abilities[0] else {
        panic!("expected spell");
    };
    assert!(matches!(
        &body.effects[1],
        Effect::ChooseCards(cc) if matches!(&cc.set, ObjSet::MovedWhere(0, f) if matches!(**f, Filter::AnyOf(_)))
    ));
    // CR 110.4a, 608.2d: the constraint says which cards are offered, the move where the card goes.
    let elsewhere = spell(&format!(
        r#"{{"args":{{"operation":{{"args":{{"constraints":[{{"CanMoveTo":{{"destination":{bf}}}}}],"count":{{"AsManyAsCan":{{"args":1,"kind":"Constant"}}}},"objects":{{"args":{{"filter":{{"kind":"Any"}},"kind":"Card","scope":{{"Players":{{"players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}},"zone":"Hand"}}}}}},"kind":"Zone"}},"player":{{"kind":"AbilityController"}}}},"kind":"ChooseObjects"}},"result":0}},"kind":"Effect"}},{{"args":{{"operation":{{"args":{{"destination":{{"OwnersGraveyard":{{"counters":[],"states":[]}}}},"objects":{{"args":0,"kind":"Selected"}},"qualifiers":[]}},"kind":"Move"}},"result":1}},"kind":"Effect"}}"#
    ));
    let Ability::Spell(body) = &lower::lower(&face(&elsewhere)).expect("elsewhere").abilities[0]
    else {
        panic!("expected spell");
    };
    let shown = format!("{:?}", body.effects);
    assert!(shown.contains("Type(Planeswalker)") && !shown.contains("Type(Sorcery)"), "{shown}");
    assert!(shown.ends_with("Move(Moved(128), Graveyard)]"), "{shown}");
}

#[test]
fn unlowered_s240_shapes_refuse_by_kind_name() {
    let cases = [
        (
            r#"{"args":{"operation":{"args":{"amount":{"args":{"kind":"EventSubject"},"kind":"ConvokeCount"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"GainLife"},"result":0},"kind":"Effect"}"#,
            "Expr::ConvokeCount",
        ),
        (
            r#"{"args":{"operation":{"args":{"actor":{"args":{"kind":"AbilityController"},"kind":"One"},"anchor":"AfterSecondMainPhase","at_start":null,"count":{"args":1,"kind":"Constant"},"phases":"Combat"},"kind":"AddPhases"},"result":0},"kind":"Effect"}"#,
            "Operation::AddPhases",
        ),
        (
            r#"{"args":{"operation":{"args":{"amount":{"args":2,"kind":"Constant"},"any_number":false,"kind":{"PowerToughness":[1,1]},"objects":{"args":{"kind":"Source"},"kind":"One"},"required":{"args":{"kind":"Source"},"kind":"One"}},"kind":"DistributeCounters"},"result":0},"kind":"Effect"}"#,
            "shape:shared counters",
        ),
        (
            r#"{"args":{"operation":{"args":{"amount":{"args":{"args":{"from":"Exile","phase":"After","result":0,"to":"Graveyard"},"kind":"TransitionWhere"},"kind":"CountObjects"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"GainLife"},"result":1},"kind":"Effect"}"#,
            "ObjectSet::TransitionWhere",
        ),
    ];
    for (ins, want) in cases {
        assert_eq!(lower::lower(&face(&spell(ins))).expect_err(want), want);
    }
    let min_schema = json::parse(
        br#"{"schema":{"types":{"Ability":{"Enum":{"adjacent":true,"variants":[["Spell",{"Named":[["body",{"Named":"Program"}]]}]]}},"Program":{"Struct":{"Named":[["instructions",{"Vec":{"Named":"Instruction"}}]]}},"Instruction":{"Enum":{"adjacent":true,"variants":[["Effect",{"Named":[["operation",{"Named":"Operation"}]]}]]}},"Operation":{"Enum":{"adjacent":true,"variants":[["AddPhases",{"Named":[["anchor",{"Option":{"Named":"TurnPartAnchor"}}]]}]]}},"TurnPartAnchor":{"Enum":{"adjacent":false,"variants":[["AfterSecondMainPhase","Unit"]]}}}}}"#,
    )
    .expect("mini schema");
    let why = lower::judge(&Schema::new(&min_schema).unwrap(), &face(&spell(cases[1].0)))
        .expect_err("judged refusal");
    assert!(
        why.iter().any(|k| k == "Operation::AddPhases"),
        "{why:?}"
    );
}
