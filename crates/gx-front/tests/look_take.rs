//! Lowering of look-take, reveal-until and search-reveal chains
//! (`gx_front::lower::library::look`, CR 701.20a, 701.20e, 401.4).
//!
//! Each of the 16 chain-only parser kinds lowers only inside a matched chain
//! and is never added to `library::KINDS`: any other arrangement keeps its
//! refusal kinds in `lower::judge`.
//!
//! All samples are hand-written JSON literals in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::Ability;
use gx_front::ir::effect::{Destination, Effect};
use gx_front::ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_front::ir::library::{Chosen, Dest, Library};
use gx_front::ir::value::{Cmp, Value as Num};
use gx_front::json::{self, Value};
use gx_front::lower::{self, ability, library};
use gx_front::ogram::FaceRec;

const YOU: &str = r#"{"kind":"AbilityController"}"#;
const HAND: &str = r#"{"OwnersHand":{"counters":[],"states":[]}}"#;
const BF_UNTAPPED: &str = r#"{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":false},"controller":{"Player":{"kind":"AbilityController"}}}}"#;
const BF_TAPPED: &str = r#"{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":true},"controller":{"Player":{"kind":"AbilityController"}}}}"#;

/// All 16 parser kinds that lower only inside a matched look/take/reveal chain.
const CHAIN_KINDS: [&str; 16] = [
    "Operation::LookAt",
    "ObjectSet::Take",
    "Operation::ChooseObjects",
    "SelectionConstraint::CanMoveTo",
    "Operation::RevealUntil",
    "ObjectSet::Observed",
    "ObjectSet::Difference",
    "ObjectSet::Matching",
    "ObjectSet::Transition",
    "ObjectPhase::Before",
    "ObjectSet::InZone",
    "Operation::ReorderLibrary",
    "CardOrder::Random",
    "SequenceEnd::Bottom",
    "SequenceEnd::Top",
    "Operation::Reveal",
];

fn json(s: &str) -> Value {
    json::parse(s.as_bytes()).expect("sample JSON parses")
}

/// Minimal schema matching `schema-239.json` for `Ability`, `Program`,
/// `Instruction`, `Operation`, `ObjectSet`, `SelectionConstraint`,
/// `ObjectPhase`, `CardOrder`, `SequenceEnd`, and their payloads.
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
                ["AsManyAsCan",{"Tuple":[{"Named":"Expr"}]}]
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
        oracle_id: "test-look-take".into(),
        face_index: 0,
        name: "Standin Look".into(),
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        printed_pt: "NotCreature".into(),
        meld: None,
        pool: true,
        card,
    }
}

fn look_op(n: u8) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"LookAt","args":{{
            "player":{YOU},
            "objects":{{"kind":"Take","args":{{
                "count":{{"kind":"Constant","args":{n}}},
                "from":"Top",
                "objects":{{"kind":"Zone","args":{{
                    "filter":{{"kind":"Any"}},
                    "kind":"Card",
                    "scope":{{"Players":{{"players":{{"kind":"One","args":{YOU}}},"zone":"Library"}}}}
                }}}}
            }}}}
        }}}}}}}}"#
    )
}

