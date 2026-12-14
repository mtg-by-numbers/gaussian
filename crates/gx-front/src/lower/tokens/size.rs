//! `gx-front::lower::tokens::size`: a token whose power and toughness the
//! effect works out as it makes it ("an X/X token, where X is ...").
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `Defined` recipe whose `power_toughness` is two equal numbers, not constants | the face as a 0/0 and `Effect::CreateTokensSized(tokens, number)` | 111.3, 208.1, 608.2h |
//!
//! The number is read once, as the token is made, after any earlier
//! instruction of the same effect (a count of what "was destroyed this way"
//! reads that instruction's result, CR 608.2c). Only an untapped token of one
//! player with no host qualifies; the caller says so with `plain`. Two
//! different numbers, or a size where `plain` is false, refuse `engine:token pt`.
//!
//! Design: [02-ir-program-filters.md](../../../../../../docs/hld/02-ir-program-filters.md).

use crate::json::Value;
use crate::lower::filter::number;
use crate::lower::{Refusal, kind};
use gx_ir::tokens::TokenFace;
use gx_ir::value::Value as Num;

/// The face of one `Defined` recipe and, when its size is a computed number,
/// that number (the face then is a 0/0 whose size the effect sets).
pub fn face(d: &Value, plain: bool) -> Result<(TokenFace, Option<Num>), Refusal> {
    let Some([p, t]) = d.get("power_toughness").and_then(Value::arr) else {
        return Ok((super::face(d)?, None));
    };
    if kind(p) == Some("Constant") && kind(t) == Some("Constant") {
        return Ok((super::face(d)?, None));
    }
    if !plain || p != t {
        return Err("engine:token pt".into());
    }
    let size = number(p)?;
    // The face without its size, then a 0/0 creature.
    let mut bare = d.clone();
    if let Value::Obj(m) = &mut bare {
        m.retain(|(k, _)| k != "power_toughness");
    }
    let mut face = super::face(&bare)?;
    face.pt = Some((0, 0));
    Ok((face, Some(size)))
}
