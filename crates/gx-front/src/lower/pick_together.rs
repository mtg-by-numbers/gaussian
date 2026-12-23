//! `gx-front::lower::pick_together`: a player picks cards one after the
//! other and then all of them move at once (CR 608.2c, 608.2d, 603.2c).
//!
//! | Source | IR | CR |
//! |---|---|---|
//! | two or more `ChooseObjects { player: p, objects: p's graveyard Card set, count }` in a row, each later one with `Not(InSet(Selected(r)))` for every earlier pick, then `Move { Union[Selected(r), ..], d }` over exactly those picks | `Effect::ChooseCardsTogether` | 608.2c, 608.2d |
//!
//! Each pick is lowered as `m1_t15` lowers one pick and its move, so the zones,
//! counts and destinations are the same. A later pick that does not leave out
//! an earlier one, a move of other cards beside the picks, and any other set
//! are not this shape and keep their refusal (`Operation::ChooseObjects`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::lanes::m1_t15::{cards, effect_op, matched};
use super::lanes::m1_thisway::with;
use crate::json::Value;
use crate::lower::{Refusal, args, kind};
use gx_ir::effect::{ChooseCards, Effect};
use gx_ir::filter::{ObjSet, PlayerSet, Zone};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The result `v` names as `Selected(r)`.
fn selected(v: &Value) -> Option<i64> {
    (kind(v) == Some("Selected")).then(|| args(v).int())?
}

/// The result a filter leaves out: `Not(InSet(Selected(r)))`.
fn left_out(f: &Value) -> Option<i64> {
    let inner = args(f);
    (kind(f) == Some("Not") && kind(inner) == Some("InSet"))
        .then(|| selected(args(inner)))
        .flatten()
}

/// Instruction `ins` with its operation's member `k` replaced.
fn with_op(ins: &Value, k: &str, v: Value) -> Value {
    let a = args(ins);
    let op = field(a, "operation");
    let op = with(op, "args", with(args(op), k, v));
    with(ins, "args", with(a, "operation", op))
}

/// The set of a later pick without its "not one of the earlier picks" parts,
/// and those parts; `None` unless there is one for each of `earlier`.
fn stripped<'a>(objects: &'a Value, earlier: &[i64]) -> Option<(Value, Vec<&'a Value>)> {
    let zone = args(objects);
    let f = field(zone, "filter");
    if kind(objects) != Some("Zone") || kind(f) != Some("AllOf") {
        return None;
    }
    let (out, rest): (Vec<&Value>, Vec<&Value>) =
        args(f).arr()?.iter().partition(|x| left_out(x).is_some());
    let mut named: Vec<i64> = out.iter().filter_map(|x| left_out(x)).collect();
    named.sort_unstable();
    let mut want = earlier.to_vec();
    want.sort_unstable();
    if named != want {
        return None;
    }
    let left = match rest.as_slice() {
        [] => return None,
        [one] => (*one).clone(),
        many => with(
            f,
            "args",
            Value::Arr(many.iter().map(|x| (*x).clone()).collect()),
        ),
    };
    Some((with(objects, "args", with(zone, "filter", left)), out))
}

/// The run at `ins[at]`: how many instructions it uses and what it lowers to.
pub(crate) fn run(ins: &[Value], at: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    let picks: Vec<(i64, &Value)> = ins
        .get(at..)?
        .iter()
        .map_while(|i| match effect_op(i)? {
            (Some(r), "ChooseObjects", a) => Some((r, a)),
            _ => None,
        })
        .collect();
    if picks.len() < 2 {
        return None;
    }
    let mv = ins.get(at + picks.len())?;
    let (_, "Move", ma) = effect_op(mv)? else {
        return None;
    };
    let union = field(ma, "objects");
    let ids: Vec<i64> = picks.iter().map(|p| p.0).collect();
    let named: Option<Vec<i64>> = args(union).arr()?.iter().map(selected).collect();
    if kind(union) != Some("Union") || named? != ids {
        return None;
    }
    let mut out = Vec::with_capacity(picks.len());
    let mut dropped = vec![union];
    for (k, (r, a)) in picks.iter().enumerate() {
        let pick = &ins[at + k];
        let pick_copy = if k == 0 {
            pick.clone()
        } else {
            let (set, gone) = stripped(field(a, "objects"), &ids[..k])?;
            dropped.extend(gone);
            with_op(pick, "objects", set)
        };
        let sel = args(union).arr()?.get(k)?.clone();
        debug_assert_eq!(selected(&sel), Some(*r));
        let pair = [pick_copy, with_op(mv, "objects", sel)];
        let since = crate::fields::mark();
        let one = match cards(&matched(&pair, 0).filter(|p| p.cards)?) {
            Ok(Effect::ChooseCards(one)) => *one,
            Ok(_) => return None,
            Err(e) => return Some((picks.len() + 1, Err(e))),
        };
        crate::fields::read_rewritten(since, pick, &pair[0]);
        crate::fields::read_rewritten(since, mv, &pair[1]);
        out.push(one);
    }
    if !together(&out) {
        return None;
    }
    for v in dropped {
        crate::fields::consume(v, "CR 608.2c: the picks before, read as one list of picks");
    }
    Some((picks.len() + 1, Ok(Effect::ChooseCardsTogether(out))))
}

/// Whether every pick is one player's, among cards of their own graveyard, and
/// goes to the same place.
fn together(picks: &[ChooseCards]) -> bool {
    picks.iter().all(|p| {
        matches!(
            &p.set,
            ObjSet::Zone { zone: Zone::Graveyard, players: Some(PlayerSet::One(q)), .. } if *q == p.player
        ) && (p.player, p.to, p.tapped) == (picks[0].player, picks[0].to, picks[0].tapped)
    })
}
