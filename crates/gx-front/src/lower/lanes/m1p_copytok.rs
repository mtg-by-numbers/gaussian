//! `gx-front::lower::lanes::m1p_copytok`: the M1P-6 lane's lowering, token
//! copies of an object (CR 707.2, 701.7a).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `CreateTokens` of one `Copy { object, exceptions: [] }` recipe, one player, plain entry | `Effect::CreateTokenCopies { count, who, of }` | 707.2, 701.7a, 111.2 |
//!
//! The count lowers as any token count does (a constant, X, a count), so a
//! kicked "create five of those tokens instead" is the kicked branch's own
//! constant. Refused by name: a copy exception (`CopyException::<kind>`: an
//! exception is a copiable value, CR 707.9b, and needs the store's patch pool,
//! held as a follow-up), several recipes (`engine:token several`), a set of
//! players (`engine:token controller`) and any entry state, counters or
//! controller (`engine:token entry`). Every other `CreateTokens` answers
//! `None`, which keeps the shared lowering.

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::{number, obj_ref, player_set};
use crate::lower::{empty, null};
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerSet;
use gx_ir::tokens::{CopyExcept, CopyTokens};

/// The parser kinds this lane lowers (joined to `lower::lowered`): a card
/// whose copy carries an exception refuses by the exception's kind.
pub const KINDS: &[&str] = &["TokenRecipe::Copy"];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    ..Hooks::NONE
};

/// `CreateTokens` whose one recipe is a `Copy`; `None` for every other
/// operation and recipe.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k != "CreateTokens" {
        return None;
    }
    let tokens = a.get("tokens")?.arr()?;
    let copy = tokens.first()?.get("recipe")?.get("Copy")?;
    Some((|| {
        if tokens.len() != 1 {
            return Err("engine:token several".into());
        }
        if let Some(x) = copy
            .get("exceptions")
            .and_then(Value::arr)
            .and_then(|x| x.first())
        {
            let k = crate::lower::kind(x).unwrap_or("?");
            return Err(format!("CopyException::{k}"));
        }
        let e = a.get("entry").unwrap_or(&Value::Null);
        let plain = null(e.get("controller"))
            && empty(e.get("counters"))
            && empty(e.get("states"))
            && !matches!(e.get("tapped"), Some(Value::Bool(true)));
        if !plain {
            return Err("engine:token entry".into());
        }
        let PlayerSet::One(who) = player_set(a.get("players").unwrap_or(&Value::Null))? else {
            return Err("engine:token controller".into());
        };
        let amount = tokens.first().and_then(|t| t.get("amount"));
        let count = number(amount.unwrap_or(&Value::Null))?;
        let of = obj_ref(copy.get("object").unwrap_or(&Value::Null))?;
        Ok(Effect::CreateTokenCopies(Box::new(CopyTokens {
            count,
            who,
            of,
            except: CopyExcept::default(),
        })))
    })())
}
