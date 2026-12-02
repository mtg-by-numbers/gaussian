//! `statics::ability` refuses any unread key whose value is not null, an
//! empty array or object, `false`, or `0`, naming the key (CR 604.1, 604.2).
//! Needs no card data.

gx_alloc::install!();

use gx_front::json;
use gx_front::lower::{ability, statics};
use gx_ir::ability::Ability;
use gx_ir::change::{Amount, Change};
use gx_ir::statics::{Scope, StaticAbility};

fn fixture(extra: &str) -> String {
    format!(
        r#"{{"kind":"Ordinary","affected":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},"changes":[{{"kind":"Pump","args":{{"power":{{"kind":"Constant","args":1}},"toughness":{{"kind":"Constant","args":1}}}}}}]{extra}}}"#
    )
}

fn expected() -> Ability {
    Ability::Static(StaticAbility {
        scope: Scope::This,
        changes: vec![Change::Pump {
            power: Amount::Fixed(1),
            toughness: Amount::Fixed(1),
        }],
        cond: None,
    })
}

fn lower(text: &str) -> Result<Ability, String> {
    let v = json::parse(text.as_bytes()).expect("valid json");
    statics::ability(&v)
}

#[test]
fn non_empty_condition_key_is_refused_by_name() {
    let err = lower(&fixture(r#","condition":{"kind":"SomeCondition"}"#))
        .expect_err("non-empty unread key must be refused");
    assert!(
        err.starts_with("shape:") && err.contains("condition"),
        "expected shape refusal naming condition, got {err:?}"
    );
}

#[test]
fn non_empty_unread_keys_are_refused_by_name() {
    for (key, val) in [
        ("zone", r#""Graveyard""#),
        ("flag", "true"),
        ("count", "1"),
        ("items", "[1]"),
        ("label", r#""""#),
    ] {
        let err = lower(&fixture(&format!(r#","{key}":{val}"#)))
            .expect_err(&format!("non-empty unread key {key}={val} must be refused"));
        assert!(
            err.starts_with("shape:") && err.contains(key),
            "expected shape refusal naming {key}, got {err:?}"
        );
    }
}

#[test]
fn null_empty_false_and_zero_unread_keys_lower() {
    let want = expected();
    for extra in [
        r#","condition":null"#,
        r#","condition":{}"#,
        r#","zones":[]"#,
        r#","flag":false"#,
        r#","count":0"#,
    ] {
        assert_eq!(lower(&fixture(extra)), Ok(want.clone()), "extra={extra}");
    }
}

#[test]
fn ability_wrapper_also_refuses_unread_keys() {
    let wrapped = format!(
        r#"{{"kind":"Static","args":{}}}"#,
        fixture(r#","condition":{"kind":"SomeCondition"}"#)
    );
    let v = json::parse(wrapped.as_bytes()).expect("valid json");
    let err = ability::ability(&v).expect_err("wrapped static with unread key must be refused");
    assert!(
        err.starts_with("shape:") && err.contains("condition"),
        "expected shape refusal naming condition, got {err:?}"
    );
}
