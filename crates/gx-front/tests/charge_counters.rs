//! Charge counters on real cards (SB-CHARGE; CR 122.1, 122.6, 722.2): the
//! release's `Named("ChargeCounter")` lowers to `Counter::Charge` in an entry
//! replacement (`ModifyEvent AddCounters`) and in a `PutCounters` effect,
//! through `lower::judge` (the census path). Cards are the release's own JSON
//! for Oracle ids 0a79237e (enters with counters by times kicked) and 0da19cd4
//! (enters with three, puts one by an activated ability).

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

fn face_rec(card: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub".into(),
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
        println!("charge_counters: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(card)))
}

/// 0a79237e: enters with a charge counter per kick, taps for mana by count.
const KICKED: &str = r#"{"abilities":[{"args":{"ability":{"args":{"amount":null,"cost":{"parts":[{"Mana":[{"Generic":2}]}]},"filter":null,"mechanic":"Multikicker"},"kind":"Mechanic"},"label":null,"reminder":true},"kind":"WithPresentation"},{"args":{"active":"SourceEntering","body":{"instructions":[{"args":{"operation":{"args":{"change":{"AddCounters":{"amount":{"args":{"kind":"Source"},"kind":"TimesKicked"},"kind":{"Named":"ChargeCounter"}}}},"kind":"ModifyEvent"},"result":4294967295},"kind":"Effect"}]},"event":{"Enter":{"objects":{"args":{"kind":"Source"},"kind":"SameObject"}}}},"kind":"Replacement"},{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"mana":{"Repeat":{"amount":{"args":{"information":"CurrentOrLastKnown","kind":{"Named":"ChargeCounter"},"recipients":{"args":{"args":{"kind":"Source"},"kind":"One"},"kind":"Objects"}},"kind":"CountCounters"},"choice":"Once","production":{"Amount":{"amount":{"args":1,"kind":"Constant"},"color":"Colorless"}}}},"players":{"args":{"kind":"AbilityController"},"kind":"One"},"restriction":null},"kind":"AddMana"},"result":4294967295},"kind":"Effect"}]},"cost":{"parts":["TapSymbol"]},"limits":{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false},"origin":"Ordinary"},"kind":"Activated"}],"characteristics":{"card_types":["Artifact"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":0}],"power_toughness":null,"subtypes":[],"supertypes":[]},"schema_version":235}"#;

/// 0da19cd4: enters with three charge counters, puts one for {B}{B},{T}.
const ENTERS_AND_PUTS: &str = r#"{"abilities":[{"args":{"active":"SourceEntering","body":{"instructions":[{"args":{"operation":{"args":{"change":{"AddCounters":{"amount":{"args":3,"kind":"Constant"},"kind":{"Named":"ChargeCounter"}}}},"kind":"ModifyEvent"},"result":4294967295},"kind":"Effect"}]},"event":{"Enter":{"objects":{"args":{"kind":"Source"},"kind":"SameObject"}}}},"kind":"Replacement"},{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"placements":[{"amount":{"args":1,"kind":"Constant"},"kind":{"Named":"ChargeCounter"},"recipients":{"args":{"args":{"kind":"Source"},"kind":"One"},"kind":"Objects"},"selection":null}]},"kind":"PutCounters"},"result":4294967295},"kind":"Effect"}]},"cost":{"parts":[{"Mana":[{"Color":"Black"},{"Color":"Black"}]},"TapSymbol"]},"limits":{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false},"origin":"Ordinary"},"kind":"Activated"},{"args":{"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":"Creature","kind":"CardType"},"kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":0}]},"body":{"instructions":[{"args":{"operation":{"args":{"placements":[{"amount":{"args":1,"kind":"Constant"},"kind":{"PowerToughness":[-1,-1]},"recipients":{"args":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"kind":"Objects"},"selection":null}]},"kind":"PutCounters"},"result":4294967295},"kind":"Effect"}]},"cost":{"parts":[{"Mana":[{"Generic":2}]},"TapSymbol",{"RemoveCounters":{"removals":[{"amount":{"Count":{"Exactly":{"args":1,"kind":"Constant"}}},"kind":{"Named":"ChargeCounter"},"player":{"kind":"AbilityController"},"recipients":{"args":{"args":{"kind":"Source"},"kind":"One"},"kind":"Objects"},"selection":null}]}}]},"limits":{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false},"origin":"Ordinary"},"kind":"Activated"}],"characteristics":{"card_types":["Artifact"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":4}],"power_toughness":null,"subtypes":[],"supertypes":[]},"schema_version":235}"#;

/// The debug rendering of the lowered abilities, where the kind shows.
fn lowered(card: &str) -> Option<String> {
    let r = judge(card)?;
    let l = r.expect("the face lowers through the census");
    Some(format!("{:?}", l.card.abilities))
}

/// CR 122.6: an entry with N charge counters lowers; the counter is the charge kind.
#[test]
fn an_entry_with_charge_counters_lowers() {
    let Some(dbg) = lowered(ENTERS_AND_PUTS) else {
        return;
    };
    assert!(dbg.contains("Charge"), "{dbg}");
}

/// CR 122.1, 602.2: a put-a-charge-counter activation lowers to the charge kind.
#[test]
fn a_put_charge_counter_ability_lowers() {
    let Some(dbg) = lowered(ENTERS_AND_PUTS) else {
        return;
    };
    assert!(
        dbg.contains("AddCounters { on: One(Source), counter: Charge, count: Fixed(1) }"),
        "{dbg}"
    );
    // CR 118.3, 602.2b: the removal leg is a cost of the second ability.
    assert!(
        dbg.contains("RemoveCounters { from: Source, counter: Some(Charge), count: Fixed(1) }"),
        "{dbg}"
    );
}

/// The card that enters with a charge counter per kick: the entry amount
/// (CR 702.33d) now lowers; its next reason is the mana ability's repeat
/// amount, by name and never dropped.
#[test]
fn a_kicked_count_entry_amount_lowers_and_the_mana_repeat_is_the_next_reason() {
    let Some(r) = judge(KICKED) else {
        return;
    };
    let why = r.expect_err("the counted mana amount still refuses");
    assert!(
        why.iter().all(|w| !w.contains("enter counter amount")),
        "{why:?}"
    );
    assert!(
        why.iter().any(|w| w.contains("shape:mana repeat amount")),
        "{why:?}"
    );
}

/// A name the lane does not map still refuses by name (never dropped).
#[test]
fn an_unmapped_counter_name_still_refuses() {
    let other = ENTERS_AND_PUTS.replace("ChargeCounter", "EonCounter");
    let Some(r) = judge(&other) else {
        return;
    };
    let why = r.expect_err("an unmapped counter name refuses");
    assert!(
        why.iter().any(|w| w.contains("CounterName::EonCounter")),
        "{why:?}"
    );
}
