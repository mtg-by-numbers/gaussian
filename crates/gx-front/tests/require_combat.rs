//! Lowering of the remaining `RuleChange::RequireCombat` shapes (CR 508.1d,
//! 509.1c): `MustBeBlocked`, `MustBeBlockedByAllMatching`, and
//! `MustAttackHostController`.

gx_alloc::install!();

use gx_front::fields;
use gx_front::ir::change::Change;
use gx_front::ir::filter::{CardType, Filter, ObjRef, PlayerRef};
use gx_front::ir::keyword::Keyword;
use gx_front::ir::rule::Rule;
use gx_front::json::{Value, parse};
use gx_front::lower::index::Index;
use gx_front::lower::rule;
use gx_front::ogram::{self, Release};
use gx_front::toggle;
use gx_ir::effect::{Counter, RARE_COUNTERS};
use gx_ir::value::{Cmp, Value as Num};

fn rule_change(body: &str) -> (Value, Result<Change, String>) {
    let v = parse(format!(r#"{{"kind":"Rule","args":{{"RequireCombat":{body}}}}}"#).as_bytes())
        .expect("valid json");
    let res = rule::change(&v).expect("rule family handles Change::Rule");
    (v, res)
}

fn lower_armed(body: &str) -> Result<Change, String> {
    let v = parse(format!(r#"{{"kind":"Rule","args":{{"RequireCombat":{body}}}}}"#).as_bytes())
        .expect("valid json");
    let (res, ledger) = fields::armed(&v, || rule::change(&v).expect("rule family handles Change::Rule"));
    if res.is_ok() {
        let unread = ledger.unread(&v);
        assert!(unread.is_empty(), "unread fields for {body}: {unread:?}");
    }
    res
}

/// CR 509.1c: "must be blocked if able" lowers to `Rule::MustBeBlocked` with
/// zero unread fields.
#[test]
fn must_be_blocked_lowers_with_zero_unread_fields() {
    for body in [
        r#"{"action":{"BeBlocked":{"kind":"Any"}},"amount":{"AtLeast":{"kind":"Constant","args":1}}}"#,
        r#"{"action":{"BeBlocked":"Any"},"amount":{"AtLeast":{"kind":"Constant","args":1}}}"#,
        r#"{"action":{"BeBlocked":{"kind":"CardType","args":"Creature"}},"amount":{"AtLeast":{"kind":"Constant","args":1}}}"#,
    ] {
        assert_eq!(
            lower_armed(body),
            Ok(Change::Rule(Box::new(Rule::MustBeBlocked))),
            "{body}"
        );
    }
}

/// CR 509.1c: filtered lure ("all creatures [matching filter] able to block it
/// do so") lowers to `Rule::MustBeBlockedByAllMatching(filter)` with zero
/// unread fields.
#[test]
fn filtered_lure_lowers_with_zero_unread_fields() {
    let flying_lure = r#"{"action":{"BeBlocked":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"HasKeyword","args":{"kind":"Flying"}}]}},"amount":"Each"}"#;
    let want_flying = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Keyword(Keyword::Flying),
    ]);
    assert_eq!(
        lower_armed(flying_lure),
        Ok(Change::Rule(Box::new(Rule::MustBeBlockedByAllMatching(
            want_flying
        ))))
    );

    let subtype_lure = r#"{"action":{"BeBlocked":{"kind":"Subtype","args":"Wall"}},"amount":"Each"}"#;
    assert_eq!(
        lower_armed(subtype_lure),
        Ok(Change::Rule(Box::new(Rule::MustBeBlockedByAllMatching(
            Filter::Subtype("Wall".into())
        ))))
    );

    // A counter whose name few cards use is a kind like any other (CR 122.1).
    let counter_lure = r#"{"action":{"BeBlocked":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"Counters","args":{"comparison":"Greater","kind":{"Named":"MagnetCounter"},"value":{"kind":"Constant","args":0}}}]}},"amount":"Each"}"#;
    let magnet = RARE_COUNTERS.binary_search(&"Magnet").expect("a rare name");
    let want = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Counters {
            kind: Counter::Rare(u8::try_from(magnet).expect("a byte")),
            cmp: Cmp::Gt,
            value: Num::Fixed(0),
        },
    ]);
    assert_eq!(
        lower_armed(counter_lure),
        Ok(Change::Rule(Box::new(Rule::MustBeBlockedByAllMatching(want))))
    );
}

