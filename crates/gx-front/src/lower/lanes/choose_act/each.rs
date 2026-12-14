//! `gx-front::lower::lanes::choose_act::each`: for each player (or opponent),
//! one permanent is chosen, then every pick is acted on together (CR 608.2d,
//! 101.4, 800.4a).
//!
//! | Instruction pair | Lowers to |
//! |---|---|
//! | `ForEachPlayer` of `All` or `OpponentsOf(you)` around one `ChooseObjects` of one battlefield permanent (the loop's player chooses, or the controller does), then `Move \| Destroy \| SetTapped` of `Selected` | `Effect::ChooseEach` |
//!
//! The set's `ControlledBy(Bound)` conjunct of the loop is taken out (the
//! candidates are that player's permanents); one inside an `Aggregate` ("the
//! greatest power among creatures that player controls") stays, read at each
//! seat. The controller choosing among every player's permanents, another
//! count, a set of another zone and a later read of the picks keep their
//! refusals.

use super::{
    UNUSED, act_kind, args, battlefield, bound_control, count, effect_op, empty, field, has_control,
    kind, reads, strip,
};
use crate::json::Value;
use crate::lower::filter::set;
use crate::lower::{Refusal, shape};
use gx_ir::effect::{ChooseEach, EachChooser, EachSeats, Effect};
use gx_ir::filter::ObjSet;

pub(super) struct Each<'a> {
    seats: EachSeats,
    chooser: EachChooser,
    binding: i64,
    objects: &'a Value,
    res: i64,
    act_kind: &'a str,
    act: &'a Value,
}

pub(super) fn matched(ins: &[Value], at: usize) -> Option<Each<'_>> {
    let first = ins.get(at)?;
    if kind(first) != Some("ForEachPlayer") {
        return None;
    }
    let a = args(first);
    let body = field(field(a, "body"), "instructions").arr()?;
    let players = field(a, "players");
    let seats = match kind(players) {
        Some("All") => EachSeats::All,
        Some("OpponentsOf") if kind(args(players)) == Some("AbilityController") => EachSeats::Opponents,
        _ => return None,
    };
    if !field(a, "starting_with").is_null() || matches!(a.get("in_chosen_direction"), Some(Value::Bool(true))) {
        return None;
    }
    let [choose] = body else { return None };
    let (res, "ChooseObjects", ca) = effect_op(choose)? else {
        return None;
    };
    let binding = a.get("binding").and_then(Value::int)?;
    let (act_kind, act) = {
        let (_, k, x) = effect_op(ins.get(at + 1)?)?;
        (k, x)
    };
    let sel = field(act, "objects");
    let act_ok = match act_kind {
        "Move" => empty(act.get("qualifiers")),
        "Destroy" => true,
        "SetTapped" => matches!(act.get("tapped"), Some(Value::Bool(_))),
        _ => false,
    };
    let who = field(ca, "player");
    let chooser = match kind(who) {
        Some("Bound") if args(who).int() == Some(binding) => EachChooser::Seat,
        Some("AbilityController") => EachChooser::Controller,
        _ => return None,
    };
    let objects = field(ca, "objects");
    (battlefield(objects)
        && kind(sel) == Some("Selected")
        && args(sel).int() == Some(res)
        && act_ok
        && empty(ca.get("constraints"))
        && count(field(ca, "count")) == Some(1))
    .then_some(Each { seats, chooser, binding, objects, res, act_kind, act })
}

pub(super) fn lower(e: &Each<'_>, tail: &[Value]) -> Result<Effect, Refusal> {
    if e.res != UNUSED && tail.iter().any(|x| reads(x, e.res, false)) {
        return Err(shape("choose each result read"));
    }
    if e.chooser == EachChooser::Controller && e.seats == EachSeats::All {
        return Err(shape("choose each controller over every player"));
    }
    let refused = || shape("choose another player's permanents");
    let pick = strip(e.objects, bound_control(e.binding)).ok_or_else(refused)?;
    if has_control(&pick) {
        return Err(refused());
    }
    let set = set(&pick)?;
    if !matches!(set, ObjSet::Zone { players: None, .. }) {
        return Err(shape("choose objects set"));
    }
    Ok(Effect::ChooseEach(Box::new(ChooseEach {
        seats: e.seats,
        chooser: e.chooser,
        binding: u8::try_from(e.binding).map_err(|_| shape("choose each binding"))?,
        set,
        act: act_kind(e.act_kind, e.act)?,
    })))
}
