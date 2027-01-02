//! Lowering an activation condition (`limits.condition`, CR 602.5b) onto
//! `gx_ir::ability::ActCond`: the two shapes the release writes, and the
//! refusals for anything the engine leg cannot test. The samples are written
//! by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, ActCond, Limits};
use gx_front::ir::filter::{CardType, Filter, Prop};
use gx_front::ir::value::{Cmp, Value};
use gx_front::json::{Value as J, parse};
use gx_front::lower::ability;

fn json(s: &str) -> J {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The body of "gain 1 life": one Effect instruction.
const BODY: &str = r#"{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"GainLife","args":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"amount":{"kind":"Constant","args":1}}}}}]}"#;

/// One `{T}` activated ability whose limits carry `condition`.
fn activated(condition: &str) -> J {
    json(&format!(
        r#"{{"kind":"Activated","args":{{"origin":"Ordinary",
            "cost":{{"parts":["TapSymbol"]}},
            "limits":{{"activators":null,"condition":{condition},"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},
            "body":{BODY}}}}}"#
    ))
}

fn lower(condition: &str) -> Result<Ability, String> {
    ability::ability(&activated(condition))
}

fn limits(condition: &str) -> Limits {
    match lower(condition) {
        Ok(Ability::Activated { limits, .. }) => limits,
        other => panic!("expected an activated ability, got {other:?}"),
    }
}

/// "Activate only if you control a creature with power 4 or greater": one
/// `Controls` with a power atom, the controller leaf the engine adds.
#[test]
fn a_controls_condition_lowers_to_its_count_and_filter() {
    let c = r#"{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{"scope":{"Players":{"zone":"Battlefield","players":{"kind":"One","args":{"kind":"AbilityController"}}}},"kind":"Permanent","filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"Property","args":{"property":"Power","test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":4}}}}}]}}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":1}}}}}"#;
    let want = ActCond::Controls {
        n: 1,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Compare(Prop::Power, Cmp::Ge, Value::Fixed(4)),
        ]),
    };
    assert_eq!(limits(c).cond, Some(want));
}

/// "Activate only if you control five or more Gnomes": a count compared with
/// a constant, its controller leaf removed and the one-element `AllOf`
/// unwrapped.
#[test]
fn a_count_condition_lowers_to_a_subtype_and_a_count() {
    let c = r#"{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{
        "filter":{"kind":"AllOf","args":[
            {"kind":"Subtype","args":"Gnome"},
            {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}
        ]},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":5}}}}}"#;
    let want = ActCond::Controls {
        n: 5,
        filter: Filter::Subtype("Gnome".into()),
    };
    assert_eq!(limits(c).cond, Some(want));
}