fn look_take_chain(n: u8, upto: u8, pick_filter: &str, reveal: bool, dest: &str) -> String {
    let look = look_op(n);
    let choose = format!(
        r#"{{"kind":"Effect","args":{{"result":1,"operation":{{"kind":"ChooseObjects","args":{{
            "player":{YOU},
            "count":{{"UpTo":{{"kind":"Constant","args":{upto}}}}},
            "constraints":[{{"CanMoveTo":{{"destination":{dest}}}}}],
            "objects":{{"kind":"Matching","args":{{
                "filter":{pick_filter},
                "objects":{{"kind":"InZone","args":{{"objects":{{"kind":"Observed","args":0}},"zone":"Library"}}}}
            }}}}
        }}}}}}}}"#
    );
    let rev = r#"{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"Reveal","args":{"objects":{"kind":"Selected","args":1}}}}}"#;
    let mv = format!(
        r#"{{"kind":"Effect","args":{{"result":2,"operation":{{"kind":"Move","args":{{
            "destination":{dest},
            "objects":{{"kind":"Selected","args":1}},
            "qualifiers":[]
        }}}}}}}}"#
    );
    let reord = format!(
        r#"{{"kind":"Effect","args":{{"result":4294967294,"operation":{{"kind":"ReorderLibrary","args":{{
            "chooser":{YOU},"end":"Bottom","library_owner":{YOU},"order":"Random",
            "objects":{{"kind":"InZone","args":{{
                "zone":"Library",
                "objects":{{"kind":"Difference","args":{{
                    "objects":{{"kind":"Observed","args":0}},
                    "excluding":{{"kind":"Union","args":[{{"kind":"Transition","args":{{"phase":"Before","result":2}}}}]}}
                }}}}
            }}}}
        }}}}}}}}"#
    );
    if reveal {
        format!("{look},{choose},{rev},{mv},{reord}")
    } else {
        format!("{look},{choose},{mv},{reord}")
    }
}

fn reveal_until_chain(filter: &str, dest: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"RevealUntil","args":{{
            "at_most":null,"count":{{"kind":"Constant","args":1}},"filter":{filter},"library":{YOU}
        }}}}}}}},
        {{"kind":"Effect","args":{{"result":1,"operation":{{"kind":"Move","args":{{
            "destination":{dest},
            "objects":{{"kind":"Matching","args":{{"filter":{filter},"objects":{{"kind":"Observed","args":0}}}}}},
            "qualifiers":[]
        }}}}}}}},
        {{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"ReorderLibrary","args":{{
            "chooser":{YOU},"end":"Bottom","library_owner":{YOU},"order":"Random",
            "objects":{{"kind":"InZone","args":{{
                "zone":"Library",
                "objects":{{"kind":"Difference","args":{{
                    "objects":{{"kind":"Observed","args":0}},
                    "excluding":{{"kind":"Union","args":[{{"kind":"Transition","args":{{"phase":"Before","result":1}}}}]}}
                }}}}
            }}}}
        }}}}}}}}"#
    )
}

fn landcycling_face() -> FaceRec {
    let card = json(&format!(
        r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],"subtypes":["Scout"],"mana_cost":[{{"Generic":3}}],"power_toughness":[2,2],"color_indicator":[]}},
        "abilities":[{{"kind":"WithPresentation","args":{{"label":null,"reminder":true,"ability":{{"kind":"Scoped","args":{{"condition":null,"zones":["Hand"],"ability":{{"kind":"Activated","args":{{
            "origin":{{"Cycling":{{"search":{{"kind":"Subtype","args":"Plains"}}}}}},
            "cost":{{"parts":[{{"Mana":[{{"Generic":2}}]}},{{"Discard":{{"count":{{"kind":"Constant","args":1}},"filter":{{"kind":"SameObject","args":{{"kind":"Source"}}}},"random":false}}}}]}},
            "limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},
            "announcement":{{"modes":null,"targets":[]}},
            "body":{{"instructions":[
                {{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"Search","args":{{"also":[],"choices":[{{"constraints":[],"count":{{"UpTo":{{"kind":"Constant","args":1}}}},"filter":{{"kind":"Subtype","args":"Plains"}}}}],"either":false,"library_owner":{YOU},"outside":false,"searcher":{YOU},"top":null}}}}}}}},
                {{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"Reveal","args":{{"objects":{{"kind":"Selected","args":0}}}}}}}}}},
                {{"kind":"Effect","args":{{"result":4294967294,"operation":{{"kind":"Move","args":{{"destination":{HAND},"objects":{{"kind":"Selected","args":0}},"qualifiers":[]}}}}}}}},
                {{"kind":"Effect","args":{{"result":4294967293,"operation":{{"kind":"Shuffle","args":{{"excluding":null,"players":{{"kind":"One","args":{YOU}}}}}}}}}}}
            ]}}
        }}}}}}}}}}}}]}}"#
    ));
    FaceRec {
        oracle_id: "test-landcycling".into(),
        face_index: 0,
        name: "Standin Cycler".into(),
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        printed_pt: "Known".into(),
        meld: None,
        pool: true,
        card,
    }
}

