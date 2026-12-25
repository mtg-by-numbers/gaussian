//! `gx-front::lower::dmgtrig::recipient`: a damage trigger whose body names the
//! object that was dealt the damage (CR 603.2, 120.3, 608.2h).
//!
//! The parser writes such an event about its source, and the body names the
//! recipient as `ObjectRef::Damage(Recipient)`. The trigger row names one object, so such
//! an ability lowers as the same event about its recipient: the recipient is the
//! event's object, "that creature", and the source is the ability's own source
//! (CR 113.7a) wherever the event's source filter admits nothing else.
//!
//! Refused by name: a body that reads a source that is not the ability's own,
//! beside the recipient (`shape:damage trigger names both objects`) or beside a
//! tested recipient it does not read (`shape:damage trigger names its source`).
//!
//! Design: [08-triggers.md](../../../../../docs/hld/08-triggers.md#algorithms); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::field;
use crate::json::Value;
use crate::lower::filter::filter;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::filter::{Filter, ObjRef};

/// A node `{kind: k, args: a}`, without `args` when there is none.
fn node(k: &str, a: Option<Value>) -> Value {
    let mut m = vec![("kind".to_string(), Value::Str(k.into()))];
    m.extend(a.map(|a| ("args".to_string(), a)));
    Value::Obj(m)
}

/// Whether `v` is `ObjectRef::Damage(side)`.
fn is_side(v: &Value, side: &str) -> bool {
    kind(v) == Some("Damage") && args(v).str() == Some(side)
}

/// Whether `v` is an ability of its own inside the body (a granted trigger):
/// what it names is its own event's, not this one's.
fn own_scope(v: &Value) -> bool {
    kind(v) == Some("Triggered")
}

/// Whether `test` holds for a node of `v` that names this trigger's event.
fn names(v: &Value, test: &dyn Fn(&Value) -> bool) -> bool {
    if own_scope(v) {
        return false;
    }
    test(v)
        || match v {
            Value::Obj(m) => m.iter().any(|(_, x)| names(x, test)),
            Value::Arr(a) => a.iter().any(|x| names(x, test)),
            _ => false,
        }
}

/// `v` with each node `map` answers for replaced.
fn replaced(v: &Value, map: &dyn Fn(&Value) -> Option<Value>) -> Value {
    if own_scope(v) {
        return v.clone();
    }
    if let Some(x) = map(v) {
        return x;
    }
    match v {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| (k.clone(), replaced(x, map)))
                .collect(),
        ),
        Value::Arr(a) => Value::Arr(a.iter().map(|x| replaced(x, map)).collect()),
        _ => v.clone(),
    }
}

/// `v` with its member `k` set to `x`.
fn with(v: &Value, k: &str, x: Value) -> Value {
    let Value::Obj(m) = v else { return v.clone() };
    let put = |(n, y): &(String, Value)| (n.clone(), if n == k { x.clone() } else { y.clone() });
    Value::Obj(m.iter().map(put).collect())
}

/// The ability's arguments `x` and event `ev` read about the recipient, or
/// `None` for an event that is not damage to objects told from its source, or
/// a body that does not name the recipient.
fn about_recipient(x: &Value, ev: &Value) -> Option<Result<(Value, Value), Refusal>> {
    let d = ev.get("Damage")?;
    if field(d, "subject").str() != Some("Source")
        || field(d, "recipients").get("Objects").is_none()
    {
        return None;
    }
    let recipient = |v: &Value| is_side(v, "Recipient");
    let source = |v: &Value| kind(v) == Some("EventSubject") || is_side(v, "Source");
    let sources = field(d, "sources");
    let own = kind(sources) == Some("SameObject") && kind(args(sources)) == Some("Source");
    let other = !own && names(x, &source);
    if !names(x, &recipient) {
        // The row of a tested recipient names the recipient, never the source. (One
        // that tests its source too has no row: `gx-compile` refuses the event.)
        let any = kind(field(field(d, "recipients"), "Objects")) == Some("Any");
        let row = matches!(
            filter(sources),
            Ok(Filter::Any | Filter::SameObject(ObjRef::AttachedToSource))
        );
        return (other && !any && row).then(|| Err(shape("damage trigger names its source")));
    }
    // One occurrence names one recipient; damage grouped by its source does not.
    if field(d, "grouping").str() == Some("Source") {
        return Some(Err(shape("damage recipients of one source")));
    }
    if other {
        return Some(Err(shape("damage trigger names both objects")));
    }
    // Wrong lowering (CR 603.2): "that creature" is the source of the damage.
    let other_side = crate::toggle::on("damaged-object-as-source");
    let copy = replaced(x, &|v| {
        if recipient(v) {
            Some(node(
                if other_side { "Source" } else { "EventSubject" },
                None,
            ))
        } else if source(v) {
            Some(node("Source", None))
        } else {
            None
        }
    });
    let about = with(d, "subject", Value::Str("Recipient".into()));
    let event = Value::Obj(vec![("Damage".into(), about)]);
    Some(Ok((copy, event)))
}

/// `lower` of the triggered ability `x` on `ev`, read about the damaged object
/// when its body names that object ([`about_recipient`]). Once the rewritten
/// copy lowers, each member of the release is read where the lowering read its
/// counterpart in the copy (#3536).
pub fn lowered<T>(
    x: &Value,
    ev: &Value,
    lower: impl FnOnce(&Value, &Value) -> Result<T, Refusal>,
) -> Result<T, Refusal> {
    let (copy, event) = match about_recipient(x, ev) {
        None => return lower(x, ev),
        Some(r) => r?,
    };
    let since = crate::fields::mark();
    let out = lower(&copy, &event)?;
    crate::fields::read_rewritten(since, x, &copy);
    crate::fields::read_rewritten(since, ev, &event);
    Ok(out)
}
