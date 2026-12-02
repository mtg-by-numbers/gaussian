//! Lowering for `Expr::ObjectProperty` with `Information::CurrentOrLastKnown`
//! (CR 608.2h, 208.1, 202.3).

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::filter;
use gx_ir::arith::Expr;
use gx_ir::filter::{ObjRef, Prop};
use gx_ir::value::Value as Num;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn lower(s: &str) -> Result<Num, String> {
    filter::number(&json(s))
}

fn obj_prop(info: &str, prop: &str, obj: &str) -> String {
    format!(
        r#"{{"kind":"ObjectProperty","args":{{"information":"{info}","property":"{prop}","object":{obj}}}}}"#
    )
}

#[test]
fn current_or_last_known_target_and_source_lower() {
    let tgt0 = r#"{"kind":"Target","args":{"slot":0,"index":0}}"#;
    let tgt2 = r#"{"kind":"Target","args":{"slot":2,"index":0}}"#;
    let src = r#"{"kind":"Source"}"#;

    assert_eq!(
        lower(&obj_prop("CurrentOrLastKnown", "Power", tgt0)),
        Ok(Num::Expr(Box::new(Expr::Of(
            Prop::Power,
            ObjRef::Target(0)
        ))))
    );
    assert_eq!(
        lower(&obj_prop("CurrentOrLastKnown", "Toughness", tgt2)),
        Ok(Num::Expr(Box::new(Expr::Of(
            Prop::Toughness,
            ObjRef::Target(2)
        ))))
    );
    assert_eq!(
        lower(&obj_prop("CurrentOrLastKnown", "ManaValue", src)),
        Ok(Num::Expr(Box::new(Expr::Of(
            Prop::ManaValue,
            ObjRef::Source
        ))))
    );
}

#[test]
fn unsupported_information_property_or_object_keeps_refusal() {
    let tgt0 = r#"{"kind":"Target","args":{"slot":0,"index":0}}"#;
    let attached = r#"{"kind":"AttachedTo","args":{"kind":"Source"}}"#;

    assert_eq!(
        lower(&obj_prop("Current", "Power", tgt0)).err().as_deref(),
        Some("Expr::ObjectProperty")
    );
    assert_eq!(
        lower(&obj_prop("CurrentOrLastKnown", "Loyalty", tgt0))
            .err()
            .as_deref(),
        Some("Expr::ObjectProperty")
    );
    assert_eq!(
        lower(&obj_prop("CurrentOrLastKnown", "Power", attached))
            .err()
            .as_deref(),
        Some("Expr::ObjectProperty")
    );
}
