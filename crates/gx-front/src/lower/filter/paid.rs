//! `gx-front::lower::filter::paid`: the census's leave for "that card" a cost
//! moved (CR 400.7j, 608.2k). Design: [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::paid_object;
use crate::json::Value;
use crate::lower::{args, kind};

/// Whether `k` is `CostObjectView::Performed` inside an `Activated` ability `a`
/// whose every `Performed` cost-object set is the object of a [`paid_object`]
/// query, "that card" as the payment of a cost part made it (CR 400.7j,
/// 608.2h), which [`obj_ref`](super::obj_ref) lowers to `ObjRef::Paid`. Any other read of
/// what a payment did keeps its refusal.
pub(crate) fn paid_performed_exempt(a: &Value, k: &str) -> bool {
    fn tally(v: &Value, n: &mut [usize; 2]) {
        match v {
            Value::Obj(m) => {
                if kind(v) == Some("Query") && paid_object(v, ("After", "Performed")).is_some() {
                    n[1] += 1;
                }
                if kind(v) == Some("CostObjects")
                    && args(v).get("view").and_then(Value::str) == Some("Performed")
                {
                    n[0] += 1;
                }
                m.iter().for_each(|(_, x)| tally(x, n));
            }
            Value::Arr(xs) => xs.iter().for_each(|x| tally(x, n)),
            _ => {}
        }
    }
    if k != "CostObjectView::Performed" || kind(a) != Some("Activated") {
        return false;
    }
    let mut n = [0; 2];
    tally(a, &mut n);
    n[0] > 0 && n[0] == n[1]
}