/// CR 701.20e, 701.20a, 401.4: LookAt + ChooseObjects + Reveal + Move(Hand) +
/// ReorderLibrary(Random, Bottom) lowers through `judge` to `Library::LookTake`.
#[test]
fn look_take_to_hand_with_reveal_lowers() {
    let s = mini_schema();
    let schema = Schema::new(&s).expect("schema");
    let chain = look_take_chain(6, 1, r#"{"kind":"CardType","args":"Artifact"}"#, true, HAND);
    let lowered = lower::judge(&schema, &spell_face(&chain)).expect("look-take to hand lowers");
    let [Ability::Spell(body)] = lowered.card.abilities.as_slice() else {
        panic!("expected one spell ability: {:?}", lowered.card.abilities);
    };
    assert_eq!(
        body.effects,
        vec![Effect::Library(Box::new(Library::LookTake {
            player: PlayerRef::You,
            n: Num::Fixed(6),
            pick: Filter::Type(CardType::Artifact),
            upto: 1,
            reveal: true,
            to: Dest::Zone(Destination::Hand),
            tapped: false,
        }))]
    );
}

/// CR 701.20e, 701.20a, 401.4: LookAt + ChooseObjects + optional Reveal +
/// Move(Battlefield, tapped or untapped) + ReorderLibrary(Random, Bottom) lowers.
#[test]
fn look_take_to_battlefield_tapped_and_untapped_lower() {
    let s = mini_schema();
    let schema = Schema::new(&s).expect("schema");
    let filter = format!(
        r#"{{"kind":"AllOf","args":[
            {{"kind":"CardType","args":"Creature"}},
            {{"kind":"Property","args":{{
                "property":"ManaValue",
                "test":{{"kind":"Compare","args":{{
                    "comparison":"LessOrEqual",
                    "value":{{"kind":"CountObjects","args":{{"kind":"Zone","args":{{
                        "filter":{{"kind":"AllOf","args":[
                            {{"kind":"CardType","args":"Land"}},
                            {{"kind":"ControlledBy","args":{{"kind":"One","args":{YOU}}}}}
                        ]}},
                        "kind":"Permanent",
                        "scope":{{"Shared":"Battlefield"}}
                    }}}}}}
                }}}}
            }}}}
        ]}}"#
    );
    let chain = look_take_chain(6, 1, &filter, true, BF_UNTAPPED);
    let lowered = lower::judge(&schema, &spell_face(&chain)).expect("look-take bf untapped lowers");
    let [Ability::Spell(body)] = lowered.card.abilities.as_slice() else {
        panic!("{:?}", lowered.card.abilities);
    };
    assert_eq!(
        body.effects,
        vec![Effect::Library(Box::new(Library::LookTake {
            player: PlayerRef::You,
            n: Num::Fixed(6),
            pick: Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Compare(
                    Prop::ManaValue,
                    Cmp::Le,
                    Num::Count(Box::new(ObjSet::Zone {
                        zone: Zone::Battlefield,
                        players: None,
                        filter: Filter::AllOf(vec![
                            Filter::Permanent,
                            Filter::AllOf(vec![
                                Filter::Type(CardType::Land),
                                Filter::Controller(Relation::You),
                            ]),
                        ]),
                    })),
                ),
            ]),
            upto: 1,
            reveal: true,
            to: Dest::Battlefield,
            tapped: false,
        }))]
    );

    let chain_tapped = look_take_chain(
        5,
        2,
        r#"{"kind":"CardType","args":"Creature"}"#,
        false,
        BF_TAPPED,
    );
    let lowered =
        lower::judge(&schema, &spell_face(&chain_tapped)).expect("look-take bf tapped lowers");
    let [Ability::Spell(body)] = lowered.card.abilities.as_slice() else {
        panic!("{:?}", lowered.card.abilities);
    };
    assert_eq!(
        body.effects,
        vec![Effect::Library(Box::new(Library::LookTake {
            player: PlayerRef::You,
            n: Num::Fixed(5),
            pick: Filter::Type(CardType::Creature),
            upto: 2,
            reveal: false,
            to: Dest::Battlefield,
            tapped: true,
        }))]
    );
}