/// A condition the engine leg cannot test refuses by name.
#[test]
fn an_unsupported_condition_refuses() {
    for (c, why) in [
        (r#"{"kind":"YourTurn"}"#, "Condition::YourTurn"),
        // Not the ability's controller.
        (r#"{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{"scope":{"Players":{"zone":"Battlefield","players":{"kind":"One","args":{"kind":"One","args":{"kind":"You"}}}}},"kind":"Permanent","filter":{"kind":"CardType","args":"Creature"}}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":1}}}}}"#, "shape:controls player"),
        // Out of the 1..=255 range.
        (r#"{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{"scope":{"Players":{"zone":"Battlefield","players":{"kind":"One","args":{"kind":"AbilityController"}}}},"kind":"Permanent","filter":{"kind":"CardType","args":"Creature"}}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":0}}}}}"#, "shape:activation limits"),
        (r#"{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{"scope":{"Players":{"zone":"Battlefield","players":{"kind":"One","args":{"kind":"AbilityController"}}}},"kind":"Permanent","filter":{"kind":"CardType","args":"Creature"}}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":300}}}}}"#, "shape:activation limits"),
        // A leaf the leg does not test.
        (r#"{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{"scope":{"Players":{"zone":"Battlefield","players":{"kind":"One","args":{"kind":"AbilityController"}}}},"kind":"Permanent","filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"Tapped"}]}}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":1}}}}}"#, "shape:activation limits"),
    ] {
        assert_eq!(
            lower(c).map(|a| format!("{a:?}")),
            Err(why.to_owned()),
            "{c}"
        );
    }
}

/// CR 602.5b, 102.1: "activate only during your turn".
#[test]
fn your_turn_lowers() {
    let c = r#"{"kind":"PlayerIsActive","args":{"kind":"AbilityController"}}"#;
    assert_eq!(limits(c).cond, Some(ActCond::YourTurn));
    // Another player's turn keeps the refusal.
    let other = r#"{"kind":"PlayerIsActive","args":{"kind":"Target","args":{"slot":0,"index":0}}}"#;
    assert_eq!(
        lower(other).err().as_deref(),
        Some("shape:activation limits")
    );
}

/// A count of every card in one of the activator's zones.
fn cards(zone: &str, filter: &str, cmp: &str, n: i64) -> String {
    format!(
        r#"{{"kind":"Compare","args":{{"left":{{"kind":"CountObjects","args":{{"kind":"Zone","args":{{
            "filter":{filter},"kind":"Card",
            "scope":{{"Players":{{"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},"zone":"{zone}"}}}}}}}}}},
            "test":{{"kind":"Compare","args":{{"comparison":"{cmp}","value":{{"kind":"Constant","args":{n}}}}}}}}}}}"#
    )
}

/// CR 602.5b, 404.1, 402.1: "seven or more cards in your graveyard" and "no
/// cards in hand"; a filtered count and another comparison refuse.
#[test]
fn cards_in_a_zone_lower() {
    use gx_front::ir::filter::Zone;
    let any = r#"{"kind":"Any"}"#;
    assert_eq!(
        limits(&cards("Graveyard", any, "GreaterOrEqual", 7)).cond,
        Some(ActCond::CardsIn {
            zone: Zone::Graveyard,
            n: 7,
            exact: false
        })
    );
    assert_eq!(
        limits(&cards("Hand", any, "Equal", 0)).cond,
        Some(ActCond::CardsIn {
            zone: Zone::Hand,
            n: 0,
            exact: true
        })
    );
    let creature = r#"{"kind":"CardType","args":"Creature"}"#;
    for c in [
        cards("Hand", creature, "GreaterOrEqual", 2),
        cards("Graveyard", creature, "Equal", 2),
        cards("Graveyard", creature, "GreaterOrEqual", 0),
        cards("Graveyard", any, "Less", 0),
        cards("Hand", any, "GreaterOrEqual", 0),
    ] {
        assert_eq!(
            lower(&c).err().as_deref(),
            Some("shape:activation limits"),
            "{c}"
        );
    }
}

/// A "you control N or more <filter>" count over the controller's own
/// battlefield, with `filter` as the release writes it.
fn controls_where(filter: &str) -> String {
    format!(
        r#"{{"kind":"Compare","args":{{"left":{{"kind":"CountObjects","args":{{"kind":"Zone","args":{{"scope":{{"Players":{{"zone":"Battlefield","players":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}}},"kind":"Permanent","filter":{filter}}}}}}},"test":{{"kind":"Compare","args":{{"comparison":"GreaterOrEqual","value":{{"kind":"Constant","args":1}}}}}}}}}}"#
    )
}

/// CR 602.5b, 109.5: "activate only if you control a Forest or an Island"
/// keeps the union as one `AnyOf` filter of its members.
#[test]
fn a_union_of_subtypes_lowers() {
    let f = r#"{"kind":"AnyOf","args":[{"kind":"Subtype","args":"Forest"},{"kind":"Subtype","args":"Island"}]}"#;
    let want = ActCond::Controls {
        n: 1,
        filter: Filter::AnyOf(vec![
            Filter::Subtype("Forest".into()),
            Filter::Subtype("Island".into()),
        ]),
    };
    assert_eq!(limits(&controls_where(f)).cond, Some(want));
}

/// A union of a card type and a power test lowers; a member the leg does not
/// test (a tapped state) still refuses the whole union by name.
#[test]
fn a_union_of_type_and_power_lowers_and_an_untested_member_refuses() {
    let power = r#"{"kind":"Property","args":{"property":"Power","test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":4}}}}}"#;
    let f =
        format!(r#"{{"kind":"AnyOf","args":[{{"kind":"CardType","args":"Artifact"}},{power}]}}"#);
    let want = ActCond::Controls {
        n: 1,
        filter: Filter::AnyOf(vec![
            Filter::Type(CardType::Artifact),
            Filter::Compare(Prop::Power, Cmp::Ge, Value::Fixed(4)),
        ]),
    };
    assert_eq!(limits(&controls_where(&f)).cond, Some(want));
    let bad =
        r#"{"kind":"AnyOf","args":[{"kind":"CardType","args":"Artifact"},{"kind":"Tapped"}]}"#;
    assert_eq!(
        lower(&controls_where(bad)).err().as_deref(),
        Some("shape:activation limits")
    );
}

/// CR 602.5b, 105.2, 109.5: a colour leaf, a union of colours, and a union of
/// coloured permanents lower; an untested leaf nested inside a union branch
/// still refuses `shape:activation limits`.
#[test]
fn a_colour_count_and_colour_union_lower() {
    use gx_front::ir::filter::Colour;
    // Direct union of colours.
    let rg = r#"{"kind":"AnyOf","args":[{"kind":"Color","args":"Red"},{"kind":"Color","args":"Green"}]}"#;
    assert_eq!(
        limits(&controls_where(rg)).cond,
        Some(ActCond::Controls {
            n: 1,
            filter: Filter::AnyOf(vec![Filter::Colour(Colour::R), Filter::Colour(Colour::G)]),
        })
    );
    // Union of coloured creatures (AllOf inside AnyOf).
    let rg_creatures = r#"{"kind":"AnyOf","args":[
        {"kind":"AllOf","args":[{"kind":"Color","args":"Red"},{"kind":"CardType","args":"Creature"}]},
        {"kind":"AllOf","args":[{"kind":"Color","args":"Green"},{"kind":"CardType","args":"Creature"}]}
    ]}"#;
    assert_eq!(
        limits(&controls_where(rg_creatures)).cond,
        Some(ActCond::Controls {
            n: 1,
            filter: Filter::AnyOf(vec![
                Filter::AllOf(vec![
                    Filter::Colour(Colour::R),
                    Filter::Type(CardType::Creature),
                ]),
                Filter::AllOf(vec![
                    Filter::Colour(Colour::G),
                    Filter::Type(CardType::Creature),
                ]),
            ]),
        })
    );
    // "Activate only if you control two or more red permanents".
    let two_red = r#"{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{
        "filter":{"kind":"AllOf","args":[
            {"kind":"Color","args":"Red"},
            {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}
        ]},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":2}}}}}"#;
    assert_eq!(
        limits(two_red).cond,
        Some(ActCond::Controls {
            n: 2,
            filter: Filter::Colour(Colour::R),
        })
    );
    // An untested leaf nested inside a union branch still refuses.
    let bad = r#"{"kind":"AnyOf","args":[
        {"kind":"AllOf","args":[{"kind":"Color","args":"Red"},{"kind":"Tapped"}]},
        {"kind":"Color","args":"Green"}
    ]}"#;
    assert_eq!(
        lower(&controls_where(bad)).err().as_deref(),
        Some("shape:activation limits")
    );
}

/// An `ObjectMatches` condition over `object` with `filter`, as the release
/// writes "activate only if this is a creature".
fn matches_cond(object: &str, filter: &str) -> String {
    format!(r#"{{"kind":"ObjectMatches","args":{{"object":{object},"filter":{filter}}}}}"#)
}

/// CR 602.5b: "activate only if this is a creature" and "only if this
/// creature's power is 4 or greater" test the source itself.
#[test]
fn a_source_condition_lowers_to_its_filter() {
    let src = r#"{"kind":"Source"}"#;
    let creature = r#"{"kind":"CardType","args":"Creature"}"#;
    assert_eq!(
        limits(&matches_cond(src, creature)).cond,
        Some(ActCond::SourceMatches(Filter::Type(CardType::Creature)))
    );
    let power = r#"{"kind":"Property","args":{"property":"Power","test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":4}}}}}"#;
    assert_eq!(
        limits(&matches_cond(src, power)).cond,
        Some(ActCond::SourceMatches(Filter::Compare(
            Prop::Power,
            Cmp::Ge,
            Value::Fixed(4)
        )))
    );
}

/// Another object, or a leaf the leg does not test (tapped, not attacking),
/// keeps the refusal by name.
#[test]
fn a_source_condition_over_another_object_or_an_untested_leaf_refuses() {
    let attached = r#"{"kind":"AttachedTo","args":{"kind":"Source"}}"#;
    let tapped = r#"{"kind":"Tapped"}"#;
    for c in [
        matches_cond(attached, tapped),
        matches_cond(r#"{"kind":"Source"}"#, tapped),
        matches_cond(
            r#"{"kind":"Source"}"#,
            r#"{"kind":"Not","args":{"kind":"Attacking"}}"#,
        ),
    ] {
        assert_eq!(
            lower(&c).err().as_deref(),
            Some("shape:activation limits"),
            "{c}"
        );
    }
}

/// CR 602.5b, 122.1, 506.4, 702.1: the source's own counters of a kind
/// against a constant, its being attacking or blocking, and a keyword it
/// lacks are leaves the source test reads.
#[test]
fn a_source_condition_on_counters_combat_or_a_missing_keyword_lowers() {
    use gx_front::ir::keyword::Keyword;
    let src = r#"{"kind":"Source"}"#;
    let bricks = r#"{"kind":"Counters","args":{"comparison":"GreaterOrEqual","kind":{"Named":"BrickCounter"},"value":{"kind":"Constant","args":3}}}"#;
    assert!(matches!(
        limits(&matches_cond(src, bricks)).cond,
        Some(ActCond::SourceMatches(Filter::Counters {
            cmp: Cmp::Ge,
            value: Value::Fixed(3),
            ..
        }))
    ));
    let combat = r#"{"kind":"AnyOf","args":[{"kind":"Attacking"},{"kind":"Blocking"}]}"#;
    assert_eq!(
        limits(&matches_cond(src, combat)).cond,
        Some(ActCond::SourceMatches(Filter::AnyOf(vec![
            Filter::Attacking,
            Filter::Blocking
        ])))
    );
    let no_defender = r#"{"kind":"Not","args":{"kind":"HasKeyword","args":{"kind":"Defender"}}}"#;
    assert_eq!(
        limits(&matches_cond(src, no_defender)).cond,
        Some(ActCond::SourceMatches(Filter::Not(Box::new(
            Filter::Keyword(Keyword::Defender)
        ))))
    );
}

/// A `Compare` of an `EventHistory` `event` (measure `Occurrences`, this
/// turn) against `cmp value`, as the release writes "only if a creature died
/// this turn".
fn history_cond(event: &str, measure: &str, cmp: &str, value: i64) -> String {
    format!(
        r#"{{"kind":"Compare","args":{{"left":{{"kind":"EventHistory","args":{{"event":{event},"measure":"{measure}","window":"ThisTurn"}}}},"test":{{"kind":"Compare","args":{{"comparison":"{cmp}","value":{{"kind":"Constant","args":{value}}}}}}}}}}}"#
    )
}

const DIED: &str = r#"{"ZoneChange":{"from":"Battlefield","to":"Graveyard","objects":{"kind":"CardType","args":"Creature"}}}"#;
const GAINED: &str = r#"{"Player":{"event":"GainsLife","objects":null,"players":{"kind":"One","args":{"kind":"AbilityController"}}}}"#;
const CAST: &str = r#"{"Spell":{"event":"Cast","players":{"kind":"One","args":{"kind":"AbilityController"}},"spells":{"kind":"Any"}}}"#;
const DISCARD: &str = r#"{"Player":{"event":"Discards","objects":null,"players":{"kind":"One","args":{"kind":"AbilityController"}}}}"#;

/// CR 602.5b, 500.4: "only if a creature died this turn", "only if you gained
/// life this turn" and "only if you cast a spell this turn" are a tally of
/// this turn against a constant.
#[test]
fn a_turn_history_condition_lowers_to_its_tally() {
    use gx_front::ir::arith::History;
    use gx_front::ir::filter::{PlayerRef, PlayerSet};
    assert_eq!(
        limits(&history_cond(DIED, "Occurrences", "GreaterOrEqual", 5)).cond,
        Some(ActCond::TurnHistory {
            who: PlayerSet::All,
            history: History::CreaturesDied,
            cmp: Cmp::Ge,
            n: 5
        })
    );
    assert_eq!(
        limits(&history_cond(GAINED, "Occurrences", "GreaterOrEqual", 1)).cond,
        Some(ActCond::TurnHistory {
            who: PlayerSet::One(PlayerRef::You),
            history: History::LifeGained,
            cmp: Cmp::Ge,
            n: 1
        })
    );
    assert_eq!(
        limits(&history_cond(CAST, "Occurrences", "GreaterOrEqual", 1)).cond,
        Some(ActCond::TurnHistory {
            who: PlayerSet::One(PlayerRef::You),
            history: History::SpellsCast,
            cmp: Cmp::Ge,
            n: 1
        })
    );
}

/// A tally the engine keeps none for (a discard), a count of life events
/// that is not "at least once", or a constant past a byte refuses by name.
#[test]
fn an_unkept_tally_or_count_refuses() {
    for (c, why) in [
        (
            history_cond(DISCARD, "Occurrences", "GreaterOrEqual", 1),
            "Expr::EventHistory",
        ),
        (
            history_cond(GAINED, "Occurrences", "GreaterOrEqual", 2),
            "shape:history count",
        ),
        (
            history_cond(DIED, "Occurrences", "GreaterOrEqual", 300),
            "shape:activation limits",
        ),
    ] {
        assert_eq!(lower(&c).err().as_deref(), Some(why), "{c}");
    }
}

/// CR 602.5b, 702: a keyword leaf ("activate only if you control a creature
/// with flying") lowers into `ActCond::Controls`.
#[test]
fn a_keyword_count_lowers() {
    use gx_front::ir::keyword::Keyword;
    let f = r#"{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"HasKeyword","args":{"kind":"Flying"}}]}"#;
    let want = ActCond::Controls {
        n: 1,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Keyword(Keyword::Flying),
        ]),
    };
    assert_eq!(limits(&controls_where(f)).cond, Some(want));
}

/// "Activate only during your upkeep" (CR 602.5b, 503.1): a `PlayerState` of
/// the controller's upkeep lowers to `YourUpkeep`; another player's upkeep or
/// another state still refuses.
#[test]
fn your_upkeep_lowers_and_other_player_states_refuse() {
    let state = |p: &str, s: &str| {
        format!(r#"{{"kind":"PlayerState","args":{{"player":{{"kind":"{p}"}},"state":"{s}"}}}}"#)
    };
    assert_eq!(
        limits(&state("AbilityController", "InTheirUpkeep")).cond,
        Some(ActCond::YourUpkeep)
    );
    assert!(lower(&state("AbilityController", "BeingAttacked")).is_err());
    assert!(lower(&state("EachOpponent", "InTheirUpkeep")).is_err());
}

/// The real cards with upkeep limits (bare, presented, graveyard-scoped, and
/// `AllOf`-combined) lower whole, and the kinds are exempt only inside an
/// activated ability whose limits condition is that test (never a `Scoped`
/// wrapper's own condition).
#[test]
fn a_real_upkeep_limited_ability_lowers() {
    let Some(dir) = gx_front::ogram::default_dir() else {
        println!("activate_only_if: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let rel = gx_front::ogram::Release::open(&dir).expect("pinned release");
    let ix = gx_front::lower::index::Index::open(&rel).expect("index");
    let has_upkeep = |cond: Option<&ActCond>| match cond {
        Some(ActCond::YourUpkeep) => true,
        Some(ActCond::AllOf(all)) => all.contains(&ActCond::YourUpkeep),
        _ => false,
    };
    for id in [
        "2493fe65-2ecb-418f-8e4e-797f83475c73",
        "04d8615c-3883-4251-9790-1d8a4a40e142",
        "884260cf-b3f3-43a4-82b6-4f6a0b19cc75",
        "e49771ab-cabb-4a5f-aef3-a0ac8147e6bf",
        "fb7adbee-a3b0-42bf-988f-9d4faf6bd006",
    ] {
        let l = ix
            .lower_one(id)
            .unwrap_or_else(|e| panic!("{id} lowers: {e:?}"))
            .unwrap_or_else(|| panic!("{id} should lower"));
        assert!(
            l.card.abilities.iter().any(|a| match a {
                Ability::Activated { limits, .. } => has_upkeep(limits.cond.as_ref()),
                Ability::Scoped(s) => matches!(
                    &s.ability,
                    Ability::Activated { limits, .. } if has_upkeep(limits.cond.as_ref())
                ),
                _ => false,
            }),
            "{id} should carry ActCond::YourUpkeep"
        );
    }
}

/// A `Scoped` wrapper whose own condition holds `InTheirUpkeep` is not
/// exempted as an activated ability's limits condition (CR 602.5b, 503.1).
#[test]
fn scoped_condition_upkeep_is_not_exempt() {
    let raw = r#"{
        "characteristics": {
            "card_types": ["Creature"], "supertypes": [], "subtypes": [],
            "mana_cost": [], "power_toughness": [2, 2]
        },
        "abilities": [{
            "kind": "Scoped",
            "args": {
                "zones": ["Graveyard"],
                "condition": {"kind": "PlayerState", "args": {"player": {"kind": "AbilityController"}, "state": "InTheirUpkeep"}},
                "ability": {
                    "kind": "Activated",
                    "args": {
                        "origin": "Ordinary",
                        "cost": {"parts": []},
                        "limits": {"activators": null, "condition": null, "keyword": null, "modifiers": [], "once": false, "once_each_turn": false, "sorcery": false},
                        "announcement": {"modes": null, "targets": []},
                        "body": {"instructions": []}
                    }
                }
            }
        }]
    }"#;
    let rec = gx_front::ogram::FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "ScopedCond".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json(raw),
    };
    assert!(gx_front::lower::lower(&rec).is_err());
}

/// "Activate only if a card of one kind is in your graveyard" (CR 602.5b,
/// 404.1): a filtered count of the graveyard, at least one.
#[test]
fn a_filtered_graveyard_count_lowers() {
    let elf = r#"{"kind":"Subtype","args":"Elf"}"#;
    assert_eq!(
        limits(&cards("Graveyard", elf, "GreaterOrEqual", 1)).cond,
        Some(ActCond::YardWhere {
            n: 1,
            filter: Filter::Subtype("Elf".into())
        })
    );
}

/// A creature set the activator controls, as the release writes it.
const YOUR_CREATURES: &str = r#"{"args":{"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}"#;

fn compare(left: &str, cmp: &str, n: i64) -> String {
    format!(
        r#"{{"kind":"Compare","args":{{"left":{left},"test":{{"args":{{"comparison":"{cmp}","value":{{"args":{n},"kind":"Constant"}}}},"kind":"Compare"}}}}}}"#
    )
}

fn sum_power(set: &str) -> String {
    format!(r#"{{"args":{{"aggregation":"Sum","objects":{set},"property":"Power"}},"kind":"Aggregate"}}"#)
}

fn powers(set: &str) -> String {
    format!(r#"{{"args":{{"objects":{set},"property":"Powers"}},"kind":"CountDistinct"}}"#)
}

/// "Activate only if the total power of creatures you control is N or more"
/// and "N creatures with different powers" (CR 602.5b, 208.1): the leaf for
/// the controller is the leg's own, so the filter keeps the creature type.
#[test]
fn a_total_power_and_distinct_powers_lower() {
    assert_eq!(
        limits(&compare(&sum_power(YOUR_CREATURES), "GreaterOrEqual", 8)).cond,
        Some(ActCond::TotalPower {
            n: 8,
            filter: Filter::Type(CardType::Creature)
        })
    );
    assert_eq!(
        limits(&compare(&powers(YOUR_CREATURES), "GreaterOrEqual", 3)).cond,
        Some(ActCond::DifferentPowers {
            n: 3,
            filter: Filter::Type(CardType::Creature)
        })
    );
}

/// A total over every player's creatures, another comparison, a zero count
/// and a property other than power refuse.
#[test]
fn a_total_of_another_set_or_comparison_refuses() {
    let anyone = YOUR_CREATURES.replace(
        r#"{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}"#,
        r#"{"args":"Creature","kind":"CardType"}"#,
    );
    for c in [
        compare(&sum_power(&anyone), "GreaterOrEqual", 8),
        compare(&sum_power(YOUR_CREATURES), "LessOrEqual", 8),
        compare(&sum_power(YOUR_CREATURES), "GreaterOrEqual", 0),
        compare(&powers(&anyone), "GreaterOrEqual", 3),
        compare(&powers(YOUR_CREATURES), "Equal", 3),
    ] {
        assert_eq!(
            lower(&c).err().as_deref(),
            Some("shape:activation limits"),
            "{c}"
        );
    }
}

/// The different card types among the cards of `players`' `zone` passing
/// `filter`.
fn card_types(players: &str, zone: &str, filter: &str) -> String {
    format!(
        r#"{{"args":{{"objects":{{"args":{{"filter":{filter},"kind":"Card","scope":{{"Players":{{"players":{players},"zone":"{zone}"}}}}}},"kind":"Zone"}},"property":"CardTypes"}},"kind":"CountDistinct"}}"#
    )
}

const YOU: &str = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;
const ANY: &str = r#"{"kind":"Any"}"#;

/// Delirium, "four or more card types among cards in your graveyard" (CR
/// 602.5b, 205.2a, 404.1), lowers to the graveyard's type count; another
/// player's graveyard, a narrowed set, another zone, another comparison or
/// any player activating it refuses.
#[test]
fn delirium_lowers_to_the_yard_type_count() {
    let yard = card_types(YOU, "Graveyard", ANY);
    assert_eq!(
        limits(&compare(&yard, "GreaterOrEqual", 4)).cond,
        Some(ActCond::YardTypes {
            prop: gx_ir::arith::DistinctProp::CardTypes,
            n: 4,
        })
    );
    let theirs = r#"{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}"#;
    let creature = r#"{"args":"Creature","kind":"CardType"}"#;
    for c in [
        compare(&card_types(theirs, "Graveyard", ANY), "GreaterOrEqual", 4),
        compare(&card_types(YOU, "Graveyard", creature), "GreaterOrEqual", 4),
        compare(&card_types(YOU, "Hand", ANY), "GreaterOrEqual", 4),
        compare(&yard, "Equal", 4),
        compare(&yard, "GreaterOrEqual", 0),
    ] {
        assert_eq!(
            lower(&c).err().as_deref(),
            Some("shape:activation limits"),
            "{c}"
        );
    }
    let all = json(&format!(
        r#"{{"kind":"Activated","args":{{"origin":"Ordinary","cost":{{"parts":["TapSymbol"]}},
            "limits":{{"activators":{{"kind":"All"}},"condition":{},"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},
            "body":{BODY}}}}}"#,
        compare(&yard, "GreaterOrEqual", 4)
    ));
    assert_eq!(
        ability::ability(&all).err().as_deref(),
        Some("shape:activation limits")
    );
}

/// One `{T}` activated ability whose limits hold the one modifier `rule`
/// (an `ActivationRule` args object), no condition.
fn with_rule(rule: &str, condition: &str) -> J {
    json(&format!(
        r#"{{"kind":"Activated","args":{{"origin":"Ordinary",
            "cost":{{"parts":["TapSymbol"]}},
            "limits":{{"activators":null,"condition":{condition},"keyword":null,"modifiers":[{{"kind":"ActivationRule","args":{rule}}}],"once":false,"once_each_turn":false,"sorcery":false}},
            "body":{BODY}}}}}"#
    ))
}

