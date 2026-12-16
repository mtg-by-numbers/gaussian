//! `gx-front::lower::shares`: the filters that compare an object with an earlier
//! target: the same name (CR 201.2a), a shared colour (CR 105.2) and a shared card
//! type (CR 205.2a). Compile lowers only a target reference (CR 115.3).

use super::filter::obj_ref;
use super::{Refusal, shape};
use crate::json::Value;
use gx_ir::filter::{Filter, ObjRef, SharedProp};

/// The filter of release kind `k` (`SharesNameWith` or `Shares`) with arguments `a`.
pub(super) fn filter(k: &str, a: &Value) -> Result<Filter, Refusal> {
    if k == "SharesNameWith" {
        return Ok(Filter::SharesNameWith(obj_ref(a)?));
    }
    let prop = match a.get("property").and_then(Value::str) {
        Some("Colors") => SharedProp::Colours,
        Some("CardTypes") => SharedProp::CardTypes,
        _ => return Err(shape("shared property")),
    };
    match obj_ref(a.get("with").unwrap_or(&Value::Null))? {
        r @ ObjRef::Target(_) => Ok(Filter::SharesWith(prop, r)),
        _ => Err(shape("shares with a reference")),
    }
}
