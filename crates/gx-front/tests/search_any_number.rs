//! A search for "any number of" cards lowers through `lower::judge` (CR 701.23a,
//! 701.23b), and `Count::AnyNumber` anywhere else in the ability keeps its
//! refusal (the target half of the same count).
//!
//! All samples are hand-written JSON literals in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::Ability;
use gx_front::ir::effect::{Destination, Effect};
use gx_front::ir::library::{Chosen, Dest, Library};
use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::ogram::FaceRec;

const YOU: &str = r#"{"kind":"AbilityController"}"#;

fn json(s: &str) -> Value {
    json::parse(s.as_bytes()).expect("sample JSON parses")
}

/// Minimal schema matching `schema-239.json` for the types a search uses.
fn mini_schema() -> Value {
    json::parse(
        br#"{"schema":{"types":{
            "Ability":{"Enum":{"adjacent":true,"variants":[
                ["Spell",{"Named":[["announcement",{"Option":{"Named":"Announcement"}}],["body",{"Named":"Program"}]]}],
                ["Activated",{"Named":[["origin",{"Named":"ActivationOrigin"}],["cost",{"Named":"Cost"}],["limits",{"Named":"Limits"}],["announcement",{"Option":{"Named":"Announcement"}}],["body",{"Named":"Program"}]]}],
                ["Scoped",{"Named":[["zones",{"Vec":{"Named":"EventZone"}}],["condition",{"Option":{"Named":"Condition"}}],["ability",{"Box":{"Named":"Ability"}}]]}],
                ["WithPresentation",{"Named":[["ability",{"Box":{"Named":"Ability"}}],["label",{"Option":{"Named":"String"}}],["reminder",{"Named":"bool"}]]}]
            ]}},
            "ActivationOrigin":{"Enum":{"adjacent":false,"variants":[
                ["Ordinary","Unit"],
                ["Cycling",{"Named":[["search",{"Option":{"Named":"ObjectFilter"}}]]}]
            ]}},
            "Cost":{"Struct":{"Named":[["parts",{"Vec":{"Named":"CostPart"}}]]}},
            "CostPart":{"Enum":{"adjacent":false,"variants":[
                ["TapSymbol","Unit"],
                ["Mana",{"Tuple":[{"Vec":{"Named":"ManaSymbol"}}]}],
                ["Discard",{"Named":[["count",{"Named":"Expr"}],["filter",{"Named":"ObjectFilter"}],["random",{"Named":"bool"}]]}]
            ]}},
            "ManaSymbol":{"Enum":{"adjacent":false,"variants":[
                ["Generic",{"Tuple":[{"Named":"u32"}]}],
                ["Color",{"Tuple":[{"Named":"ManaColor"}]}]
            ]}},
            "Limits":{"Struct":{"Named":[["sorcery",{"Named":"bool"}],["once_each_turn",{"Named":"bool"}]]}},
            "Announcement":{"Struct":{"Named":[["targets",{"Vec":{"Named":"TargetSpec"}}]]}},
            "Program":{"Struct":{"Named":[["instructions",{"Vec":{"Named":"Instruction"}}]]}},
            "Instruction":{"Enum":{"adjacent":true,"variants":[
                ["Effect",{"Named":[["result",{"Named":"u32"}],["operation",{"Named":"Operation"}]]}],
                ["Optional",{"Named":[["decider",{"Named":"PlayerRef"}],["body",{"Named":"Program"}]]}]
            ]}},
            "Operation":{"Enum":{"adjacent":true,"variants":[
                ["LookAt",{"Named":[["player",{"Named":"PlayerRef"}],["objects",{"Named":"ObjectSet"}]]}],
                ["ChooseObjects",{"Named":[["player",{"Named":"PlayerRef"}],["objects",{"Named":"ObjectSet"}],["count",{"Named":"Count"}],["constraints",{"Vec":{"Named":"SelectionConstraint"}}]]}],
                ["Reveal",{"Named":[["objects",{"Named":"ObjectSet"}]]}],
                ["Move",{"Named":[["objects",{"Named":"ObjectSet"}],["destination",{"Named":"MovementDestination"}],["qualifiers",{"Vec":{"Named":"SelectionConstraint"}}]]}],
                ["ReorderLibrary",{"Named":[["chooser",{"Named":"PlayerRef"}],["library_owner",{"Named":"PlayerRef"}],["objects",{"Named":"ObjectSet"}],["end",{"Named":"SequenceEnd"}],["order",{"Named":"CardOrder"}]]}],
                ["RevealUntil",{"Named":[["library",{"Named":"PlayerRef"}],["filter",{"Named":"ObjectFilter"}],["count",{"Named":"Expr"}],["at_most",{"Option":{"Named":"Expr"}}]]}],
                ["Search",{"Named":[["searcher",{"Named":"PlayerRef"}],["library_owner",{"Named":"PlayerRef"}],["top",{"Option":{"Named":"Expr"}}],["choices",{"Vec":{"Named":"SearchChoice"}}],["also",{"Vec":{"Named":"EventZone"}}],["either",{"Named":"bool"}],["outside",{"Named":"bool"}]]}],
                ["Shuffle",{"Named":[["players",{"Named":"PlayerSet"}],["excluding",{"Option":{"Named":"ObjectSet"}}]]}],
                ["GainLife",{"Named":[["players",{"Named":"PlayerSet"}],["amount",{"Named":"Expr"}]]}]
            ]}},
            "SearchChoice":{"Struct":{"Named":[["count",{"Named":"Count"}],["filter",{"Named":"ObjectFilter"}],["constraints",{"Vec":{"Named":"SelectionConstraint"}}]]}},
            "Count":{"Enum":{"adjacent":false,"variants":[
                ["Exactly",{"Tuple":[{"Named":"Expr"}]}],
                ["UpTo",{"Tuple":[{"Named":"Expr"}]}],
                ["AsManyAsCan",{"Tuple":[{"Named":"Expr"}]}],
                ["AnyNumber","Unit"]
            ]}},
            "SelectionConstraint":{"Enum":{"adjacent":false,"variants":[
                ["CanMoveTo",{"Named":[["destination",{"Named":"MovementDestination"}]]}],
                ["DifferentNames","Unit"]
            ]}},
            "CardOrder":{"Enum":{"adjacent":false,"variants":[["Chosen","Unit"],["Preserve","Unit"],["Random","Unit"]]}},
            "SequenceEnd":{"Enum":{"adjacent":false,"variants":[["Top","Unit"],["Bottom","Unit"]]}},
            "ObjectPhase":{"Enum":{"adjacent":false,"variants":[["Before","Unit"],["After","Unit"]]}},
            "MovementDestination":{"Enum":{"adjacent":false,"variants":[
                ["OwnersHand",{"Named":[["counters",{"Vec":{"Named":"u32"}}],["states",{"Vec":{"Named":"u32"}}]]}],
                ["Battlefield",{"Named":[["controller",{"Named":"EntryController"}],["arrival",{"Named":"Arrival"}]]}],
                ["Exile",{"Named":[["visibility",{"Named":"ExileVisibility"}]]}]
            ]}},
            "Arrival":{"Struct":{"Named":[["tapped",{"Option":{"Named":"bool"}}],["counters",{"Vec":{"Named":"u32"}}],["states",{"Vec":{"Named":"u32"}}]]}},
            "EntryController":{"Enum":{"adjacent":false,"variants":[["Player",{"Tuple":[{"Named":"PlayerRef"}]}],["Owner","Unit"]]}},
            "ObjectSet":{"Enum":{"adjacent":true,"variants":[
                ["Zone",{"Named":[["scope",{"Named":"ZoneScope"}],["kind",{"Named":"ObjectKind"}],["filter",{"Named":"ObjectFilter"}]]}],
                ["Take",{"Named":[["objects",{"Named":"ObjectSet"}],["count",{"Named":"Expr"}],["from",{"Named":"SequenceEnd"}]]}],
                ["Observed",{"Tuple":[{"Named":"u32"}]}],
                ["Selected",{"Tuple":[{"Named":"u32"}]}],
                ["Matching",{"Named":[["objects",{"Named":"ObjectSet"}],["filter",{"Named":"ObjectFilter"}]]}],
                ["InZone",{"Named":[["objects",{"Named":"ObjectSet"}],["zone",{"Named":"EventZone"}]]}],
                ["Difference",{"Named":[["objects",{"Named":"ObjectSet"}],["excluding",{"Named":"ObjectSet"}]]}],
                ["Union",{"Tuple":[{"Vec":{"Named":"ObjectSet"}}]}],
                ["Transition",{"Named":[["result",{"Named":"u32"}],["phase",{"Named":"ObjectPhase"}]]}]
            ]}},
            "ZoneScope":{"Enum":{"adjacent":false,"variants":[
                ["Shared",{"Tuple":[{"Named":"EventZone"}]}],
                ["Players",{"Named":[["zone",{"Named":"EventZone"}],["players",{"Named":"PlayerSet"}]]}]
            ]}},
            "ObjectKind":{"Enum":{"adjacent":false,"variants":[["Any","Unit"],["Permanent","Unit"],["Card","Unit"]]}},
            "ObjectFilter":{"Enum":{"adjacent":true,"variants":[
                ["Any","Unit"],
                ["AllOf",{"Tuple":[{"Vec":{"Named":"ObjectFilter"}}]}],
                ["CardType",{"Tuple":[{"Named":"CardType"}]}],
                ["Subtype",{"Tuple":[{"Named":"SubType"}]}],
                ["ControlledBy",{"Tuple":[{"Named":"PlayerSet"}]}],
                ["SameObject",{"Tuple":[{"Named":"ObjectRef"}]}],
                ["Property",{"Named":[["property",{"Named":"Property"}],["test",{"Named":"NumberTest"}]]}],
                ["Counters","Unit"]
            ]}},
            "NumberTest":{"Enum":{"adjacent":true,"variants":[
                ["Compare",{"Named":[["comparison",{"Named":"Comparison"}],["value",{"Named":"Expr"}]]}]
            ]}},
            "Expr":{"Enum":{"adjacent":true,"variants":[
                ["Constant",{"Tuple":[{"Named":"i64"}]}],
                ["CountObjects",{"Tuple":[{"Named":"ObjectSet"}]}]
            ]}},
            "PlayerSet":{"Enum":{"adjacent":true,"variants":[["One",{"Tuple":[{"Named":"PlayerRef"}]}]]}},
            "PlayerRef":{"Enum":{"adjacent":true,"variants":[["AbilityController","Unit"]]}},
            "ObjectRef":{"Enum":{"adjacent":true,"variants":[["Source","Unit"]]}}
        }}}"#,
    )
    .expect("mini schema parses")
}

