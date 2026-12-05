//! The "an opponent was dealt N or more damage this turn" condition (M1P-5c;
//! CR 120.3a damage dealt to a player, CR 500.4 "this turn" ends with the
//! turn, CR 102.2 "an opponent"): an `ExistsPlayer` over the controller's
//! opponents whose condition compares the bound player's total damage taken
//! this turn lowers to `Cond::OpponentHistory`, through `lower::judge` (the
//! census path). The card is the release's own JSON for Oracle id 690c7f8e;
//! every other measure, window, event shape or comparison refuses by shape.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};
use gx_ir::ability::Ability;
use gx_ir::arith::History;
use gx_ir::effect::Effect;
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// The release's card body for Oracle id 690c7f8e, as the release prints it.
const CARD: &str = r#"{"abilities":[{"args":{"ability":{"args":{"amount":{"args":4,"kind":"Constant"},"cost":null,"filter":null,"mechanic":"Hideaway"},"kind":"Mechanic"},"label":null,"reminder":true},"kind":"WithPresentation"},{"args":{"active":"SourceEntering","body":{"instructions":[{"args":{"operation":{"args":{"change":{"SetTapped":true}},"kind":"ModifyEvent"},"result":4294967295},"kind":"Effect"}]},"event":{"Enter":{"objects":{"args":{"kind":"Source"},"kind":"SameObject"}}}},"kind":"Replacement"},{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"mana":{"Amount":{"amount":{"args":1,"kind":"Constant"},"color":"Red"}},"players":{"args":{"kind":"AbilityController"},"kind":"One"},"restriction":null},"kind":"AddMana"},"result":4294967295},"kind":"Effect"}]},"cost":{"parts":["TapSymbol"]},"limits":{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false},"origin":"Ordinary"},"kind":"Activated"},{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"condition":{"args":{"binding":0,"condition":{"args":{"left":{"args":{"event":{"Damage":{"grouping":"SourceRecipient","kind":"Any","recipients":{"Players":{"args":{"args":0,"kind":"Bound"},"kind":"One"}},"source_kind":"Any","sources":{"kind":"Any"},"subject":"Recipient"}},"measure":"TotalAmount","window":"ThisTurn"},"kind":"EventHistory"},"test":{"args":{"comparison":"GreaterOrEqual","value":{"args":7,"kind":"Constant"}},"kind":"Compare"}},"kind":"Compare"},"players":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}},"kind":"ExistsPlayer"},"otherwise":{"instructions":[]},"then":{"instructions":[{"args":{"body":{"instructions":[{"args":{"operation":{"args":{"action":"Either","actor":{"args":{"kind":"AbilityController"},"kind":"One"},"cards":{"args":{"args":{"index":0,"objects":{"args":{"filter":{"args":{"kind":"Source"},"kind":"ExiledWith"},"kind":"Card","scope":{"Shared":"Exile"}},"kind":"Zone"}},"kind":"Query"},"kind":"One"},"cost":"Free","count":{"Exactly":{"args":1,"kind":"Constant"}},"into_exile":false},"kind":"PlayCards"},"result":4294967295},"kind":"Effect"}]},"decider":{"kind":"AbilityController"}},"kind":"Optional"}]}},"kind":"If"}]},"cost":{"parts":[{"Mana":[{"Color":"Red"}]},"TapSymbol"]},"limits":{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false},"origin":"Ordinary"},"kind":"Activated"}],"characteristics":{"card_types":["Land"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":null,"power_toughness":null,"subtypes":[],"supertypes":[]},"schema_version":235}"#;

fn face_rec(card: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub History Land".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        card: json::parse(card.as_bytes()).expect("sample JSON parses"),
    }
}

/// The census verdict of the face, or `None` with no release.
fn judge(card: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("turn_history: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(card)))
}

/// The `If` condition of the land's last ability.
fn condition(l: &lower::Lowered) -> Cond {
    let a = l.card.abilities.last().expect("an ability");
    let Ability::Activated { body, .. } = a else {
        panic!("not activated: {a:?}");
    };
    match body.effects.as_slice() {
        [Effect::If { cond, .. }] => cond.clone(),
        _ => panic!("no if: {a:?}"),
    }
}

/// CR 120.3a, 500.4, 102.2: the release's existential over the opponents of
/// the damage total lowers to the opponent-history condition.
#[test]
fn the_release_condition_lowers() {
    let Some(r) = judge(CARD) else {
        return;
    };
    let l = r.expect("the face lowers through the census");
    assert_eq!(
        condition(&l),
        Cond::OpponentHistory(History::DamageTaken, Cmp::Ge, Num::Fixed(7))
    );
}

/// Every other window, measure, grouping, kind, source, recipient binding or
/// comparison keeps a refusal (never a guess).
#[test]
fn every_other_shape_refuses() {
    let cases = [
        (r#""window":"ThisTurn""#, r#""window":"ThisCombat""#),
        (r#""measure":"TotalAmount""#, r#""measure":"Occurrences""#),
        (
            r#""grouping":"SourceRecipient""#,
            r#""grouping":"Recipient""#,
        ),
        (
            r#""kind":"Any","recipients""#,
            r#""kind":"Combat","recipients""#,
        ),
        (r#""source_kind":"Any""#, r#""source_kind":"Permanent""#),
        (r#""args":0,"kind":"Bound""#, r#""args":1,"kind":"Bound""#),
        (
            r#""value":{"args":7,"kind":"Constant"}"#,
            r#""value":{"kind":"AnnouncedX"}"#,
        ),
    ];
    for (from, to) in cases {
        assert!(CARD.contains(from), "{from}");
        let Some(r) = judge(&CARD.replacen(from, to, 1)) else {
            return;
        };
        assert!(r.is_err(), "{to} must refuse");
    }
}

/// The census verdict of the release's own face for Oracle id prefix `id`.
fn real(id: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let dir = ogram::default_dir()?;
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let mut got = None;
    rel.faces(|f, _| {
        if f.oracle_id.starts_with(id) && got.is_none() {
            got = Some(lower::judge(&schema, f));
        }
    })
    .expect("faces");
    got
}

/// The release's own face for Oracle id 690c7f8e lowers through the census
/// (the embedded body above is its copy).
#[test]
fn the_real_face_lowers() {
    if let Some(r) = real("690c7f8e") {
        r.expect("the real face lowers");
    }
}
