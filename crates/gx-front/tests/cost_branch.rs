//! CR 702.96, 702.148: `Ability::CostBranch` lowering for Overload and Cleave
//! into `Casting::Overload` / `Casting::Cleave` and `If AltCostPaid then paid
//! else unpaid`, gating branch-only targets and shifting paid target slots.

gx_alloc::install!();

use gx_front::json;
use gx_front::lower;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, FaceRec, Release};
use gx_ir::ability::Ability;
use gx_ir::casting::{AltCost, Casting};
use gx_ir::effect::{Body as SpellBody, Effect, Mana, TargetBase, TargetKind};
use gx_ir::filter::{ObjRef, ObjSet, Zone};
use gx_ir::flow::Cond;

const OVERLOAD_IDS: &[&str] = &[
    "61869f52-51a8-4126-af06-5f5c3d80c28c",
    "02d998a6-0afd-4be1-a209-05618fcc43ea",
    "45a60f56-35e4-46e5-838f-8b4407a67cd6",
    "2c46bc05-1133-4eaf-8865-eb8a1d880bd9",
];
const CLEAVE_DIFF_IDS: &[&str] = &[
    "83094dd2-b8e9-4753-a8a0-657b446def60",
    "8651da8e-9b2c-4530-a521-aea490ad88d4",
];
const CLEAVE_NO_TGT_ID: &str = "d41987b0-2ea0-4cc7-8608-70c486db76eb";
const ENTWINE_MANA_ID: &str = "98c44298-7b6a-4f98-bcb7-1a63a4c29f87";
const ENTWINE_SAC_ID: &str = "43cee9b6-9853-4337-869a-45540c9db10f";
const MADNESS_BRANCH_IDS: &[&str] = &[
    "a1fc4269-f3e4-4a59-849d-aa1727eef23a",
    "b8647f54-f50b-4bc6-bd44-fda25ef189fa",
];
const BF: TargetBase = TargetBase::Object(Zone::Battlefield);
const TWO_RED: &str = r#"{"parts":[{"Mana":[{"Generic":2},{"Color":"Red"}]}]}"#;
const ONE_WHITE: &str = r#"{"parts":[{"Mana":[{"Generic":1},{"Color":"White"}]}]}"#;
const DESTROY_ALL: &str = r#"{"args":{"operation":{"args":{"objects":{"args":{"filter":{"args":"Creature","kind":"CardType"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"},"regeneration":true},"kind":"Destroy"},"result":4294967295},"kind":"Effect"}"#;

fn tgt(slot: usize, attacking: bool) -> String {
    let filter = if attacking {
        r#"{"args":[{"args":"Creature","kind":"CardType"},{"kind":"Attacking"}],"kind":"AllOf"}"#
    } else {
        r#"{"args":"Creature","kind":"CardType"}"#
    };
    format!(
        r#"{{"chooser":null,"constraints":[],"count":{{"Exactly":{{"args":1,"kind":"Constant"}}}},"distribute":null,"filter":{filter},"kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}},"players":null,"slot":{slot}}}"#
    )
}

fn destroy(slot: usize) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"objects":{{"args":{{"args":{{"index":0,"slot":{slot}}},"kind":"Target"}},"kind":"One"}},"regeneration":true}},"kind":"Destroy"}},"result":4294967295}},"kind":"Effect"}}"#
    )
}

fn spell(targets: &[String], instructions: &[&str]) -> String {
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

fn lowered(types: &str, ability: &str) -> Result<gx_ir::card::Card, String> {
    let pt = if types == "Creature" { "[1,1]" } else { "null" };
    let card = format!(
        r#"{{"characteristics":{{"card_types":["{types}"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Color":"Red"}}],"power_toughness":{pt}}},"abilities":[{ability}]}}"#
    );
    lower::lower(&FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000003942".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(card.as_bytes()).expect("valid json"),
    })
}

fn spell_of(card: &gx_ir::card::Card) -> &SpellBody {
    card.abilities
        .iter()
        .find_map(|a| match a {
            Ability::Spell(b) => Some(b),
            _ => None,
        })
        .expect("expected Spell ability")
}

