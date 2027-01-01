//! CR 702.33g: a kicker spell the parser gives as a `CostBranch` lowers to the
//! kicker cost and one spell `If Kicked then paid else unpaid`, the paid-only
//! targets as `TargetKind::KickedOnly` slots. The JSON is the release's shape.

gx_alloc::install!();

use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::cost::{CostPart, PowerTap};
use gx_ir::effect::{Effect, TargetBase, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjSet, Relation, Zone};
use gx_ir::flow::Cond;

const ARTIFACT_OR_ENCHANTMENT: &str = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":[{"args":"Artifact","kind":"CardType"},{"args":"Enchantment","kind":"CardType"}],"kind":"AnyOf"},"kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":0}"#;
const CREATURE: &str = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":"Creature","kind":"CardType"},"kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":1}"#;
const PLAYER: &str = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"kind":"Any"},"kind":"Player","players":{"kind":"All"},"slot":1}"#;
const DESTROY_0: &str = r#"{"args":{"operation":{"args":{"objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"regeneration":true},"kind":"Destroy"},"result":4294967295},"kind":"Effect"}"#;
const DAMAGE_1: &str = r#"{"args":{"operation":{"args":{"amount":{"args":{"information":"CurrentOrLastKnown","object":{"args":{"index":0,"slot":0},"kind":"Target"},"property":"ManaValue"},"kind":"ObjectProperty"},"preventable":true,"recipients":{"args":{"args":{"args":{"index":0,"slot":1},"kind":"Target"},"kind":"One"},"kind":"Objects"},"source":{"kind":"Source"}},"kind":"DealDamage"},"result":4294967294},"kind":"Effect"}"#;
const RED: &str = r#"{"parts":[{"Mana":[{"Color":"Red"}]}]}"#;
const SACRIFICE: &str = r#"{"parts":[{"Sacrifice":{"choose":{"Exactly":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":"Artifact","kind":"CardType"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}}]}"#;

fn spell(targets: &[&str], instructions: &[&str]) -> String {
    format!(
        r#"{{"args":{{"announcement":{{"modes":null,"targets":[{}]}},"body":{{"instructions":[{}]}}}},"kind":"Spell"}}"#,
        targets.join(","),
        instructions.join(",")
    )
}

fn branch(keyword: &str, cost: &str, paid: &str, unpaid: &str) -> String {
    format!(
        r#"{{"args":{{"ability":{{"args":{{"cost":{cost},"keyword":"{keyword}","paid":{paid},"unpaid":{unpaid}}},"kind":"CostBranch"}},"label":null,"reminder":true}},"kind":"WithPresentation"}}"#
    )
}

fn face(types: &str, ability: &str) -> FaceRec {
    let pt = if types == "Creature" { "[1,1]" } else { "null" };
    let card = format!(
        r#"{{"characteristics":{{"card_types":["{types}"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":2}},{{"Color":"White"}}],"power_toughness":{pt}}},"abilities":[{ability}]}}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(card.as_bytes()).expect("valid json"),
    }
}

fn lowered(types: &str, ability: &str) -> Result<gx_ir::card::Card, String> {
    lower::lower(&face(types, ability))
}

#[test]
fn extra_paid_target_lowers_as_kicked_only() {
    let a = branch(
        "Kicker",
        RED,
        &spell(&[ARTIFACT_OR_ENCHANTMENT, CREATURE], &[DESTROY_0, DAMAGE_1]),
        &spell(&[ARTIFACT_OR_ENCHANTMENT], &[DESTROY_0]),
    );
    let card = lowered("Instant", &a).expect("kicker branch lowers");
    // The cost, the spell, and the printed-kicker marker (#5218).
    assert_eq!(card.abilities.len(), 3);
    assert!(matches!(&card.abilities[0], Ability::Casting(c) if matches!(**c, Casting::Kicker(_))));
    assert_eq!(
        card.abilities[2],
        Ability::Keyword(gx_ir::keyword::Keyword::Kicker)
    );
    let Ability::Spell(b) = &card.abilities[1] else {
        panic!("expected a spell");
    };
    assert_eq!(b.targets.len(), 2);
    assert!(!matches!(b.targets[0].kind, TargetKind::KickedOnly(_)));
    assert!(matches!(
        b.targets[1].kind,
        TargetKind::KickedOnly(TargetBase::Object(_))
    ));
    let [
        Effect::If {
            cond,
            then,
            otherwise,
        },
    ] = b.effects.as_slice()
    else {
        panic!("expected one If");
    };
    assert_eq!(*cond, Cond::Kicked);
    assert_eq!((then.len(), otherwise.len()), (2, 1));
}