/// CR 701.20e, 401.4: LookAt + ReorderLibrary(Random, Bottom) with no
/// ChooseObjects lowers to `LookTake` with `upto: 0`, including inside `Optional`.
#[test]
fn look_take_without_choose_and_inside_optional_lowers() {
    let s = mini_schema();
    let schema = Schema::new(&s).expect("schema");
    let look_only = format!(
        r#"{},{{"kind":"Effect","args":{{"result":1,"operation":{{"kind":"ReorderLibrary","args":{{
            "chooser":{YOU},"end":"Bottom","library_owner":{YOU},"order":"Random",
            "objects":{{"kind":"InZone","args":{{"zone":"Library","objects":{{"kind":"Observed","args":0}}}}}}
        }}}}}}}}"#,
        look_op(3)
    );
    let optional = format!(
        r#"{{"kind":"Optional","args":{{"decider":{YOU},"body":{{"instructions":[{look_only}]}}}}}}"#
    );
    let lowered = lower::judge(&schema, &spell_face(&optional)).expect("optional look lowers");
    let [Ability::Spell(body)] = lowered.card.abilities.as_slice() else {
        panic!("{:?}", lowered.card.abilities);
    };
    assert_eq!(
        body.effects,
        vec![Effect::May(vec![Effect::Library(Box::new(
            Library::LookTake {
                player: PlayerRef::You,
                n: Num::Fixed(3),
                pick: Filter::Any,
                upto: 0,
                reveal: false,
                to: Dest::Zone(Destination::Hand),
                tapped: false,
            }
        ))])]
    );
}

/// CR 701.20a, 401.4: RevealUntil + Move(Matching) + ReorderLibrary(Random,
/// Bottom) lowers through `judge` to `Library::RevealUntil`.
#[test]
fn reveal_until_to_battlefield_and_hand_lower() {
    let s = mini_schema();
    let schema = Schema::new(&s).expect("schema");
    let land = r#"{"kind":"CardType","args":"Land"}"#;

    let bf = lower::judge(&schema, &spell_face(&reveal_until_chain(land, BF_TAPPED)))
        .expect("reveal-until bf lowers");
    let [Ability::Spell(body)] = bf.card.abilities.as_slice() else {
        panic!("{:?}", bf.card.abilities);
    };
    assert_eq!(
        body.effects,
        vec![Effect::Library(Box::new(Library::RevealUntil {
            player: PlayerRef::You,
            filter: Filter::Type(CardType::Land),
            to: Dest::Battlefield,
            tapped: true,
        }))]
    );

    let hand = lower::judge(&schema, &spell_face(&reveal_until_chain(land, HAND)))
        .expect("reveal-until hand lowers");
    let [Ability::Spell(body)] = hand.card.abilities.as_slice() else {
        panic!("{:?}", hand.card.abilities);
    };
    assert_eq!(
        body.effects,
        vec![Effect::Library(Box::new(Library::RevealUntil {
            player: PlayerRef::You,
            filter: Filter::Type(CardType::Land),
            to: Dest::Zone(Destination::Hand),
            tapped: false,
        }))]
    );
}

