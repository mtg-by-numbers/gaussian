//! Lowering for `Expr::ObjectProperty` with `Information::CurrentOrLastKnown`
//! (CR 608.2h, 208.1, 202.3), and the X of the spell a cast trigger is about (CR 107.3e, 603.2).

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{evsubj, filter};
use gx_ir::ability::TriggerEvent;
use gx_ir::arith::Expr;
use gx_ir::filter::{Filter, ObjRef, PlayerSet, Prop};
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

/// CR 107.3e, 603.2: X is a number of the event's spell in a cast trigger's body only, and of
/// the source only where the source is that spell.
#[test]
fn the_x_of_a_spell_lowers_in_a_trigger_of_its_cast_only() {
    let x = |of: &str| lower(&obj_prop("CurrentOrLastKnown", "SpellX", &format!(r#"{{"kind":"{of}"}}"#)));
    let cast = |spells| TriggerEvent::Cast {
        players: PlayerSet::All,
        spells,
    };
    let refused = Err("Expr::ObjectProperty".to_owned());
    let amount = Ok(Num::Expr(Box::new(Expr::CastSpellX)));
    assert_eq!(x("Source"), refused);
    assert_eq!(x("EventSubject"), refused);
    evsubj::body(&cast(Filter::Any), || {
        assert_eq!(x("EventSubject"), amount);
        assert_eq!(x("Source"), refused);
    });
    evsubj::body(&cast(Filter::SameObject(ObjRef::Source)), || {
        assert_eq!(x("Source"), amount);
    });
    assert_eq!(x("EventSubject"), refused);
}
