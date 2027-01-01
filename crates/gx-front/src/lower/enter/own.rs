//! `gx-front::lower::enter::own`: a battlefield entry grant whose counter amount reads the
//! permanent that grants it: its toughness ("equal to its toughness") or the counters of a kind
//! on it (CR 614.1c, 614.12, 208.1, 122.1).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::arith::Expr;
use gx_ir::filter::{ObjRef, Prop};
use gx_ir::value::Value as Num;

/// The amount of a grant that reads its own permanent, or `None` when `v` is not one.
pub(super) fn amount(v: &Value) -> Option<Result<Num, Refusal>> {
    match kind(v)? {
        "ObjectProperty" => {
            let a = args(v);
            let src = kind(a.get("object").unwrap_or(&Value::Null)) == Some("Source");
            let current = a.get("information").and_then(Value::str) == Some("CurrentOrLastKnown");
            let of = match a.get("property").and_then(Value::str) {
                Some("Toughness") => Prop::Toughness,
                Some("Power") => Prop::Power,
                _ => return Some(Err(shape("entry grant"))),
            };
            if !(src && current) {
                return Some(Err(shape("entry grant")));
            }
            Some(Ok(Num::Expr(Box::new(Expr::Of(of, ObjRef::Source)))))
        }
        "CountCounters" => {
            let a = args(v);
            let current = a.get("information").and_then(Value::str) == Some("CurrentOrLastKnown");
            let rec = a.get("recipients").unwrap_or(&Value::Null);
            let one_source = kind(rec) == Some("Objects")
                && kind(args(rec)) == Some("One")
                && kind(args(args(rec))) == Some("Source");
            if !(current && one_source) {
                return Some(Err(shape("entry grant")));
            }
            Some(
                super::super::counter::kind(a.get("kind").unwrap_or(&Value::Null))
                    .map(|k| Num::Expr(Box::new(Expr::CountersOn(Some(k), ObjRef::Source)))),
            )
        }
        _ => None,
    }
}