/// CR 701.20a, 702.29e: `Reveal` of `Selected(0)` after `Search` lowers to
/// `Library::RevealFound(0)` inside a landcycling `Scoped` ability.
#[test]
fn landcycling_search_reveal_lowers_to_reveal_found() {
    let s = mini_schema();
    let schema = Schema::new(&s).expect("schema");
    let lowered = lower::judge(&schema, &landcycling_face()).expect("landcycling lowers");
    let [Ability::Scoped(sc)] = lowered.card.abilities.as_slice() else {
        panic!("{:?}", lowered.card.abilities);
    };
    let Ability::Activated { body, .. } = &sc.ability else {
        panic!("{:?}", sc.ability);
    };
    assert_eq!(
        body.effects,
        vec![
            Effect::Library(Box::new(Library::Search {
                searcher: PlayerRef::You,
                owner: PlayerRef::You,
                filter: Filter::Subtype("Plains".into()),
                max: 1,
                exact: false,
                into: 0,
            })),
            Effect::Library(Box::new(Library::RevealFound(0))),
            Effect::Library(Box::new(Library::Put {
                from: Chosen::Selected(0),
                to: Dest::Zone(Destination::Hand),
                tapped: false,
                controller: PlayerRef::You,
            })),
            Effect::Library(Box::new(Library::Shuffle(PlayerSet::One(PlayerRef::You)))),
        ]
    );
}

/// None of the 16 chain-only kinds enter `library::KINDS`, and non-matching
/// chains keep their exact refusal kinds in `judge`.
#[test]
fn chain_kinds_stay_out_of_kinds_and_non_matching_chains_refuse() {
    for k in CHAIN_KINDS {
        assert!(!library::KINDS.contains(&k), "{k} must not be in KINDS");
    }
    let s = mini_schema();
    let schema = Schema::new(&s).expect("schema");

    // ReorderLibrary with a random order on the top refuses by its part.
    let chosen = look_take_chain(6, 1, r#"{"kind":"CardType","args":"Artifact"}"#, true, HAND)
        .replace(r#""end":"Bottom""#, r#""end":"Top""#);
    let err = lower::judge(&schema, &spell_face(&chosen)).unwrap_err();
    // The reader of `look_read` names the part it does not know.
    assert_eq!(err, vec!["shape:look rest"], "{err:?}");

    // Move to Exile face down with a counter refuses by its part.
    let exile = look_take_chain(
        4,
        1,
        r#"{"kind":"CardType","args":"Artifact"}"#,
        false,
        r#"{"Exile":{"arrival":{"counters":[1],"states":[]},"visibility":"FaceDown"}}"#,
    );
    let err = lower::judge(&schema, &spell_face(&exile)).unwrap_err();
    assert_eq!(err, vec!["shape:look to"], "{err:?}");

    // Reveal without a preceding Search refuses Operation::Reveal.
    let lone_reveal = r#"{"kind":"Effect","args":{"result":0,"operation":{"kind":"Reveal","args":{"objects":{"kind":"Selected","args":0}}}}}"#;
    let err = lower::judge(&schema, &spell_face(lone_reveal)).unwrap_err();
    assert_eq!(err, vec!["Operation::Reveal"]);

    // LookTake with an unlowered filter atom still refuses by that filter kind.
    let bad_filter = look_take_chain(6, 1, r#"{"kind":"Counters"}"#, true, HAND);
    let err = lower::judge(&schema, &spell_face(&bad_filter)).unwrap_err();
    assert!(
        err.contains(&"ObjectFilter::Counters".to_owned()),
        "{err:?}"
    );

    // Valid LookTake followed by an unrelated Reveal still refuses Operation::Reveal.
    let extra = format!(
        "{},{lone_reveal}",
        look_take_chain(6, 1, r#"{"kind":"CardType","args":"Artifact"}"#, true, HAND)
    );
    let err = lower::judge(&schema, &spell_face(&extra)).unwrap_err();
    assert_eq!(err, vec!["Operation::Reveal"]);

    // Direct ability::body on a lone Reveal also refuses Operation::Reveal.
    let body = json(&format!(r#"{{"instructions":[{lone_reveal}]}}"#));
    assert_eq!(
        ability::body(Some(&body), Vec::new()).unwrap_err(),
        "Operation::Reveal"
    );
}

fn search_op(result: u32) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":{result},"operation":{{"kind":"Search","args":{{"also":[],"choices":[{{"constraints":[],"count":{{"UpTo":{{"kind":"Constant","args":1}}}},"filter":{{"kind":"Subtype","args":"Plains"}}}}],"either":false,"library_owner":{YOU},"outside":false,"searcher":{YOU},"top":null}}}}}}}}"#
    )
}

fn reveal_sel(selected: u32) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"Reveal","args":{{"objects":{{"kind":"Selected","args":{selected}}}}}}}}}}}"#
    )
}

