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
        meld: None,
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

/// A trigger on `event` whose body makes "defending player" lose 1 life.
fn lose_life_trigger(event: &str) -> String {
    format!(
        r#"{{"args": {{"announcement": {{"modes": null, "targets": []}}, "body": {{"instructions": [{{"args": {{"operation": {{"args": {{"amount": {{"args": 1, "kind": "Constant"}}, "players": {{"args": {{"args": {{"kind": "Source"}}, "kind": "DefendingPlayerOf"}}, "kind": "One"}}}}, "kind": "LoseLife"}}, "result": 4294967295}}, "kind": "Effect"}}]}}, "event": {event}, "intervening_if": null, "limits": {{"per_turn": null, "total": null}}}}, "kind": "Triggered"}}"#
    )
}

const SELF_ATTACKS: &str =
    r#"{"Object": {"event": "Attacks", "objects": {"args": {"kind": "Source"}, "kind": "SameObject"}}}"#;
const SELF_BLOCKED: &str = r#"{"Object": {"event": "BecomesBlocked", "objects": {"args": {"kind": "Source"}, "kind": "SameObject"}}}"#;

/// CR 506.2, 508.5: "defending player loses life" in the body of the trigger
/// of the source's own attack lowers to the source's defending player.
#[test]
fn defending_player_as_a_player_lowers_in_an_attack_trigger() {
    let card = lower::lower(&face(&lose_life_trigger(SELF_ATTACKS))).expect("the face lowers");
    let text = format!("{:?}", card.abilities);
    assert!(
        text.contains("DefendingPlayerOf(Source)"),
        "the player is the source's defending player: {text}"
    );
}

/// The start of the controller's upkeep, an event that no attacking creature is part of.
const UPKEEP: &str = r#"{"Turn": {"point": "UpkeepBegins", "players": {"args": {"kind": "AbilityController"}, "kind": "One"}}}"#;

/// CR 508.5, 509.1h: a creature that becomes blocked is an attacking creature, so its ability
/// has a defending player, the one the creature was attacking.
#[test]
fn defending_player_as_a_player_lowers_in_a_becomes_blocked_trigger() {
    let card = lower::lower(&face(&lose_life_trigger(SELF_BLOCKED))).expect("the face lowers");
    let text = format!("{:?}", card.abilities);
    assert!(
        text.contains("DefendingPlayerOf(Source)"),
        "the player is the source's defending player: {text}"
    );
}

/// CR 508.5: only an ability about an attacking creature has a defending player. The source of
/// an upkeep trigger attacks nobody, so the same words are refused by name.
#[test]
fn defending_player_as_a_player_is_refused_in_an_upkeep_trigger() {
    let err = lower::lower(&face(&lose_life_trigger(UPKEEP)))
        .expect_err("an upkeep trigger has no defending player");
    assert!(
        format!("{err:?}").contains("DefendingPlayerOf"),
        "refused by name: {err:?}"
    );
}

const ANY_ATTACKS: &str = r#"{"Object": {"event": "Attacks", "objects": {"args": {"args": {"kind": "AbilityController"}, "kind": "One"}, "kind": "ControlledBy"}}}"#;

/// The trigger of "a creature you control attacks" whose body makes the event
/// attacker's defending player lose 1 life.
fn event_attacker_trigger(event: &str) -> String {
    lose_life_trigger(event).replace(
        r#""args": {"kind": "Source"}, "kind": "DefendingPlayerOf""#,
        r#""args": {"kind": "EventSubject"}, "kind": "DefendingPlayerOf""#,
    )
}

/// CR 506.2, 508.5, 603.2: in the body of a trigger of one creature's attack
/// the event's attacker is the object whose defending player is read.
#[test]
fn the_event_attackers_defending_player_lowers_in_an_attack_trigger() {
    let card = lower::lower(&face(&event_attacker_trigger(ANY_ATTACKS))).expect("the face lowers");
    let text = format!("{:?}", card.abilities);
    assert!(
        text.contains("DefendingPlayerOf(EventSubject)"),
        "the player is the attacker's defending player: {text}"
    );
}

const ANY_BLOCKED: &str = r#"{"Object": {"event": "BecomesBlocked", "objects": {"args": {"args": {"kind": "AbilityController"}, "kind": "One"}, "kind": "ControlledBy"}}}"#;

/// CR 508.5, 509.1h, 603.2: the creature a becomes-blocked trigger is about is an attacker, the
/// source itself or another one, and its defending player is the one read.
#[test]
fn the_event_attackers_defending_player_lowers_in_a_becomes_blocked_trigger() {
    for event in [SELF_BLOCKED, ANY_BLOCKED] {
        let card = lower::lower(&face(&event_attacker_trigger(event))).expect("the face lowers");
        let text = format!("{:?}", card.abilities);
        assert!(
            text.contains("DefendingPlayerOf(EventSubject)"),
            "the player is the attacker's defending player: {text}"
        );
    }
}

/// CR 508.5: the start of a step names no attacker, so the same words are refused by name.
#[test]
fn the_event_attackers_defending_player_is_refused_in_an_upkeep_trigger() {
    let err = lower::lower(&face(&event_attacker_trigger(UPKEEP)))
        .expect_err("an upkeep trigger names no attacker");
    assert!(format!("{err:?}").contains("DefendingPlayerOf"), "{err:?}");
}

/// "You may sacrifice it. If you do, defending player loses 1 life", on `event`.
fn pay_then_lose_life(event: &str) -> String {
    let plain = lose_life_trigger(event);
    let start = plain.find("[{\"args\": {\"operation\"").expect("the body");
    let end = plain.find("]}, \"event\"").expect("the body's end");
    let pay = r#"{"args": {"operation": {"args": {"cost": {"parts": [{"Sacrifice": {"objects": {"args": {"kind": "Source"}, "kind": "One"}}}]}, "optional": true, "player": {"kind": "AbilityController"}}, "kind": "PayCost"}, "result": 0}, "kind": "Effect"}"#;
    format!(
        r#"{}[{pay}, {{"args": {{"condition": {{"args": 0, "kind": "PaymentChosen"}}, "otherwise": {{"instructions": []}}, "then": {{"instructions": {}]}}}}, "kind": "If"}}{}"#,
        &plain[..start],
        &plain[start..end],
        &plain[end..]
    )
}

/// CR 118.12, 508.5: the defending player named after a payment is held back, by name, for an
/// attacker that became blocked or was not blocked. The same words of an attack trigger lower.
#[test]
fn a_defending_player_after_a_payment_is_held_back() {
    let unblocked = SELF_BLOCKED.replace("BecomesBlocked", "AttacksAndIsNotBlocked");
    for event in [SELF_BLOCKED, &unblocked] {
        let err = lower::lower(&face(&pay_then_lose_life(event))).expect_err("held back");
        assert!(
            format!("{err:?}").contains("defending player after a payment"),
            "{err:?}"
        );
        lower::lower(&face(&lose_life_trigger(event))).expect("without a payment it lowers");
    }
    lower::lower(&face(&pay_then_lose_life(SELF_ATTACKS))).expect("an attack trigger lowers");
}
