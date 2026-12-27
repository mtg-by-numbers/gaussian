//! Per-source damage trigger grouping (`DamageGrouping::Source`, CR 603.2c,
//! 120.3, 510.2) unit and release lowering tests for `gx-front::lower::dmgtrig`.

gx_alloc::install!();

use gx_front::fields;
use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::dmgtrig::{Per, Recipients, Subject};
use gx_front::json::{Value, parse};
use gx_front::lower::index::Index;
use gx_front::lower::{ability, dmgtrig};
use gx_front::ogram::{self, Release};
use gx_front::toggle;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// CR 603.2c, 120.3, 510.2: `DamageGrouping::Source` lowers both `Any` and
/// `Combat` damage events to `Per::Source` with zero unread fields, and allows
/// `EventAmount` inside the trigger body.
#[test]
fn per_source_damage_lowers_with_zero_unread_fields() {
    let gain = r#"{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"GainLife",
        "args":{"players":{"kind":"One","args":{"kind":"AbilityController"}},
        "amount":{"kind":"EventAmount"}}}}}]}"#;
    for (kind, want_combat) in [("Any", false), ("Combat", true)] {
        let ev = json(&format!(
            r#"{{"Damage":{{"grouping":"Source","kind":"{kind}","recipients":"Any",
            "source_kind":"Permanent","sources":{{"kind":"SameObject","args":{{"kind":"Source"}}}},
            "subject":"Source"}}}}"#
        ));
        let (res, ledger) = fields::armed(&ev, || dmgtrig::event(&ev).expect("taken"));
        let TriggerEvent::Damage(d) = res.expect("per-source damage lowers") else {
            panic!("expected TriggerEvent::Damage");
        };
        assert_eq!(
            (
                d.per,
                d.subject,
                d.kind == gx_ir::dmgtrig::DamageKind::Combat,
                d.recipients
            ),
            (
                Per::Source,
                Subject::Source,
                want_combat,
                Recipients::Either
            )
        );
        let unread = ledger.unread(&ev);
        assert!(unread.is_empty(), "unread fields: {unread:?}");

        let trig = json(&format!(
            r#"{{"kind":"Triggered","args":{{"intervening_if":null,"limits":{{}},
            "announcement":{{"modes":null,"targets":[]}},"body":{gain},
            "event":{{"Damage":{{"grouping":"Source","kind":"{kind}","recipients":"Any",
            "source_kind":"Permanent","sources":{{"kind":"SameObject","args":{{"kind":"Source"}}}},
            "subject":"Source"}}}}}}}}"#
        ));
        let lowered = ability::ability(&trig).expect("triggered ability lowers");
        let Ability::Triggered {
            event: TriggerEvent::Damage(d),
            body,
            ..
        } = lowered
        else {
            panic!("expected triggered damage ability: {lowered:?}");
        };
        assert_eq!(
            (d.per, d.kind == gx_ir::dmgtrig::DamageKind::Combat),
            (Per::Source, want_combat)
        );
        assert!(format!("{body:?}").contains("EventAmount"));
    }
}

/// The `dmgtrig-source-as-source-recipient` wrong-compile toggle downgrades
/// `DamageGrouping::Source` to `Per::SourceRecipient`.
#[test]
fn wrong_compile_toggle_downgrades_per_source() {
    let ev = json(
        r#"{"Damage":{"grouping":"Source","kind":"Combat","recipients":"Any",
        "source_kind":"Permanent","sources":{"kind":"SameObject","args":{"kind":"Source"}},
        "subject":"Source"}}"#,
    );
    let toggled = toggle::with(Some("dmgtrig-source-as-source-recipient"), || {
        dmgtrig::event(&ev).expect("taken").expect("lowers")
    });
    let TriggerEvent::Damage(d) = toggled else {
        panic!("expected TriggerEvent::Damage");
    };
    assert_eq!(d.per, Per::SourceRecipient);
}

/// CR 603.2c, 120.3, 510.2: real pool faces blocked solely by
/// `DamageGrouping::Source` lower through `Index::open` to `Per::Source` for
/// both `Any` and `Combat` damage triggers.
#[test]
fn release_damage_grouping_source_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("dmgtrig_per_source: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    let cases = [
        // DamageKind::Any ("whenever this/enchanted creature deals damage")
        ("0406a534-c69c-40bb-801f-228a662ac1a2", false),
        ("121a1efa-03f2-4b5f-8e72-539de028457e", false),
        ("15397a59-70a8-441f-abf7-230405a1602b", false),
        // DamageKind::Combat ("whenever a creature you control / this creature deals combat damage")
        ("6208534d-e7c7-43ef-b8b2-fea1d82459e8", true),
        ("84528204-faf2-45cb-bce0-365b8adf5339", true),
        ("a4c6f546-ad58-41ba-aadd-724958cd4611", true),
    ];
    for (id, want_combat) in cases {
        let lowered = ix
            .lower_one(id)
            .unwrap_or_else(|e| panic!("lower_one({id}) failed: {e:?}"))
            .unwrap_or_else(|| panic!("{id} should lower"));
        let dbg = format!("{:?}", lowered.card.abilities);
        assert!(
            dbg.contains("per: Source"),
            "{id}: expected per: Source in {dbg}"
        );
        let want_flag = format!("kind: {}", if want_combat { "Combat" } else { "Any" });
        assert!(
            dbg.contains(&want_flag),
            "{id}: expected {want_flag} in {dbg}"
        );
    }
}