#[test]
fn extra_player_target_keeps_its_base() {
    let a = branch(
        "Kicker",
        RED,
        &spell(&[ARTIFACT_OR_ENCHANTMENT, PLAYER], &[DESTROY_0]),
        &spell(&[ARTIFACT_OR_ENCHANTMENT], &[DESTROY_0]),
    );
    let card = lowered("Instant", &a).expect("lowers");
    let Ability::Spell(b) = &card.abilities[1] else {
        panic!("expected a spell");
    };
    assert_eq!(
        b.targets[1].kind,
        TargetKind::KickedOnly(TargetBase::Player)
    );
}

#[test]
fn same_targets_lower_without_a_kicked_only_slot() {
    let a = branch(
        "Kicker",
        RED,
        &spell(&[ARTIFACT_OR_ENCHANTMENT], &[DESTROY_0, DESTROY_0]),
        &spell(&[ARTIFACT_OR_ENCHANTMENT], &[DESTROY_0]),
    );
    let card = lowered("Instant", &a).expect("lowers");
    let Ability::Spell(b) = &card.abilities[1] else {
        panic!("expected a spell");
    };
    assert_eq!(b.targets.len(), 1);
    assert!(
        b.targets
            .iter()
            .all(|t| !matches!(t.kind, TargetKind::KickedOnly(_)))
    );
}

/// CR 601.2b, 601.2c, 702.33g: where the kicked text names another target, the spell has the one
/// of the text it was cast with. An "up to" word among targets that are not shared is refused.
#[test]
fn different_targets_are_one_of_each_kind_of_cast() {
    let creature = CREATURE.replace("\"slot\":1", "\"slot\":0");
    let kicked = |paid: &str| {
        branch(
            "Kicker",
            RED,
            &spell(&[paid], &[DESTROY_0]),
            &spell(&[ARTIFACT_OR_ENCHANTMENT], &[DESTROY_0]),
        )
    };
    let card = lowered("Instant", &kicked(&creature)).expect("lowers");
    let Ability::Spell(b) = &card.abilities[1] else {
        panic!("expected a spell");
    };
    let [unpaid, paid] = b.targets.as_slice() else {
        panic!("one target of each kind: {:?}", b.targets);
    };
    assert!(matches!(
        unpaid.kind,
        TargetKind::UnkickedOnly(TargetBase::Object(_))
    ));
    assert!(matches!(
        paid.kind,
        TargetKind::KickedOnly(TargetBase::Object(_))
    ));
    let up_to = creature.replace("Exactly", "UpTo");
    assert_eq!(
        lowered("Instant", &kicked(&up_to)).unwrap_err(),
        "shape:kicker branch targets"
    );
}

#[test]
fn a_sacrifice_kicker_cost_lowers_to_kicker_cost() {
    let a = branch(
        "Kicker",
        SACRIFICE,
        &spell(&[ARTIFACT_OR_ENCHANTMENT], &[DESTROY_0]),
        &spell(&[ARTIFACT_OR_ENCHANTMENT], &[DESTROY_0]),
    );
    let card = lowered("Instant", &a).expect("a sacrifice kicker lowers");
    let Ability::Casting(c) = &card.abilities[0] else {
        panic!("the first ability is the kicker")
    };
    let Casting::KickerCost(cost) = &**c else {
        panic!("a sacrifice kicker is a KickerCost, not {c:?}")
    };
    assert!(matches!(
        cost.parts.as_slice(),
        [CostPart::Sacrifice { count: 1, .. }]
    ));
}