/// "Activate no more than twice each turn" (`MaxPerTurn` of a constant,
/// CR 602.5b) lowers to `ActCond::MaxPerTurn(2)`, with no cost part added.
#[test]
fn a_max_per_turn_rule_lowers_to_its_count() {
    let a = with_rule(r#"{"MaxPerTurn":{"kind":"Constant","args":2}}"#, "null");
    let Ok(Ability::Activated { cost, limits, .. }) = ability::ability(&a) else {
        panic!("expected an activated ability");
    };
    assert_eq!(limits.cond, Some(ActCond::MaxPerTurn(2)));
    assert_eq!(cost.parts.len(), 1, "no reduction was added");
}

/// A count of 0 or over 8, a count that is not a constant, a rule beside a
/// condition (the one place `Limits::cond`) and another rule refuse.
#[test]
fn a_max_per_turn_rule_with_another_shape_refuses() {
    let your_turn = r#"{"kind":"PlayerIsActive","args":{"kind":"AbilityController"}}"#;
    for a in [
        with_rule(r#"{"MaxPerTurn":{"kind":"Constant","args":0}}"#, "null"),
        with_rule(r#"{"MaxPerTurn":{"kind":"Constant","args":9}}"#, "null"),
        with_rule(r#"{"MaxPerTurn":{"kind":"X","args":null}}"#, "null"),
        with_rule(r#"{"MaxPerTurn":{"kind":"Constant","args":2}}"#, your_turn),
    ] {
        assert!(ability::ability(&a).is_err(), "{a:?}");
    }
}

/// "Activate only if enchanted permanent is untapped" lowers to `HostUntapped`;
/// the same object with another test (here "is tapped") refuses.
#[test]
fn an_untapped_host_condition_lowers_and_another_test_on_it_refuses() {
    let host = |filter: &str| {
        format!(
            r#"{{"kind":"ObjectMatches","args":{{"object":{{"kind":"AttachedTo","args":{{"kind":"Source"}}}},"filter":{filter}}}}}"#
        )
    };
    let untapped = host(r#"{"kind":"Not","args":{"kind":"Tapped"}}"#);
    assert_eq!(limits(&untapped).cond, Some(ActCond::HostUntapped));
    assert!(lower(&host(r#"{"kind":"Tapped"}"#)).is_err());
    assert!(lower(&host(r#"{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}"#)).is_err());
}

/// "Tap enchanted creature" as a cost is `TapHost`.
#[test]
fn a_tap_of_the_attached_permanent_lowers_to_tap_host() {
    use gx_front::ir::cost::CostPart;
    let j = json(&format!(
        r#"{{"kind":"Activated","args":{{"origin":"Ordinary",
            "cost":{{"parts":[{{"ChangeTapState":{{"selections":[{{"choose":null,"objects":{{"kind":"One","args":{{"kind":"AttachedTo","args":{{"kind":"Source"}}}}}}}}],"symbol":false,"tapped":true}}}}]}},
            "limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},
            "body":{BODY}}}}}"#
    ));
    match ability::ability(&j) {
        Ok(Ability::Activated { cost, .. }) => assert_eq!(cost.parts, vec![CostPart::TapHost]),
        other => panic!("expected an activated ability, got {other:?}"),
    }
}

/// An `ExistsPlayer` over the ability controller's opponents with `cond`.
fn some_opponent(cond: &str) -> String {
    format!(
        r#"{{"kind":"ExistsPlayer","args":{{"binding":0,"players":{{"kind":"OpponentsOf","args":{{"kind":"AbilityController"}}}},"condition":{cond}}}}}"#
    )
}

/// The bound player.
const BOUND: &str = r#"{"kind":"One","args":{"kind":"Bound","args":0}}"#;

/// `left` compared at least `n`.
fn at_least(left: &str, n: i32) -> String {
    format!(
        r#"{{"kind":"Compare","args":{{"left":{left},"test":{{"kind":"Compare","args":{{"comparison":"GreaterOrEqual","value":{{"kind":"Constant","args":{n}}}}}}}}}}}"#
    )
}

/// CR 602.5b, 102.2: "activate only if an opponent ..." lowers to
/// `ActCond::Opponent` of the opponent condition a trigger reads: poison
/// counters (CR 122.1f), a loss of life or damage this turn (CR 119.3,
/// 120.3a), their turn (CR 102.1), cards in their graveyard and lands they
/// control, the count's filter in one form.
#[test]
fn an_opponent_condition_lowers_to_the_opponent_test() {
    use gx_front::ir::arith::History;
    use gx_front::ir::effect::Counter;
    use gx_front::ir::filter::{PlayerRef, Relation, Zone};
    use gx_front::ir::flow::Cond;
    let poison = at_least(
        &format!(
            r#"{{"kind":"CountCounters","args":{{"information":"CurrentOrLastKnown","kind":{{"Named":"PoisonCounter"}},"recipients":{{"kind":"Players","args":{BOUND}}}}}}}"#
        ),
        3,
    );
    let lost = at_least(
        &format!(
            r#"{{"kind":"EventHistory","args":{{"event":{{"Player":{{"event":"LosesLife","objects":null,"players":{BOUND}}}}},"measure":"Occurrences","window":"ThisTurn"}}}}"#
        ),
        1,
    );
    let damaged = at_least(
        &format!(
            r#"{{"kind":"EventHistory","args":{{"event":{{"Damage":{{"grouping":"SourceRecipient","kind":"Any","recipients":{{"Players":{BOUND}}},"source_kind":"Any","sources":{{"kind":"Any"}},"subject":"Recipient"}}}},"measure":"Occurrences","window":"ThisTurn"}}}}"#
        ),
        1,
    );
    let turn = r#"{"kind":"PlayerIsActive","args":{"kind":"Bound","args":0}}"#;
    let yard = at_least(
        &format!(
            r#"{{"kind":"CountObjects","args":{{"kind":"Zone","args":{{"filter":{{"kind":"Any"}},"kind":"Card","scope":{{"Players":{{"players":{BOUND},"zone":"Graveyard"}}}}}}}}}}"#
        ),
        8,
    );
    let lands = at_least(
        &format!(
            r#"{{"kind":"CountObjects","args":{{"kind":"Zone","args":{{"filter":{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Land"}},{{"kind":"ControlledBy","args":{BOUND}}}]}},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}}}}}}"#
        ),
        4,
    );
    let opp = |c: Cond| Some(ActCond::Opponent(c));
    assert_eq!(
        limits(&some_opponent(&poison)).cond,
        opp(Cond::OpponentCounters(Counter::Poison, Cmp::Ge, Value::Fixed(3)))
    );
    assert_eq!(
        limits(&some_opponent(&lost)).cond,
        opp(Cond::OpponentHistory(History::LifeLost, Cmp::Ge, Value::Fixed(1)))
    );
    assert_eq!(
        limits(&some_opponent(&damaged)).cond,
        opp(Cond::OpponentHistory(History::DamageTaken, Cmp::Ge, Value::Fixed(1)))
    );
    assert_eq!(
        limits(&some_opponent(turn)).cond,
        opp(Cond::Not(Box::new(Cond::ActivePlayerIs(PlayerRef::You))))
    );
    assert_eq!(
        limits(&some_opponent(&yard)).cond,
        opp(Cond::OpponentCount(
            Filter::AllOf(vec![Filter::Zone(Zone::Graveyard), Filter::Owner(Relation::You)]),
            Cmp::Ge,
            Value::Fixed(8)
        ))
    );
    assert_eq!(
        limits(&some_opponent(&lands)).cond,
        opp(Cond::OpponentCount(
            Filter::AllOf(vec![
                Filter::Zone(Zone::Battlefield),
                Filter::Controller(Relation::You),
                Filter::Type(CardType::Land),
            ]),
            Cmp::Ge,
            Value::Fixed(4)
        ))
    );
}

/// An opponent condition the opponent leg does not read keeps the refusal:
/// "an opponent has more life than you" (a comparison with the activator), a
/// count of an opponent's tapped lands (a leaf the count leg does not test).
#[test]
fn an_opponent_condition_the_leg_does_not_read_refuses() {
    let more_life = r#"{"kind":"Compare","args":{"left":{"kind":"PlayerNumber","args":{"number":"Life","player":{"kind":"Bound","args":0}}},"test":{"kind":"Compare","args":{"comparison":"Greater","value":{"kind":"PlayerNumber","args":{"number":"Life","player":{"kind":"AbilityController"}}}}}}}"#.to_string();
    let tapped = at_least(
        &format!(
            r#"{{"kind":"CountObjects","args":{{"kind":"Zone","args":{{"filter":{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Land"}},{{"kind":"Tapped"}},{{"kind":"ControlledBy","args":{BOUND}}}]}},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}}}}}}"#
        ),
        2,
    );
    for c in [more_life, tapped] {
        assert_eq!(
            lower(&some_opponent(&c)).err().as_deref(),
            Some("shape:activation limits"),
            "{c}"
        );
    }
}

/// The turn's events `event`, `test` against a constant.
fn events(event: &str, comparison: &str, n: i32) -> String {
    format!(
        r#"{{"kind":"Compare","args":{{"left":{{"kind":"EventHistory","args":{{"event":{event},"measure":"Occurrences","window":"ThisTurn"}}}},"test":{{"kind":"Compare","args":{{"comparison":"{comparison}","value":{{"kind":"Constant","args":{n}}}}}}}}}}}"#
    )
}

fn by_you(event: &str, objects: &str) -> String {
    format!(r#"{{"Player":{{"event":"{event}","objects":{objects},"players":{YOU}}}}}"#)
}

/// CR 602.5, 500.4: two counts of the turn, one of them enough: an "or" of two conditions, and one count
/// of either event. That count against more than one asks for their sum, which no leg holds.
#[test]
fn one_of_two_counts_of_the_turn_lowers_to_either() {
    let left = format!(
        r#"{{"Object":{{"event":"LeavesGraveyard","objects":{{"kind":"InZone","args":{{"Players":{{"zone":"Graveyard","players":{YOU}}}}}}}}}}}"#
    );
    let ate = by_you("Sacrifices", r#"{"kind":"Subtype","args":"Food"}"#);
    let arms = [events(&left, "GreaterOrEqual", 3), events(&ate, "GreaterOrEqual", 1)];
    let c = limits(&format!(r#"{{"kind":"AnyOf","args":[{}]}}"#, arms.join(","))).cond;
    let Some(ActCond::Either(a, b)) = c else {
        panic!("{c:?}");
    };
    assert_eq!(limits(&arms[0]).cond, Some(*a));
    assert_eq!(limits(&arms[1]).cond, Some(*b));

    let (scried, surveiled) = (by_you("Scries", "null"), by_you("Surveils", "null"));
    let both = format!(r#"{{"AnyOf":[{scried},{surveiled}]}}"#);
    let c = limits(&events(&both, "Greater", 0)).cond;
    let Some(ActCond::Either(a, b)) = c else {
        panic!("{c:?}");
    };
    assert_eq!(limits(&events(&scried, "GreaterOrEqual", 1)).cond, Some(*a));
    assert_eq!(limits(&events(&surveiled, "GreaterOrEqual", 1)).cond, Some(*b));
    let two = lower(&events(&both, "GreaterOrEqual", 2));
    assert_eq!(two.err().as_deref(), Some("shape:activation limits"));
}

/// The lands (`filter`) that `who` controls.
fn lands_of(who: &str) -> String {
    format!(
        r#"{{"kind":"CountObjects","args":{{"kind":"Zone","args":{{"scope":{{"Shared":"Battlefield"}},"kind":"Permanent","filter":{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Land"}},{{"kind":"ControlledBy","args":{{"kind":"One","args":{who}}}}}]}}}}}}}}"#
    )
}

/// CR 602.5, 102.1, 109.5: a count of cards asked of every player, and a lead of an opponent.
#[test]
fn any_players_hand_and_an_opponents_lead_lower() {
    let hand = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{"scope":{"Players":{"zone":"Hand","players":{"kind":"One","args":{"kind":"Bound","args":0}}}},"kind":"Card","filter":{"kind":"Any"}}}}"#;
    let some = |players: &str, left: &str, cmp: &str, value: &str| {
        limits(&format!(
            r#"{{"kind":"ExistsPlayer","args":{{"binding":0,"players":{players},"condition":{{"kind":"Compare","args":{{"left":{left},"test":{{"kind":"Compare","args":{{"comparison":"{cmp}","value":{value}}}}}}}}}}}}}"#
        ))
        .cond
    };
    let few = ActCond::CardsIn {
        zone: gx_front::ir::filter::Zone::Hand,
        n: 2,
        exact: false,
    };
    let one = r#"{"kind":"Constant","args":1}"#;
    assert_eq!(
        some(r#"{"kind":"All"}"#, hand, "LessOrEqual", one),
        Some(ActCond::SomePlayer(Box::new(ActCond::Not(Box::new(few)))))
    );
    let you = r#"{"kind":"AbilityController"}"#;
    let more = format!(
        r#"{{"kind":"Add","args":[{},{{"kind":"Constant","args":2}}]}}"#,
        lands_of(you)
    );
    let opponents = format!(r#"{{"kind":"OpponentsOf","args":{you}}}"#);
    let theirs = lands_of(r#"{"kind":"Bound","args":0}"#);
    assert_eq!(
        some(&opponents, &theirs, "GreaterOrEqual", &more),
        Some(ActCond::OpponentLeads {
            by: 1,
            filter: Filter::Type(CardType::Land),
        })
    );
}

/// CR 602.5, 309.7.
#[test]
fn a_completed_dungeon_lowers() {
    let c = r#"{"kind":"PlayerState","args":{"player":{"kind":"AbilityController"},"state":"CompletedDungeon"}}"#;
    assert_eq!(limits(c).cond, Some(ActCond::DungeonCompleted));
}