fn spell_face(instructions: &str) -> FaceRec {
    let card = json(&format!(
        r#"{{"characteristics":{{"card_types":["Sorcery"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":2}}],"color_indicator":[]}},
        "abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{instructions}]}}}}}}]}}"#
    ));
    FaceRec {
        oracle_id: "test-search-any".into(),
        face_index: 0,
        name: "Standin Search".into(),
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        printed_pt: "NotCreature".into(),
        meld: None,
        pool: true,
        card,
    }
}

/// "Search your library for any number of cards of a type, put them into your
/// hand, then shuffle."
fn any_number_search() -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"Search","args":{{
            "also":[],"either":false,"outside":false,"top":null,"searcher":{YOU},"library_owner":{YOU},
            "choices":[{{"constraints":[],"count":"AnyNumber","filter":{{"kind":"CardType","args":"Artifact"}}}}]
        }}}}}}}},
        {{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"Move","args":{{
            "destination":{{"OwnersHand":{{"counters":[],"states":[]}}}},
            "objects":{{"kind":"Selected","args":0}},"qualifiers":[]
        }}}}}}}},
        {{"kind":"Effect","args":{{"result":4294967294,"operation":{{"kind":"Shuffle","args":{{
            "excluding":null,"players":{{"kind":"One","args":{YOU}}}
        }}}}}}}}"#
    )
}

