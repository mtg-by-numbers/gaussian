//! `PlayerRef::DefendingPlayerOf` of the ability's own source (CR 506.2,
//! 508.1b): a granted attack trigger whose target is "a creature defending
//! player controls" lowers its `ControlledBy` filter to
//! `Relation::DefendingPlayerOfSource`. The ability is the release's shape for
//! the commander-conditional pump of Oracle id `63394e24`.

gx_alloc::install!();

use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::change::Change;
use gx_ir::filter::{CardType, Filter, Relation};

fn parse(s: &str) -> Value {
    json::parse(s.as_bytes()).expect("sample JSON parses")
}

/// The commander-conditional pump that grants an attack trigger.
const LIEUTENANT: &str = r#"{"args": {"ability": {"args": {"condition": {"args": {"left": {"args": {"args": {"filter": {"args": [{"args": "Commander", "kind": "State"}, {"args": {"args": {"kind": "AbilityController"}, "kind": "One"}, "kind": "OwnedBy"}], "kind": "AllOf"}, "kind": "Permanent", "scope": {"Players": {"zone": "Battlefield", "players": {"args": {"kind": "AbilityController"}, "kind": "One"}}}}, "kind": "Zone"}, "kind": "CountObjects"}, "test": {"args": {"comparison": "GreaterOrEqual", "value": {"args": 1, "kind": "Constant"}}, "kind": "Compare"}}, "kind": "Compare"}, "otherwise": [], "then": [{"args": {"affected": {"Objects": {"args": {"kind": "Source"}, "kind": "One"}}, "changes": [{"args": {"power": {"args": 2, "kind": "Constant"}, "toughness": {"args": 2, "kind": "Constant"}}, "kind": "Pump"}, {"args": {"args": {"announcement": {"modes": null, "targets": [{"chooser": null, "constraints": [], "count": {"Exactly": {"args": 1, "kind": "Constant"}}, "distribute": null, "filter": {"args": [{"args": "Creature", "kind": "CardType"}, {"args": {"args": {"args": {"kind": "Source"}, "kind": "DefendingPlayerOf"}, "kind": "One"}, "kind": "ControlledBy"}], "kind": "AllOf"}, "kind": {"Object": {"kind": "Permanent", "zones": ["Battlefield"]}}, "players": null, "slot": 0}]}, "body": {"instructions": [{"args": {"operation": {"args": {"amount": {"args": 7, "kind": "Constant"}, "preventable": true, "recipients": {"args": {"args": {"args": {"index": 0, "slot": 0}, "kind": "Target"}, "kind": "One"}, "kind": "Objects"}, "source": {"kind": "Source"}}, "kind": "DealDamage"}, "result": 4294967295}, "kind": "Effect"}]}, "event": {"Object": {"event": "Attacks", "objects": {"args": {"kind": "Source"}, "kind": "SameObject"}}}, "intervening_if": null, "limits": {"per_turn": null, "total": null}}, "kind": "Triggered"}, "kind": "GrantAbility"}], "kind": "Ordinary"}, "kind": "Static"}]}, "kind": "Conditional"}, "label": "Lieutenant", "reminder": false}, "kind": "WithPresentation"}"#;

fn face(ability: &str) -> FaceRec {
    let card = format!(
        r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],
            "subtypes":["Dragon"],"color_indicator":[],"mana_cost":[{{"Generic":5}}],
            "power_toughness":[5,5]}},"abilities":[{ability}]}}"#
    );
    FaceRec {
        oracle_id: "63394e24-0000-4000-8000-000000000000".into(),
        name: "Stub Dragon".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        card: parse(&card),
    }
}

/// The target filter of the first granted trigger in the face.
fn granted_target_filter(ability: &str) -> Filter {
    let card = lower::lower(&face(ability)).expect("the face lowers");
    let granted = card
        .abilities
        .iter()
        .find_map(|a| match a {
            Ability::Static(s) => s.changes.iter().find_map(|c| match c {
                Change::GrantAbility(g) => Some((**g).clone()),
                _ => None,
            }),
            _ => None,
        })
        .expect("a granted ability");
    let Ability::Triggered { body, .. } = granted else {
        panic!("the grant is a trigger: {granted:?}");
    };
    body.targets[0].filter.clone()
}

/// CR 506.2: "a creature defending player controls" is the creature type and
/// the source's defending player as the controller.
#[test]
fn a_creature_the_defending_player_controls_lowers() {
    assert_eq!(
        granted_target_filter(LIEUTENANT),
        Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::DefendingPlayerOfSource),
        ])
    );
}