#[test]
fn a_mana_part_before_the_sacrifice_stays_in_the_cost() {
    let both = r#"{"parts":[{"Mana":[{"Generic":1}]},{"Sacrifice":{"choose":{"Exactly":{"args":2,"kind":"Constant"}},"objects":{"args":{"filter":{"args":"Artifact","kind":"CardType"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}}]}"#;
    let s = spell(&[ARTIFACT_OR_ENCHANTMENT], &[DESTROY_0]);
    let card = lowered("Instant", &branch("Kicker", both, &s, &s)).expect("lowers");
    let Ability::Casting(c) = &card.abilities[0] else {
        panic!("the first ability is the kicker")
    };
    let Casting::KickerCost(cost) = &**c else {
        panic!("not a KickerCost: {c:?}")
    };
    assert!(matches!(
        cost.parts.as_slice(),
        [CostPart::Mana(_), CostPart::Sacrifice { count: 2, .. }]
    ));
}

#[test]
fn a_kicker_cost_keeps_its_part_whatever_it_is() {
    let discard = r#"{"parts":[{"Discard":{"count":{"args":1,"kind":"Constant"},"filter":{"kind":"Any"},"random":false}}]}"#;
    let s = spell(&[ARTIFACT_OR_ENCHANTMENT], &[DESTROY_0]);
    // CR 118.3, 601.2h: what a cast can't pay is the compiler's to say.
    let card = lowered("Instant", &branch("Kicker", discard, &s, &s)).expect("lowers");
    let Ability::Casting(c) = &card.abilities[0] else {
        panic!("the first ability is the kicker")
    };
    assert!(matches!(&**c, Casting::KickerCost(c)
        if matches!(c.parts.as_slice(), [CostPart::Discard { count: 1, .. }])));
}

#[test]
fn permanent_refuses() {
    let a = branch(
        "Kicker",
        RED,
        &spell(&[ARTIFACT_OR_ENCHANTMENT], &[DESTROY_0]),
        &spell(&[ARTIFACT_OR_ENCHANTMENT], &[DESTROY_0]),
    );
    assert_eq!(
        lowered("Creature", &a).unwrap_err(),
        "shape:kicker branch on a permanent"
    );
}

#[test]
fn multikicker_refuses() {
    let a = branch("Multikicker", RED, &spell(&[], &[]), &spell(&[], &[]));
    assert_eq!(
        lowered("Instant", &a).unwrap_err(),
        "shape:kicker branch multikicker"
    );
}

#[test]
fn another_kicker_refuses() {
    let mech = r#"{"args":{"ability":{"args":{"amount":null,"cost":{"parts":[{"Mana":[{"Color":"Red"}]}]},"filter":null,"mechanic":"Kicker"},"kind":"Mechanic"},"label":null,"reminder":true},"kind":"WithPresentation"}"#;
    let a = branch(
        "Kicker",
        RED,
        &spell(&[ARTIFACT_OR_ENCHANTMENT], &[DESTROY_0]),
        &spell(&[ARTIFACT_OR_ENCHANTMENT], &[DESTROY_0]),
    );
    let both = format!("{mech},{a}");
    assert_eq!(
        lowered("Instant", &both).unwrap_err(),
        "shape:kicker branch with another kicker"
    );
}