#[test]
fn overload_unpaid_target_lowers_as_unpaid_alt_only() {
    let d0 = destroy(0);
    let a = branch(
        "Overload",
        TWO_RED,
        &spell(&[], &[DESTROY_ALL]),
        &spell(&[tgt(0, false)], &[&d0]),
    );
    let card = lowered("Instant", &a).expect("overload branch lowers");
    assert_eq!(
        card.abilities[0],
        Ability::Casting(Box::new(Casting::Overload(vec![(Some(Mana::R), 1), (None, 2)])))
    );
    let b = spell_of(&card);
    assert_eq!(b.targets.len(), 1);
    assert_eq!(b.targets[0].kind, TargetKind::UnpaidAltOnly(BF));
    let [Effect::If { cond, then, otherwise }] = b.effects.as_slice() else {
        panic!("expected one If");
    };
    assert_eq!(*cond, Cond::AltCostPaid(AltCost::Overload));
    assert_eq!((then.len(), otherwise.len()), (1, 1));
    assert_eq!(otherwise[0], Effect::Destroy(ObjSet::One(ObjRef::Target(0))));
}

#[test]
fn cleave_divergent_targets_gate_and_shift_paid_slot() {
    let d0 = destroy(0);
    let a = branch(
        "Cleave",
        ONE_WHITE,
        &spell(&[tgt(0, false)], &[&d0]),
        &spell(&[tgt(0, true)], &[&d0]),
    );
    let card = lowered("Instant", &a).expect("cleave branch lowers");
    assert_eq!(
        card.abilities[0],
        Ability::Casting(Box::new(Casting::Cleave(vec![(Some(Mana::W), 1), (None, 1)])))
    );
    let b = spell_of(&card);
    assert_eq!(
        b.targets.iter().map(|t| t.kind).collect::<Vec<_>>(),
        vec![TargetKind::UnpaidAltOnly(BF), TargetKind::PaidAltOnly(BF)]
    );
    let [Effect::If { cond, then, otherwise }] = b.effects.as_slice() else {
        panic!("expected one If");
    };
    assert_eq!(*cond, Cond::AltCostPaid(AltCost::Cleave));
    assert_eq!(then[0], Effect::Destroy(ObjSet::One(ObjRef::Target(1))));
    assert_eq!(otherwise[0], Effect::Destroy(ObjSet::One(ObjRef::Target(0))));
}

#[test]
fn cleave_shared_prefix_and_equal_targets_keep_plain_slots() {
    let (d0, d1) = (destroy(0), destroy(1));
    let same = branch(
        "Cleave",
        ONE_WHITE,
        &spell(&[tgt(0, false)], &[&d0]),
        &spell(&[tgt(0, false)], &[&d0]),
    );
    let card = lowered("Sorcery", &same).expect("same-target cleave lowers");
    let b = spell_of(&card);
    assert_eq!(b.targets.len(), 1);
    assert_eq!(b.targets[0].kind, TargetKind::Object(Zone::Battlefield));

    let prefix = branch(
        "Cleave",
        ONE_WHITE,
        &spell(&[tgt(0, false), tgt(1, false)], &[&d0, &d1]),
        &spell(&[tgt(0, false), tgt(1, true)], &[&d0, &d1]),
    );
    let card = lowered("Sorcery", &prefix).expect("shared-prefix cleave lowers");
    let b = spell_of(&card);
    assert_eq!(
        b.targets.iter().map(|t| t.kind).collect::<Vec<_>>(),
        vec![
            TargetKind::Object(Zone::Battlefield),
            TargetKind::UnpaidAltOnly(BF),
            TargetKind::PaidAltOnly(BF),
        ]
    );
    let [Effect::If { then, otherwise, .. }] = b.effects.as_slice() else {
        panic!("expected one If");
    };
    assert_eq!(
        then.as_slice(),
        &[
            Effect::Destroy(ObjSet::One(ObjRef::Target(0))),
            Effect::Destroy(ObjSet::One(ObjRef::Target(2))),
        ]
    );
    assert_eq!(
        otherwise.as_slice(),
        &[
            Effect::Destroy(ObjSet::One(ObjRef::Target(0))),
            Effect::Destroy(ObjSet::One(ObjRef::Target(1))),
        ]
    );
}

