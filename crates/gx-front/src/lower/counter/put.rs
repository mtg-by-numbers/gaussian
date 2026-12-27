//! `gx-front::lower::counter::put`: "put counters on" (CR 122.1, 122.6), the one reader of a
//! placement: one kind, one number, on objects or on players.

use super::super::ability::recipients_objects_list;
use super::super::{Refusal, args, filter, kind as node_kind, null, shape};
use super::kind;
use crate::json::Value;
use gx_ir::effect::Effect;

/// One placement `p` of `PutCounters` that no player picks a recipient for: one effect for each
/// set of a union, and one for a word of several targets. A kind only a player has goes on
/// players and any other on objects (CR 122.1, 122.1f, 122.1g, 122.1i).
pub(in crate::lower) fn placed(p: &Value) -> Result<Vec<Effect>, Refusal> {
    let field = |k: &str| p.get(k).unwrap_or(&Value::Null);
    if !null(p.get("selection")) {
        return Err(shape("counter selection"));
    }
    let counter = kind(field("kind"))?;
    let on = field("recipients");
    if counter.on_player() {
        if node_kind(on) != Some("Players") {
            return Err(shape("player counter on object"));
        }
        return Ok(vec![Effect::PutPlayerCounters {
            players: filter::player_set(args(on))?,
            counter,
            count: filter::number(field("amount"))?,
        }]);
    }
    let count = filter::number(field("amount"))?;
    let mut sets = Vec::new();
    // CR 601.2c, 608.2f: the picks of one "up to" word stay one set, so two words of one
    // instruction are two sets; any other union is a set for each arm. An "X target" word
    // (`xrun::RUN`) has no eight places and is the list's to read.
    let word = match node_kind(on) {
        Some("Objects") if args(on).get(super::super::xrun::RUN).is_none() => {
            super::super::lanes::m1_t4::set(args(on))
        }
        _ => None,
    };
    match word {
        Some(word) => sets.push(word?),
        None => recipients_objects_list(on, &mut sets)?,
    }
    Ok(sets
        .into_iter()
        .map(|on| Effect::AddCounters {
            on,
            counter,
            count: count.clone(),
        })
        .collect())
}
