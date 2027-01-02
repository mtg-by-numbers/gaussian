//! The damage-history filter atom's lowering (M1S-7; CR 120.2a, 510.2): a
//! filter that asks whether a candidate's controller was dealt combat damage
//! by the ability's source this turn lowers to
//! `Filter::DealtDamageToControllerBySource`, through `lower::judge` (the
//! census path). The card is the release's own JSON for Oracle id
//! 6e64f1e0; every other window, measure, grouping, source or comparison
//! refuses by shape, never by guess.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::{CardType, Filter, ObjSet, Prop};
use gx_ir::value::{Cmp, Value as Num};

/// The release's card body for Oracle id 6e64f1e0, as the release prints it.
const CARD: &str = r#"{"abilities":[{"args":{"kind":"Flying"},"kind":"Keyword"},{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"affected":{"Objects":{"args":{"kind":"Source"},"kind":"One"}},"changes":[{"args":{"power":{"args":1,"kind":"Constant"},"toughness":{"args":0,"kind":"Constant"}},"kind":"Pump"}],"duration":"EndOfTurn","evaluation":"Snapshot","source":{"kind":"Source"}},"kind":"CreateContinuousEffect"},"result":4294967295},"kind":"Effect"}]},"cost":{"parts":[{"Mana":[{"Generic":2}]}]},"limits":{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false},"origin":"Ordinary"},"kind":"Activated"},{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"objects":{"args":{"filter":{"args":[{"args":{"args":"Land","kind":"CardType"},"kind":"Not"},{"args":{"args":{"binding":0,"condition":{"args":{"left":{"args":{"event":{"Damage":{"grouping":"SourceRecipient","kind":"Combat","recipients":{"Players":{"args":{"args":0,"kind":"Bound"},"kind":"One"}},"source_kind":"Permanent","sources":{"args":{"kind":"Source"},"kind":"SameObject"},"subject":"Recipient"}},"measure":"Occurrences","window":"ThisTurn"},"kind":"EventHistory"},"test":{"args":{"comparison":"GreaterOrEqual","value":{"args":1,"kind":"Constant"}},"kind":"Compare"}},"kind":"Compare"}},"kind":"Matching"},"kind":"ControlledBy"},{"args":{"property":"ManaValue","test":{"args":{"comparison":"Equal","value":{"kind":"AnnouncedX"}},"kind":"Compare"}},"kind":"Property"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"},"regeneration":true},"kind":"Destroy"},"result":4294967295},"kind":"Effect"}]},"cost":{"parts":[{"Mana":["X"]}]},"limits":{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":true,"sorcery":false},"origin":"Ordinary"},"kind":"Activated"}],"characteristics":{"card_types":["Artifact","Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":6}],"power_toughness":[5,5],"subtypes":["Dragon"],"supertypes":[]},"schema_version":235}"#;