#[test]
fn cleave_and_overload_refusals() {
    let d0 = destroy(0);
    let ov = branch(
        "Overload",
        TWO_RED,
        &spell(&[], &[DESTROY_ALL]),
        &spell(&[tgt(0, false)], &[&d0]),
    );
    assert_eq!(lowered("Creature", &ov).unwrap_err(), "shape:cost branch on a permanent");
    let extra = ov.replace(r#""keyword":"Overload""#, r#""keyword":"Overload","extra":1"#);
    assert_eq!(lowered("Instant", &extra).unwrap_err(), "shape:cost branch fields");

    let non_mana = r#"{"parts":[{"Discard":{"count":{"args":1,"kind":"Constant"},"filter":{"kind":"Any"},"random":false}}]}"#;
    let bad_cost = branch("Cleave", non_mana, &spell(&[], &[]), &spell(&[], &[]));
    assert_eq!(lowered("Instant", &bad_cost).unwrap_err(), "shape:cleave cost");

    let u5: Vec<String> = (0..5).map(|i| tgt(i, true)).collect();
    let p4: Vec<String> = (0..4).map(|i| tgt(i, false)).collect();
    let too_many = branch("Cleave", ONE_WHITE, &spell(&p4, &[]), &spell(&u5, &[]));
    assert_eq!(lowered("Instant", &too_many).unwrap_err(), "shape:cost branch targets");

    let other = branch("Emerge", TWO_RED, &spell(&[], &[]), &spell(&[], &[]));
    assert_eq!(lowered("Instant", &other).unwrap_err(), "shape:conditional cast cost");
}

#[test]
fn real_overload_and_cleave_faces_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("cost_branch: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");

    for oid in OVERLOAD_IDS {
        let low = ix.lower_one(oid).expect("lower_one").unwrap_or_else(|| panic!("{oid} refused"));
        assert!(low.card.abilities.iter().any(|a| matches!(a, Ability::Casting(c) if matches!(**c, Casting::Overload(_)))));
        let b = spell_of(&low.card);
        assert_eq!(b.targets.len(), 1);
        assert!(matches!(b.targets[0].kind, TargetKind::UnpaidAltOnly(_)));
    }
    for oid in CLEAVE_DIFF_IDS {
        let low = ix.lower_one(oid).expect("lower_one").unwrap_or_else(|| panic!("{oid} refused"));
        assert!(low.card.abilities.iter().any(|a| matches!(a, Ability::Casting(c) if matches!(**c, Casting::Cleave(_)))));
        let b = spell_of(&low.card);
        assert_eq!(b.targets.len(), 2);
        assert!(matches!(b.targets[0].kind, TargetKind::UnpaidAltOnly(_)));
        assert!(matches!(b.targets[1].kind, TargetKind::PaidAltOnly(_)));
    }
    let low = ix.lower_one(CLEAVE_NO_TGT_ID).expect("lower_one").expect("no-target cleave lowers");
    assert!(low.card.abilities.iter().any(|a| matches!(a, Ability::Casting(c) if matches!(**c, Casting::Cleave(_)))));
    assert!(spell_of(&low.card).targets.is_empty());
}

#[test]
fn real_entwine_faces_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("cost_branch: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");

    for oid in [ENTWINE_MANA_ID, ENTWINE_SAC_ID] {
        let low = ix.lower_one(oid).expect("lower_one").unwrap_or_else(|| panic!("{oid} refused"));
        assert!(low.card.abilities.iter().any(|a| matches!(a, Ability::Casting(c) if matches!(**c, Casting::Entwine(_)))));
        assert!(matches!(spell_of(&low.card).effects.as_slice(), [Effect::Modal(_)]));
    }
}