/// CR 508.1d: "attacks enchanted permanent's controller each combat if able"
/// lowers to `Rule::MustAttackHostController` with zero unread fields.
#[test]
fn must_attack_host_controller_lowers_with_zero_unread_fields() {
    let body = r#"{"action":{"Attack":{"Players":{"kind":"One","args":{"kind":"ControllerOf","args":{"kind":"AttachedTo","args":{"kind":"Source"}}}}}},"amount":{"AtLeast":{"kind":"Constant","args":1}}}"#;
    assert_eq!(
        lower_armed(body),
        Ok(Change::Rule(Box::new(Rule::MustAttackHostController)))
    );
}

/// CR 508.1d, 509.1c: "blocks if able", "blocks <object> if able", and
/// "attacks <player> if able" lower with zero unread fields.
#[test]
fn block_and_attack_player_requirements_lower_with_zero_unread_fields() {
    assert_eq!(
        lower_armed(r#"{"action":{"Block":{"kind":"Any"}},"amount":{"AtLeast":{"kind":"Constant","args":1}}}"#),
        Ok(Change::Rule(Box::new(Rule::MustBlock)))
    );
    assert_eq!(
        lower_armed(r#"{"action":{"Block":{"kind":"SameObject","args":{"kind":"Source"}}},"amount":{"AtLeast":{"kind":"Constant","args":1}}}"#),
        Ok(Change::Rule(Box::new(Rule::MustBlockObject(ObjRef::Source))))
    );
    assert_eq!(
        lower_armed(r#"{"action":{"Block":{"kind":"SameObject","args":{"kind":"Target","args":{"slot":1,"index":0}}}},"amount":{"AtLeast":{"kind":"Constant","args":1}}}"#),
        Ok(Change::Rule(Box::new(Rule::MustBlockObject(ObjRef::Target(1)))))
    );
    assert_eq!(
        lower_armed(r#"{"action":{"Block":{"kind":"SameObject","args":{"kind":"EventSubject"}}},"amount":{"AtLeast":{"kind":"Constant","args":1}}}"#),
        Ok(Change::Rule(Box::new(Rule::MustBlockObject(ObjRef::EventSubject))))
    );
    assert_eq!(
        lower_armed(r#"{"action":{"Attack":{"Players":{"kind":"One","args":{"kind":"AbilityController"}}}},"amount":{"AtLeast":{"kind":"Constant","args":1}}}"#),
        Ok(Change::Rule(Box::new(Rule::MustAttackPlayer(PlayerRef::You))))
    );
    assert_eq!(
        lower_armed(r#"{"action":{"Attack":{"Players":{"kind":"One","args":{"kind":"Target","args":{"slot":1,"index":0}}}}},"amount":{"AtLeast":{"kind":"Constant","args":1}}}"#),
        Ok(Change::Rule(Box::new(Rule::MustAttackPlayer(PlayerRef::Target(1)))))
    );
}

/// Unsupported `RequireCombat` shapes keep their `RuleChange::RequireCombat`
/// refusal.
#[test]
fn unsupported_require_combat_shapes_keep_refusal() {
    for body in [
        r#"{"action":{"BeBlocked":{"kind":"Any"}},"amount":{"AtLeast":{"kind":"Constant","args":3}}}"#,
        r#"{"action":{"BeBlocked":{"kind":"Subtype","args":"Golem"}},"amount":{"AtLeast":{"kind":"Constant","args":2}}}"#,
        r#"{"action":{"Attack":{"Players":{"kind":"One","args":{"kind":"ControllerOf","args":{"kind":"Source"}}}}},"amount":{"AtLeast":{"kind":"Constant","args":1}}}"#,
        r#"{"action":{"Attack":{"Players":{"kind":"One","args":{"kind":"ControllerOf","args":{"kind":"AttachedTo","args":{"kind":"Source"}}}}}},"amount":"Each"}"#,
        r#"{"action":{"Block":{"kind":"Subtype","args":"Wall"}},"amount":{"AtLeast":{"kind":"Constant","args":1}}}"#,
        r#"{"action":{"BeBlocked":{"kind":"Any"}},"amount":{"AtLeast":{"kind":"Constant","args":1}},"extra":true}"#,
    ] {
        let (_, res) = rule_change(body);
        assert_eq!(res, Err("RuleChange::RequireCombat".to_owned()), "{body}");
    }
}

/// CR 509.1c: "must be blocked by a Golem if able" and "by two or more creatures if able" are
/// rules of their own.
#[test]
fn a_kind_and_a_number_of_blockers_are_required() {
    let one = r#"{"action":{"BeBlocked":{"kind":"Subtype","args":"Golem"}},"amount":{"AtLeast":{"kind":"Constant","args":1}}}"#;
    let golem = gx_ir::filter::Filter::Subtype("Golem".into());
    assert_eq!(rule_change(one).1, Ok(Change::Rule(Box::new(Rule::MustBeBlockedBy(golem)))));
    let two = r#"{"action":{"BeBlocked":{"kind":"Any"}},"amount":{"AtLeast":{"kind":"Constant","args":2}}}"#;
    assert_eq!(rule_change(two).1, Ok(Change::Rule(Box::new(Rule::MustBeBlockedByTwo))));
}

/// Wrong-compile toggles downgrade filtered lure and host-controller attack
/// requirements for scenario mutation checks.
#[test]
fn wrong_compile_toggles_change_require_combat_rules() {
    let flying_lure = r#"{"action":{"BeBlocked":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"HasKeyword","args":{"kind":"Flying"}}]}},"amount":"Each"}"#;
    let toggled_lure = toggle::with(Some("filtered-lure-drops-filter"), || rule_change(flying_lure).1);
    assert_eq!(
        toggled_lure,
        Ok(Change::Rule(Box::new(Rule::MustBeBlockedByAll)))
    );

    let host_attack = r#"{"action":{"Attack":{"Players":{"kind":"One","args":{"kind":"ControllerOf","args":{"kind":"AttachedTo","args":{"kind":"Source"}}}}}},"amount":{"AtLeast":{"kind":"Constant","args":1}}}"#;
    let toggled_any = toggle::with(Some("must-attack-host-as-any"), || rule_change(host_attack).1);
    assert_eq!(toggled_any, Ok(Change::Rule(Box::new(Rule::MustAttack))));

    let toggled_cant = toggle::with(Some("must-attack-as-cant"), || rule_change(host_attack).1);
    assert_eq!(toggled_cant, Ok(Change::Rule(Box::new(Rule::CantAttack))));
}

/// CR 508.1d, 509.1c: all seven release faces from #3949 lower cleanly through
/// `Index::open` to their expected `Rule` variant.
#[test]
fn release_require_combat_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("require_combat: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    let cases = [
        ("d91d5d22-9f94-4a41-9970-0a8ddd2f7711", "MustBeBlocked"),
        ("1c4918e6-3810-458e-a11b-949bbc43e7cc", "MustBeBlocked"),
        ("a23293cf-4352-4ce6-8a68-3b30f908e137", "MustBeBlocked"),
        ("61f84dbb-e9bb-45b1-a30e-c631be6ad25c", "MustBeBlocked"),
        ("cb69e07c-c831-4992-8089-3a3a1278c45b", "MustBeBlocked"),
        ("c5f360dc-fe4e-4796-b5c1-468cbd0f6d24", "MustAttackHostController"),
        ("d18e60ed-ab6e-4b73-88f6-caa3f8e9c78e", "MustBeBlockedByAllMatching"),
    ];
    for (id, want) in cases {
        let lowered = ix
            .lower_one(id)
            .unwrap_or_else(|e| panic!("lower_one({id}) failed: {e:?}"))
            .unwrap_or_else(|| panic!("{id} should lower"));
        let dbg = format!("{:?}", lowered.card.abilities);
        assert!(dbg.contains(want), "{id}: expected {want} in {dbg}");
    }
}