/// CR 701.20a: `Reveal(Selected(1))` after `[GainLife(0), Search(1)]`
/// normalizes to `Library::RevealFound(0)`, while revealing an earlier
/// overwritten search (`[Search(0), Search(1), Reveal(Selected(0))]`) refuses.
#[test]
fn reveal_found_normalizes_latest_search_and_refuses_stale_search() {
    let s = mini_schema();
    let schema = Schema::new(&s).expect("schema");

    let gain = format!(
        r#"{{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"GainLife","args":{{"players":{{"kind":"One","args":{YOU}}},"amount":{{"kind":"Constant","args":2}}}}}}}}}}"#
    );
    let live = format!("{gain},{},{}", search_op(1), reveal_sel(1));
    let lowered = lower::judge(&schema, &spell_face(&live)).expect("gain + search + reveal lowers");
    let [Ability::Spell(body)] = lowered.card.abilities.as_slice() else {
        panic!("{:?}", lowered.card.abilities);
    };
    assert_eq!(
        body.effects.last(),
        Some(&Effect::Library(Box::new(Library::RevealFound(0))))
    );

    let stale = format!("{},{},{}", search_op(0), search_op(1), reveal_sel(0));
    let err = lower::judge(&schema, &spell_face(&stale)).unwrap_err();
    assert_eq!(err, vec!["shape:reveal earlier search"]);
    let err_lower = lower::lower(&spell_face(&stale)).unwrap_err();
    assert_eq!(err_lower, "shape:reveal earlier search");
}