/// CR 701.23a, 701.23b: the search lowers to count word 255, inexact, and the
/// kind gate lets its `Count::AnyNumber` through.
#[test]
fn a_search_for_any_number_lowers_through_judge() {
    let s = mini_schema();
    let schema = Schema::new(&s).expect("schema");
    let lowered =
        lower::judge(&schema, &spell_face(&any_number_search())).expect("any number lowers");
    let [Ability::Spell(body)] = lowered.card.abilities.as_slice() else {
        panic!("expected one spell ability: {:?}", lowered.card.abilities);
    };
    let [
        Effect::Library(search),
        Effect::Library(put),
        Effect::Library(_),
    ] = body.effects.as_slice()
    else {
        panic!("{:?}", body.effects);
    };
    assert!(matches!(
        **search,
        Library::Search {
            max: 255,
            exact: false,
            ..
        }
    ));
    assert_eq!(
        **put,
        Library::Put {
            from: Chosen::Selected(0),
            to: Dest::Zone(Destination::Hand),
            tapped: false,
            controller: gx_front::ir::filter::PlayerRef::You,
        }
    );
}

/// "Any number of" in a position other than a search's count (the target
/// half), read by nothing, keeps the refusal even beside a search that lowers.
#[test]
fn any_number_beside_a_search_still_refuses() {
    let s = mini_schema();
    let schema = Schema::new(&s).expect("schema");
    let choose = format!(
        r#"{{"kind":"Effect","args":{{"result":1,"operation":{{"kind":"ChooseObjects","args":{{
            "player":{YOU},"count":"AnyNumber","constraints":[],
            "objects":{{"kind":"Zone","args":{{"filter":{{"kind":"Any"}},"kind":"Permanent",
                "scope":{{"Shared":"Battlefield"}}}}}}
        }}}}}}}}"#
    );
    let both = format!("{},{choose}", any_number_search());
    let refused = lower::judge(&schema, &spell_face(&both)).expect_err("refuses");
    assert!(
        refused.iter().any(|r| r == "Operation::ChooseObjects"),
        "{refused:?}"
    );
    let alone = lower::judge(&schema, &spell_face(&choose)).expect_err("refuses");
    assert!(alone.iter().any(|r| r == "Operation::ChooseObjects"), "{alone:?}");
}
