//! "When this enters during the declare attackers step, you may reselect which
//! player or permanent target attacking creature is attacking" (CR 508.7,
//! 603.4, 500.1), through `lower::judge` (the census path). The shape is the
//! release's own JSON for Oracle id eaffdf95: a `Filtered` enters event whose
//! window leads the body as an intervening `DuringStep` tested on the event,
//! and a `ChangeCombat::Reselect` of the one target. A window other than the
//! declare attackers step and every other combat change keep their refusals.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};
use gx_ir::ability::{Ability, Step};
use gx_ir::effect::Effect;
use gx_ir::filter::ObjRef;
use gx_ir::flow::Cond;

const TARGET: &str = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":[{"args":"Creature","kind":"CardType"},{"kind":"Attacking"}],"kind":"AllOf"},"kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":0}"#;

const ONE_TARGET: &str = r#"{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"}"#;

fn reselect(optional: bool, players_only: bool) -> String {
    format!(
        r#"{{"Reselect":{{"objects":{ONE_TARGET},"optional":{optional},"players_only":{players_only}}}}}"#
    )
}

/// The trigger: window `w`, the combat change `change`.
fn card(w: &str, change: &str) -> String {
    format!(
        r#"{{"abilities":[{{"args":{{"ability":{{"args":{{"announcement":{{"modes":null,"targets":[{TARGET}]}},"body":{{"instructions":[{{"args":{{"body":{{"instructions":[{{"args":{{"operation":{{"args":{{"change":{change}}},"kind":"ChangeCombat"}},"result":4294967295}},"kind":"Effect"}}]}},"decider":{{"kind":"AbilityController"}}}},"kind":"Optional"}}]}},"event":{{"Filtered":{{"condition":{{"args":"{w}","kind":"Window"}},"event":{{"ZoneChange":{{"from":null,"objects":{{"args":{{"kind":"Source"}},"kind":"SameObject"}},"to":"Battlefield"}}}}}}}},"intervening_if":null,"limits":{{"per_turn":null,"total":null}}}},"kind":"Triggered"}},"label":null,"reminder":true}},"kind":"WithPresentation"}}],"characteristics":{{"card_types":["Artifact"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{{"Generic":2}},{{"Color":"Blue"}}],"power_toughness":null,"subtypes":[],"supertypes":[]}}}}"#
    )
}

fn face_rec(card: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub Signpost".into(),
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
        println!("reselect_trigger: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(card)))
}

/// CR 603.4, 508.7: the window leads the body as a condition of the event,
/// then the reselect of target 0 under the may.
#[test]
fn the_window_leads_and_the_reselect_follows() {
    let Some(r) = judge(&card("DeclareAttackers", &reselect(false, false))) else {
        return;
    };
    let l = r.expect("the trigger lowers through the census");
    let Ability::Triggered { body, .. } = &l.card.abilities[0] else {
        panic!("not a triggered ability: {:?}", l.card.abilities[0]);
    };
    assert_eq!(
        body.effects.first(),
        Some(&Effect::Intervening(Cond::OnEvent(Box::new(
            Cond::DuringStep(Step::DeclareAttackers)
        )))),
        "{:?}",
        body.effects
    );
    assert_eq!(
        body.effects.get(1),
        Some(&Effect::May(vec![Effect::ReselectAttack(
            ObjRef::Target(0),
            false
        )])),
        "{:?}",
        body.effects
    );
}

/// A window no reader has a case for keeps its refusal (CR 500.1).
#[test]
fn another_window_refuses() {
    let Some(r) = judge(&card("CleanupStep", &reselect(false, false))) else {
        return;
    };
    assert!(r.is_err(), "lowered: {:?}", r.map(|l| l.card.abilities));
}

/// Every other combat change refuses.
#[test]
fn another_combat_change_refuses() {
    let other = r#"{"AssignAttack":{"objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"to":{"kind":"AbilityController"}}}"#;
    let Some(r) = judge(&card("DeclareAttackers", other)) else {
        return;
    };
    let e = r.expect_err("refused");
    assert!(e.iter().any(|m| m == "shape:change combat"), "{e:?}");
}

/// A reselect limited to players is not the lowered one: refused by name, never dropped; an
/// optional reselect lowers with its flag preserved (CR 506.4c, 508.7).
#[test]
fn a_reselect_with_other_flags_refuses() {
    for (o, p) in [(false, true), (true, true)] {
        let Some(r) = judge(&card("DeclareAttackers", &reselect(o, p))) else {
            return;
        };
        let e = r.expect_err("refused");
        assert!(e.iter().any(|m| m.contains("change combat")), "{e:?}");
    }
    let Some(r) = judge(&card("DeclareAttackers", &reselect(true, false))) else {
        return;
    };
    let card = r.expect("optional reselect lowers").card;
    let Ability::Triggered { body, .. } = &card.abilities[0] else {
        panic!("expected trigger");
    };
    assert_eq!(
        body.effects.get(1),
        Some(&Effect::May(vec![Effect::ReselectAttack(
            ObjRef::Target(0),
            true,
        )]))
    );
}