/// CR 608.2d: a take to the hand accepts the one constraint that its card can go to that hand,
/// which no card of a library fails; "can move to the battlefield" holds for every
/// artifact card (CR 110.4a), and a hand with counters refuses.
#[test]
fn a_take_to_the_hand_accepts_only_its_own_can_move_to() {
    let chain = look_take_chain(5, 1, r#"{"kind":"CardType","args":"Artifact"}"#, true, HAND);
    let own = format!(r#""constraints":[{{"CanMoveTo":{{"destination":{HAND}}}}}]"#);
    assert_eq!(chain.matches(&own).count(), 1);
    let s = mini_schema();
    let schema = Schema::new(&s).expect("schema");
    let with = |c: &str| {
        let chain = chain.replace(&own, &format!(r#""constraints":[{c}]"#));
        lower::judge(&schema, &spell_face(&chain)).map(|l| format!("{:?}", l.card.abilities))
    };
    let to = |d: &str| format!(r#"{{"CanMoveTo":{{"destination":{d}}}}}"#);
    let taken = with(&to(HAND)).expect("the take's own place lowers");
    assert!(taken.contains("LookTake") && taken.contains("Zone(Hand)"), "{taken}");
    let counted = r#"{"OwnersHand":{"counters":[["P1P1",1]],"states":[]}}"#;
    let permanent = with(&to(BF_UNTAPPED)).expect("a card that can enter lowers");
    assert!(permanent.contains("Type(Artifact)") && !permanent.contains("AnyOf"), "{permanent}");
    assert!(permanent.contains("Move(Moved(129), Hand)"), "{permanent}");
    assert!(with(&to(counted)).is_err(), "a hand with counters");
    let twice = with(&format!("{0},{0}", to(HAND))).expect("the same constraint twice is one");
    assert!(twice.contains("Type(Artifact)") && twice.contains("Move(Moved(129), Hand)"), "{twice}");
}

/// CR 304.4, 307.4, 110.4a: `LookTake` with `CanMoveTo(Battlefield)` restricts
/// `pick` to permanent card types when `pick` does not already imply one.
#[test]
fn look_take_can_move_battlefield_restricts_to_permanent_cards() {
    let s = mini_schema();
    let schema = Schema::new(&s).expect("schema");
    let perm_types = Filter::AnyOf(vec![
        Filter::Type(CardType::Artifact),
        Filter::Type(CardType::Battle),
        Filter::Type(CardType::Creature),
        Filter::Type(CardType::Enchantment),
        Filter::Type(CardType::Land),
        Filter::Type(CardType::Planeswalker),
    ]);

    // Case 1: ChooseObjects directly on Observed(0) (no Matching filter) + CanMoveTo(Battlefield).
    let look = look_op(5);
    let choose_any = format!(
        r#"{{"kind":"Effect","args":{{"result":1,"operation":{{"kind":"ChooseObjects","args":{{
            "player":{YOU},"count":{{"UpTo":{{"kind":"Constant","args":1}}}},
            "constraints":[{{"CanMoveTo":{{"destination":{BF_UNTAPPED}}}}}],
            "objects":{{"kind":"InZone","args":{{"objects":{{"kind":"Observed","args":0}},"zone":"Library"}}}}
        }}}}}}}}"#
    );
    let mv = format!(
        r#"{{"kind":"Effect","args":{{"result":2,"operation":{{"kind":"Move","args":{{
            "destination":{BF_UNTAPPED},"objects":{{"kind":"Selected","args":1}},"qualifiers":[]
        }}}}}}}}"#
    );
    let reord = format!(
        r#"{{"kind":"Effect","args":{{"result":4294967294,"operation":{{"kind":"ReorderLibrary","args":{{
            "chooser":{YOU},"end":"Bottom","library_owner":{YOU},"order":"Random",
            "objects":{{"kind":"InZone","args":{{
                "zone":"Library",
                "objects":{{"kind":"Difference","args":{{
                    "objects":{{"kind":"Observed","args":0}},
                    "excluding":{{"kind":"Union","args":[{{"kind":"Transition","args":{{"phase":"Before","result":2}}}}]}}
                }}}}
            }}}}
        }}}}}}}}"#
    );
    let any_chain = format!("{look},{choose_any},{mv},{reord}");
    let lowered = lower::judge(&schema, &spell_face(&any_chain)).expect("can-move bf any lowers");
    let [Ability::Spell(body)] = lowered.card.abilities.as_slice() else {
        panic!("{:?}", lowered.card.abilities);
    };
    assert_eq!(
        body.effects,
        vec![Effect::Library(Box::new(Library::LookTake {
            player: PlayerRef::You,
            n: Num::Fixed(5),
            pick: perm_types.clone(),
            upto: 1,
            reveal: false,
            to: Dest::Battlefield,
            tapped: false,
        }))]
    );

    // Case 2: Matching(ManaValue <= 3) + CanMoveTo(Battlefield) conjoins permanent card types.
    let mv3 = r#"{"kind":"Property","args":{"property":"ManaValue","test":{"kind":"Compare","args":{"comparison":"LessOrEqual","value":{"kind":"Constant","args":3}}}}}"#;
    let mv3_chain = look_take_chain(4, 1, mv3, false, BF_UNTAPPED);
    let lowered = lower::judge(&schema, &spell_face(&mv3_chain)).expect("can-move bf mv3 lowers");
    let [Ability::Spell(body)] = lowered.card.abilities.as_slice() else {
        panic!("{:?}", lowered.card.abilities);
    };
    assert_eq!(
        body.effects,
        vec![Effect::Library(Box::new(Library::LookTake {
            player: PlayerRef::You,
            n: Num::Fixed(4),
            pick: Filter::AllOf(vec![
                Filter::Compare(Prop::ManaValue, Cmp::Le, Num::Fixed(3)),
                perm_types,
            ]),
            upto: 1,
            reveal: false,
            to: Dest::Battlefield,
            tapped: false,
        }))]
    );
}