#[test]
fn entwine_refusals() {
    let opt = |slot: usize| {
        format!(
            r#"{{"announcement":{{"modes":null,"targets":[{}]}},"body":{{"instructions":[{}]}},"requires":null,"weight":1}}"#,
            tgt(slot, false),
            destroy(slot)
        )
    };
    let modal = |min: usize, max: usize, o1: &str| {
        format!(
            r#"{{"args":{{"announcement":{{"modes":{{"budget":null,"count":{{"maximum":{{"args":{max},"kind":"Constant"}},"minimum":{{"args":{min},"kind":"Constant"}}}},"mechanism":{{"Announced":{{"chooser":"Controller","method":"PlayerChoice"}}}},"options":[{},{o1}],"rules":{{"acceptance":"Required","availability":"Any","repetition":"OnceEach","surcharge":null,"targets":"MayShare"}}}},"targets":[]}},"body":{{"instructions":[]}}}},"kind":"Spell"}}"#,
            opt(0)
        )
    };
    let o1 = opt(0);
    let ok_branch = branch("Entwine", TWO_RED, &modal(2, 2, &o1), &modal(1, 1, &o1));
    assert!(lowered("Instant", &ok_branch).is_ok());
    assert_eq!(
        lowered("Creature", &ok_branch).unwrap_err(),
        "shape:entwine branch on a permanent"
    );
    let not_all = branch("Entwine", TWO_RED, &modal(1, 1, &o1), &modal(1, 1, &o1));
    assert_eq!(lowered("Instant", &not_all).unwrap_err(), "shape:entwine modes");
    let non_modal = branch("Entwine", TWO_RED, &spell(&[], &[]), &spell(&[], &[]));
    assert_eq!(lowered("Instant", &non_modal).unwrap_err(), "shape:entwine modes");
    let bad_cost = r#"{"parts":[{"Discard":{"count":{"args":1,"kind":"Constant"},"filter":{"kind":"Any"},"random":false}}]}"#;
    let bad = branch("Entwine", bad_cost, &modal(2, 2, &o1), &modal(1, 1, &o1));
    assert_eq!(lowered("Instant", &bad).unwrap_err(), "shape:entwine cost");
}

#[test]
fn real_madness_branch_faces_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("cost_branch: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");

    for oid in MADNESS_BRANCH_IDS {
        let low = ix
            .lower_one(oid)
            .expect("lower_one")
            .unwrap_or_else(|| panic!("{oid} refused"));
        assert!(low.card.abilities.iter().any(|a| matches!(
            a,
            Ability::Keyword(gx_ir::keyword::Keyword::Madness(m)) if m.x == 1
        )));
        let b = spell_of(&low.card);
        assert!(matches!(
            b.effects.as_slice(),
            [Effect::If {
                cond: Cond::AltCostPaid(AltCost::Madness),
                ..
            }]
        ));
    }
}

#[test]
fn madness_branch_lowers_and_refuses() {
    let d0 = destroy(0);
    let x_black = r#"{"parts":[{"Mana":["X",{"Color":"Black"},{"Color":"Black"}]}]}"#;
    let ok = branch(
        "Madness",
        x_black,
        &spell(&[tgt(0, false)], &[&d0]),
        &spell(&[tgt(0, false)], &[&d0]),
    );
    let card = lowered("Sorcery", &ok).expect("madness branch lowers");
    assert!(matches!(
        &card.abilities[0],
        Ability::Keyword(gx_ir::keyword::Keyword::Madness(m)) if m.x == 1 && m.pips[2] == 2
    ));
    let b = spell_of(&card);
    assert_eq!(b.targets.len(), 1);
    assert!(matches!(
        b.effects.as_slice(),
        [Effect::If {
            cond: Cond::AltCostPaid(AltCost::Madness),
            ..
        }]
    ));

    assert_eq!(
        lowered("Creature", &ok).unwrap_err(),
        "shape:madness branch on a permanent"
    );
    let diff = branch(
        "Madness",
        x_black,
        &spell(&[tgt(0, false)], &[&d0]),
        &spell(&[tgt(0, true)], &[&d0]),
    );
    assert_eq!(lowered("Sorcery", &diff).unwrap_err(), "shape:madness branch targets");
    let non_mana = r#"{"parts":[{"Discard":{"count":{"args":1,"kind":"Constant"},"filter":{"kind":"Any"},"random":false}}]}"#;
    let bad_cost = branch("Madness", non_mana, &spell(&[], &[]), &spell(&[], &[]));
    assert_eq!(lowered("Sorcery", &bad_cost).unwrap_err(), "shape:madness cost");
}