fn face_rec(card: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub History Dragon".into(),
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

/// The census verdict of the face, or `None` with no release.
fn judge(card: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("history_filter: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(card)))
}

/// The filter the Destroy ability's object set carries.
fn destroyed(l: &lower::Lowered) -> Filter {
    l.card
        .abilities
        .iter()
        .find_map(|a| match a {
            Ability::Activated { body, .. } => match body.effects.as_slice() {
                [Effect::Destroy(ObjSet::Zone { filter, .. })] => Some(filter.clone()),
                _ => None,
            },
            _ => None,
        })
        .unwrap_or_else(|| panic!("no destroy ability: {:?}", l.card.abilities))
}

/// CR 120.2a, 510.2: the release's `ControlledBy` of a matching player set
/// lowers to the history atom beside the other two conjuncts, and the whole
/// face judges clean.
#[test]
fn the_release_filter_lowers_to_the_history_atom() {
    let Some(r) = judge(CARD) else {
        return;
    };
    let l = r.expect("the face lowers through the census");
    assert_eq!(
        destroyed(&l),
        Filter::AllOf(vec![
            Filter::Permanent,
            Filter::AllOf(vec![
                Filter::Not(Box::new(Filter::Type(CardType::Land))),
                Filter::DealtDamageToControllerBySource,
                Filter::Compare(Prop::ManaValue, Cmp::Eq, Num::X),
            ])
        ])
    );
}

/// Any other window, measure, grouping, kind, source, recipient or
/// comparison keeps a named refusal: only this turn's occurrences are lowered.
#[test]
fn every_other_history_shape_refuses() {
    let cases = [
        (
            r#""window":"ThisTurn""#,
            r#""window":"ThisCombat""#,
            "history window",
        ),
        (
            r#""measure":"Occurrences""#,
            r#""measure":"Total""#,
            "history measure",
        ),
        (
            r#""grouping":"SourceRecipient""#,
            r#""grouping":"Recipient""#,
            "history grouping",
        ),
        (
            r#""kind":"Combat","recipients""#,
            r#""kind":"Any","recipients""#,
            "history event",
        ),
        (
            r#""source_kind":"Permanent""#,
            r#""source_kind":"Any""#,
            "history source",
        ),
        (
            r#""args":0,"kind":"Bound""#,
            r#""args":1,"kind":"Bound""#,
            "history recipient",
        ),
        (r#""binding":0"#, r#""binding":1"#, "history recipient"),
        (
            r#""comparison":"GreaterOrEqual""#,
            r#""comparison":"Equal""#,
            "history compare",
        ),
        (
            r#""value":{"args":1,"kind":"Constant"}"#,
            r#""value":{"args":2,"kind":"Constant"}"#,
            "history compare",
        ),
    ];
    for (from, to, why) in cases {
        assert!(CARD.contains(from), "{from} is not in the card");
        let Some(r) = judge(&CARD.replacen(from, to, 1)) else {
            return;
        };
        let Err(e) = r else {
            panic!("{to} must refuse");
        };
        assert!(e.contains(&format!("shape:{why}")), "{to}: {e:?}");
    }
}

/// A face of `types` whose activated ability asks whether this object or another object of
/// `asked` entered the battlefield under its controller's control this turn.
fn this_or_another_face(types: &str, asked: &str) -> FaceRec {
    let card = format!(
        r#"{{"abilities":[{{"args":{{
            "announcement":{{"modes":null,"targets":[]}},
            "body":{{"instructions":[{{"args":{{"operation":{{"args":{{
                "players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}},
                "amount":{{"args":1,"kind":"Constant"}}}},"kind":"GainLife"}},"result":4294967295}},"kind":"Effect"}}]}},
            "cost":{{"parts":["TapSymbol"]}},
            "limits":{{"activators":null,"condition":{{"args":{{
                "left":{{"args":{{
                    "event":{{"ZoneChange":{{"from":null,"objects":{{"args":[
                        {{"args":[
                            {{"args":[{{"args":"{asked}","kind":"CardType"}},{{"args":{{"args":{{"kind":"Source"}},"kind":"SameObject"}},"kind":"Not"}}],"kind":"AllOf"}},
                            {{"args":{{"kind":"Source"}},"kind":"SameObject"}}
                        ],"kind":"AnyOf"}},
                        {{"args":{{"args":{{"kind":"AbilityController"}},"kind":"One"}},"kind":"ControlledBy"}}
                    ],"kind":"AllOf"}},"to":"Battlefield"}}}},
                    "measure":"Occurrences","window":"ThisTurn"}},"kind":"EventHistory"}},
                "test":{{"args":{{"comparison":"GreaterOrEqual","value":{{"args":1,"kind":"Constant"}}}},"kind":"Compare"}}}},
                "kind":"Compare"}},
                "keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},
            "origin":"Ordinary"}},"kind":"Activated"}}],
            "characteristics":{{"card_types":["{types}"],"color_indicator":[],"defense":null,"loyalty":null,
                "mana_cost":[{{"Generic":2}}],"power_toughness":null,"subtypes":[],"supertypes":[]}}}}"#
    );
    face_rec(&card)
}

/// CR 400.7, 205.2: "this enchantment or another creature entered" cannot drop the source
/// branch, because an enchantment is not a creature; the read refuses by shape.
#[test]
fn this_enchantment_or_another_creature_refuses() {
    let err = lower::lower(&this_or_another_face("Enchantment", "Creature"))
        .expect_err("the source is not a creature");
    assert!(err.contains("shape:history zone change"), "{err}");
}

/// CR 400.7, 205.2: "this artifact or another artifact entered" is the one case the text
/// proves, so the source branch can be dropped and the face lowers.
#[test]
fn this_artifact_or_another_artifact_lowers() {
    lower::lower(&this_or_another_face("Artifact", "Artifact"))
        .expect("the source is printed as an artifact");
}
