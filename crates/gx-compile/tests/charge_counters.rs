//! Charge counters compile (SB-CHARGE; CR 122.1, 122.6, 118.3, 602.2b): a real
//! card (Oracle id 0da19cd4) lowers and compiles; its entry counters, the put
//! effect and the removal cost leg all carry the charge id the checks read
//! (`gx_view::sba_cand::counter`, the station kind, CR 722.2).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::assemble_text;
use gx_compile::routine::counter as ids;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_prog::spell::leg;

/// The release's own card body for Oracle id 0da19cd4: enters with three charge
/// counters, puts one for {B}{B},{T}, removes one as a cost.
const ENTERS_AND_PUTS: &str = r#"{"abilities":[{"args":{"active":"SourceEntering","body":{"instructions":[{"args":{"operation":{"args":{"change":{"AddCounters":{"amount":{"args":3,"kind":"Constant"},"kind":{"Named":"ChargeCounter"}}}},"kind":"ModifyEvent"},"result":4294967295},"kind":"Effect"}]},"event":{"Enter":{"objects":{"args":{"kind":"Source"},"kind":"SameObject"}}}},"kind":"Replacement"},{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"placements":[{"amount":{"args":1,"kind":"Constant"},"kind":{"Named":"ChargeCounter"},"recipients":{"args":{"args":{"kind":"Source"},"kind":"One"},"kind":"Objects"},"selection":null}]},"kind":"PutCounters"},"result":4294967295},"kind":"Effect"}]},"cost":{"parts":[{"Mana":[{"Color":"Black"},{"Color":"Black"}]},"TapSymbol"]},"limits":{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false},"origin":"Ordinary"},"kind":"Activated"},{"args":{"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":"Creature","kind":"CardType"},"kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":0}]},"body":{"instructions":[{"args":{"operation":{"args":{"placements":[{"amount":{"args":1,"kind":"Constant"},"kind":{"PowerToughness":[-1,-1]},"recipients":{"args":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"kind":"Objects"},"selection":null}]},"kind":"PutCounters"},"result":4294967295},"kind":"Effect"}]},"cost":{"parts":[{"Mana":[{"Generic":2}]},"TapSymbol",{"RemoveCounters":{"removals":[{"amount":{"Count":{"Exactly":{"args":1,"kind":"Constant"}}},"kind":{"Named":"ChargeCounter"},"player":{"kind":"AbilityController"},"recipients":{"args":{"args":{"kind":"Source"},"kind":"One"},"kind":"Objects"},"selection":null}]}}]},"limits":{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false},"origin":"Ordinary"},"kind":"Activated"}],"characteristics":{"card_types":["Artifact"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":4}],"power_toughness":null,"subtypes":[],"supertypes":[]},"schema_version":235}"#;

fn face_rec(card_json: &str) -> FaceRec {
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
        card: json::parse(card_json.as_bytes()).expect("valid json"),
    }
}

fn row() -> layout::Row {
    let card = lower::lower(&face_rec(ENTERS_AND_PUTS)).expect("charge counters lower");
    layout::compile(&card, &Subtypes::default()).expect("charge counters compile")
}

/// CR 122.1: the compiler's charge id is the one the station check reads.
#[test]
fn the_charge_id_agrees() {
    assert_eq!(ids::CHARGE, 12);
}

/// CR 122.1: a put-a-charge-counter effect writes the charge id (not page's).
#[test]
fn a_put_charge_counter_effect_writes_the_charge_id() {
    let row = row();
    let want = assemble_text(&format!("ADD_COUNTERS ctx.self, #{}, #1\nRET", ids::CHARGE))
        .expect("expected ops");
    let put = row
        .abilities
        .iter()
        .find(|a| format!("{:?}", a.ops) == format!("{want:?}"));
    assert!(
        put.is_some(),
        "no ability writes the charge id: {:?}",
        row.abilities.len()
    );
}

/// CR 118.3, 602.2b: removing a charge counter is a cost leg of the kind.
#[test]
fn a_remove_charge_counter_cost_leg_carries_the_kind() {
    let row = row();
    let leg_n = 1 | u16::from(ids::CHARGE) << 8;
    assert!(
        row.abilities
            .iter()
            .flat_map(|a| a.legs.iter())
            .any(|l| l.kind == leg::REMOVE_COUNTERS_SELF && l.n == leg_n),
        "no remove leg of the charge kind"
    );
}