#[test]
fn an_unread_branch_field_refuses() {
    let a = branch(
        "Kicker",
        RED,
        &spell(&[ARTIFACT_OR_ENCHANTMENT], &[DESTROY_0]),
        &spell(&[ARTIFACT_OR_ENCHANTMENT], &[DESTROY_0]),
    )
    .replace(r#""keyword":"Kicker""#, r#""keyword":"Kicker","extra":1"#);
    assert_eq!(
        lowered("Instant", &a).unwrap_err(),
        "shape:kicker branch fields"
    );
}

#[test]
fn another_keyword_keeps_todays_refusal() {
    let a = branch("Emerge", RED, &spell(&[], &[]), &spell(&[], &[]));
    assert_eq!(
        lowered("Instant", &a).unwrap_err(),
        "shape:conditional cast cost"
    );
}

#[test]
fn kicked_any_number_replaces_required_unkicked_target() {
    let one = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":"Creature","kind":"CardType"},"kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":0}"#;
    let any = r#"{"chooser":null,"constraints":[],"count":"AnyNumber","distribute":null,"filter":{"args":"Creature","kind":"CardType"},"kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":0}"#;
    let d_any = r#"{"args":{"operation":{"args":{"objects":{"args":0,"kind":"Targets"},"regeneration":true},"kind":"Destroy"},"result":4294967295},"kind":"Effect"}"#;
    let card = lowered(
        "Instant",
        &branch(
            "Kicker",
            RED,
            &spell(&[any], &[d_any]),
            &spell(&[one], &[DESTROY_0]),
        ),
    )
    .expect("lowers");
    let Ability::Spell(b) = &card.abilities[1] else {
        panic!("expected a spell")
    };
    let base = TargetBase::Object(gx_ir::filter::Zone::Battlefield);
    assert_eq!(b.targets.len(), 8);
    assert_eq!(b.targets[0].kind, TargetKind::UnkickedOnly(base));
    assert!(
        b.targets[1..]
            .iter()
            .enumerate()
            .all(|(k, t)| t.kind == TargetKind::UpTo(base, k as u8))
    );
}

#[test]
fn an_optional_additional_cost_is_read_as_the_kickers_and_is_no_kicker() {
    let s = spell(&[ARTIFACT_OR_ENCHANTMENT], &[DESTROY_0]);
    let more = spell(&[ARTIFACT_OR_ENCHANTMENT, CREATURE], &[DESTROY_0, DAMAGE_1]);
    let teamwork = r#"{"parts":[{"Teamwork":3}]}"#;
    for (keyword, cost) in [
        ("AdditionalCost", SACRIFICE),
        ("AdditionalCost", RED),
        ("Teamwork", teamwork),
    ] {
        let card = lowered("Instant", &branch(keyword, cost, &more, &s)).expect("lowers");
        // CR 702.33d: the cost and the spell, and no printed kicker.
        let [Ability::Casting(c), Ability::Spell(b)] = card.abilities.as_slice() else {
            panic!("{keyword}: {:?}", card.abilities);
        };
        assert!(matches!(&**c, Casting::Kicker(_) | Casting::KickerCost(_)));
        assert!(matches!(
            &b.effects[..],
            [Effect::If {
                cond: Cond::Kicked,
                ..
            }]
        ));
        // CR 702.194c: the target of the paid text is chosen only when it was paid.
        assert!(matches!(b.targets[1].kind, TargetKind::KickedOnly(_)));
    }
}

#[test]
fn teamwork_taps_creatures_you_control_of_that_total_power() {
    let s = spell(&[ARTIFACT_OR_ENCHANTMENT], &[DESTROY_0]);
    let card = lowered(
        "Sorcery",
        &branch("Teamwork", r#"{"parts":[{"Teamwork":4}]}"#, &s, &s),
    )
    .expect("lowers");
    let Ability::Casting(c) = &card.abilities[0] else {
        panic!("the first ability is the cost")
    };
    let Casting::KickerCost(cost) = &**c else {
        panic!("{c:?}")
    };
    let creatures = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    ]);
    let [
        CostPart::TapPower {
            power: 4,
            set,
            of: PowerTap::Neither,
        },
    ] = &cost.parts[..]
    else {
        panic!("{cost:?}")
    };
    assert_eq!(
        *set,
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: creatures
        }
    );
}

#[test]
fn mana_that_artifacts_and_creatures_help_to_pay_keeps_its_symbols_apart() {
    let s = spell(&[ARTIFACT_OR_ENCHANTMENT], &[DESTROY_0]);
    let cost = r#"{"parts":[{"Waterbend":[{"Generic":4}]}]}"#;
    let card = lowered("Instant", &branch("AdditionalCost", cost, &s, &s)).expect("lowers");
    let Ability::Casting(c) = &card.abilities[0] else {
        panic!("the first ability is the cost")
    };
    let Casting::KickerCost(cost) = &**c else {
        panic!("{c:?}")
    };
    // CR 701.67a, 701.67b: only this mana, by an untapped artifact or creature its payer controls.
    let [CostPart::Helped { mana, by }] = &cost.parts[..] else {
        panic!("{cost:?}")
    };
    assert_eq!((mana.generic, mana.x), (4, 0));
    let either = Filter::AnyOf(vec![
        Filter::Type(CardType::Artifact),
        Filter::Type(CardType::Creature),
    ]);
    assert_eq!(
        *by,
        Filter::AllOf(vec![either, Filter::Controller(Relation::You)])
    );
}
