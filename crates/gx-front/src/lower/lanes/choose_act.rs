//! `gx-front::lower::lanes::choose_act`: a player chooses `n` permanents they
//! control, then the choice moves, is destroyed, taps or untaps (CR 608.2d,
//! 609.3).
//!
//! | Instruction pair | Lowers to |
//! |---|---|
//! | `ChooseObjects { player: p, objects: battlefield Permanent set (p controls), count: AsManyAsCan n \| Exactly n }` then `Move \| Destroy \| SetTapped { Selected(r) }` | `Effect::ChooseAct { player: p, set (without the control conjunct), n, act }` |
//!
//! A second shape acts on the rest: `ChooseObjects` (or a `ForEachPlayer` of
//! `All` around one, each player choosing among what they control, CR 101.4)
//! then an act on a battlefield set that leaves out `Selected` (a `Not(InSet)`
//! or `Not(SameObject(Result))` conjunct) lowers to `Effect::ChooseRest`.
//!
//! A "greatest `P` among" conjunct (`Extreme`, highest, `P` a power, toughness or
//! mana value) reads as "`P` equals the greatest `P` of that set": the set's own
//! conjuncts and a compare against `Aggregate(Maximum)` of it, so the chooser
//! takes one of the tied (CR 608.2d). The lowest, and a set whose chooser is not
//! the one that controls it, keep their refusal.
//!
//! The set's `ControlledBy(One(p))` conjunct is taken out: the choice offers only
//! the chooser's own permanents. A set that does not say `p` controls them
//! refuses `shape:choose another player's permanents`; a later read of either
//! result (but for a "when you do" that names the act's result, which the
//! compiler decides, CR 603.12), a move onto the battlefield and a count that is not a constant keep
//! their refusals.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

mod each {
    // `gx-front::lower::lanes::choose_act::each`: for each player (or opponent),
    // one permanent is chosen, then every pick is acted on together (CR 608.2d,
    // 101.4, 800.4a).
    //
    // | Instruction pair | Lowers to |
    // |---|---|
    // | `ForEachPlayer` of `All` or `OpponentsOf(you)` around one `ChooseObjects` of one battlefield permanent (the loop's player chooses, or the controller does), then `Move \| Destroy \| SetTapped` of `Selected` | `Effect::ChooseEach` |
    //
    // The set's `ControlledBy(Bound)` conjunct of the loop is taken out (the
    // candidates are that player's permanents); one inside an `Aggregate` ("the
    // greatest power among creatures that player controls") stays, read at each
    // seat. The controller choosing among every player's permanents, another
    // count, a set of another zone and a later read of the picks keep their
    // refusals.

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
}

use super::Hooks;
use crate::json::Value;
use crate::lower::ability::destination;
use crate::lower::filter::{filter, player_ref, set};
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::effect::{
    ChooseAct, ChooseActKind, ChooseKinds, ChooseRest, Effect, KindsChooser, RestChooser,
};
use gx_ir::filter::ObjSet;

/// None: the pair is accepted through [`exempt`].
pub const KINDS: &[&str] = &[];

pub const HOOKS: Hooks = Hooks {
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The result of an instruction nobody reads.
const UNUSED: i64 = 4_294_967_295;
const MAX_N: i64 = 127;

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn empty(v: Option<&Value>) -> bool {
    v.is_none_or(|x| matches!(x, Value::Null) || x.arr().is_some_and(<[Value]>::is_empty))
}

fn effect_op(inst: &Value) -> Option<(i64, &str, &Value)> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = field(a, "operation");
    Some((a.get("result").and_then(Value::int)?, kind(op)?, args(op)))
}

fn count(v: &Value) -> Option<u8> {
    let [(k, n)] = v.obj()? else { return None };
    if k != "AsManyAsCan" && k != "Exactly" {
        return None;
    }
    let n = (kind(n) == Some("Constant")).then(|| args(n).int()).flatten()?;
    (1..=MAX_N).contains(&n).then_some(n as u8)
}

struct Pair<'a> {
    player: &'a Value,
    objects: &'a Value,
    n: u8,
    act_kind: &'a str,
    act: &'a Value,
    results: (i64, i64),
}

fn matched(ins: &[Value], at: usize) -> Option<Pair<'_>> {
    let (res, "ChooseObjects", ca) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let (r, act_kind, act) = effect_op(ins.get(at + 1)?)?;
    let sel = field(act, "objects");
    let objects = field(ca, "objects");
    let battlefield = kind(objects) == Some("Zone")
        && kind(args(objects)) == Some("Permanent")
        && field(field(args(objects), "scope"), "Shared").str() == Some("Battlefield");
    let sel_ok = kind(sel) == Some("Selected") && args(sel).int() == Some(res);
    let act_ok = match act_kind {
        "Move" => empty(act.get("qualifiers")),
        "Destroy" => true,
        "SetTapped" => matches!(act.get("tapped"), Some(Value::Bool(_))),
        _ => false,
    };
    (battlefield && sel_ok && act_ok && empty(ca.get("constraints"))).then_some(Pair {
        player: field(ca, "player"),
        objects,
        n: count(field(ca, "count"))?,
        act_kind,
        act,
        results: (r, res),
    })
}

/// Whether a node of `v` names result `r`: a selection, a transition or a
/// reflexive "when you do" of it. With `trigger_ok`, a reflexive trigger's own
/// `performed` does not count (CR 603.12: it reads that the act was done, the
/// compiler decides whether it was); what its body reads still does.
fn reads(v: &Value, r: i64, trigger_ok: bool) -> bool {
    if r == UNUSED {
        return false;
    }
    let hit = match kind(v) {
        Some("Selected") => args(v).int() == Some(r),
        Some("Transition" | "Result") => field(args(v), "result").int() == Some(r),
        Some("ReflexiveTrigger") => !trigger_ok && field(args(v), "performed").int() == Some(r),
        _ => false,
    };
    hit || match v {
        Value::Obj(m) => m.iter().any(|(_, x)| reads(x, r, trigger_ok)),
        Value::Arr(xs) => xs.iter().any(|x| reads(x, r, trigger_ok)),
        _ => false,
    }
}

/// `objects` with the conjuncts of its filter that `is` names taken out, or
/// `None` when the filter holds none.
fn strip(objects: &Value, is: impl Fn(&Value) -> bool) -> Option<Value> {
    let zone = args(objects);
    let f = field(zone, "filter");
    let rest: Vec<Value> = match kind(f) {
        Some("AllOf") => {
            let xs = args(f).arr()?;
            if !xs.iter().any(&is) {
                return None;
            }
            xs.iter().filter(|x| !is(x)).cloned().collect()
        }
        _ if is(f) => Vec::new(),
        _ => return None,
    };
    let node = |k: &str, a: Value| Value::Obj(vec![("kind".into(), Value::Str(k.into())), ("args".into(), a)]);
    let new = match rest.len() {
        0 => node("Any", Value::Null),
        1 => rest[0].clone(),
        _ => node("AllOf", Value::Arr(rest)),
    };
    let Value::Obj(kv) = zone else { return None };
    let kv = kv
        .iter()
        .map(|(k, x)| (k.clone(), if k == "filter" { new.clone() } else { x.clone() }))
        .collect();
    Some(node("Zone", Value::Obj(kv)))
}

/// Whether `x` is the conjunct `ControlledBy(One(chooser))`.
fn controls(x: &Value, chooser: &Value) -> bool {
    kind(x) == Some("ControlledBy") && kind(args(x)) == Some("One") && args(args(x)) == chooser
}

/// `objects` with the `ControlledBy(One(chooser))` conjunct taken out.
fn without_control(objects: &Value, chooser: &Value) -> Option<Value> {
    strip(objects, |x| controls(x, chooser))
}

/// Credits the player of each conjunct [`without_control`] took out of
/// `objects`: it names the chooser, so what lowering `chooser` read since
/// `since` is that player, read (#3536).
fn read_control(since: crate::fields::Mark, objects: &Value, chooser: &Value) {
    let f = field(args(objects), "filter");
    let xs = match kind(f) {
        Some("AllOf") => args(f).arr().unwrap_or(&[]),
        _ => std::slice::from_ref(f),
    };
    for x in xs.iter().filter(|x| controls(x, chooser)) {
        crate::fields::read_rewritten(since, args(args(x)), chooser);
    }
}

fn node(k: &str, a: Value) -> Value {
    Value::Obj(vec![("kind".into(), Value::Str(k.into())), ("args".into(), a)])
}

/// `objects` with a "greatest `P` among" conjunct (`Extreme`, highest) read as
/// the members of its set whose `P` equals the greatest `P` of that set
/// (CR 608.2d: the chooser takes one of the tied ones): the set's conjuncts and
/// `P == Aggregate(Maximum, P, set)`. `None` when no conjunct is one.
fn superlative(objects: &Value) -> Option<Value> {
    let is_extreme = |x: &Value| kind(x) == Some("Extreme");
    let f = field(args(objects), "filter");
    let mut conj: Vec<Value> = match kind(f) {
        Some("AllOf") => args(f).arr()?.to_vec(),
        _ => vec![f.clone()],
    };
    let at = conj.iter().position(is_extreme)?;
    let x = args(&conj.remove(at)).clone();
    let among = field(&x, "among");
    let prop = field(&x, "property");
    if !matches!(field(&x, "highest"), Value::Bool(true))
        || !matches!(prop.str(), Some("Power" | "Toughness" | "ManaValue"))
        || !battlefield(among)
        || conj.iter().any(is_extreme)
    {
        return None;
    }
    let inner = field(args(among), "filter");
    match kind(inner) {
        Some("AllOf") => conj.extend(args(inner).arr()?.iter().cloned()),
        _ => conj.push(inner.clone()),
    }
    let obj = |k: &str, v: Value| (k.to_owned(), v);
    let max = node(
        "Aggregate",
        Value::Obj(vec![
            obj("aggregation", Value::Str("Maximum".into())),
            obj("objects", among.clone()),
            obj("property", prop.clone()),
        ]),
    );
    let test = node(
        "Compare",
        Value::Obj(vec![obj("comparison", Value::Str("Equal".into())), obj("value", max)]),
    );
    // Test-only wrong compile (docs/hld/16-scenarios.md, "Oracle faces"): the
    // greatest value is not read, every member of the set is offered.
    if !crate::toggle::on("choose-act-greatest-ignored") {
        conj.push(node(
            "Property",
            Value::Obj(vec![obj("property", prop.clone()), obj("test", test)]),
        ));
    }
    let Value::Obj(kv) = args(objects) else { return None };
    let kv = kv
        .iter()
        .map(|(k, v)| (k.clone(), if k == "filter" { node("AllOf", Value::Arr(conj.clone())) } else { v.clone() }))
        .collect();
    Some(node("Zone", Value::Obj(kv)))
}

/// Whether any filter node of `v` is a `ControlledBy`.
fn has_control(v: &Value) -> bool {
    // The set an `Aggregate` reads is its own: "among permanents they control"
    // names whose permanents are measured, not whose the choice offers.
    kind(v) == Some("ControlledBy")
        || (kind(v) != Some("Aggregate")
            && match v {
            Value::Obj(m) => m.iter().any(|(_, x)| has_control(x)),
            Value::Arr(xs) => xs.iter().any(has_control),
            _ => false,
        })
}

fn lower(p: &Pair<'_>, tail: &[Value]) -> Result<Effect, Refusal> {
    if tail.iter().any(|x| reads(x, p.results.0, true) || reads(x, p.results.1, false)) {
        return Err(shape("choose act result read"));
    }
    let since = crate::fields::mark();
    let player = player_ref(p.player)?;
    let refused = || shape("choose another player's permanents");
    let objects = superlative(p.objects);
    let stripped = without_control(objects.as_ref().unwrap_or(p.objects), p.player).ok_or_else(refused)?;
    read_control(since, p.objects, p.player);
    if has_control(&stripped) {
        return Err(refused());
    }
    let act = act_kind(p.act_kind, p.act)?;
    let set = set(&stripped)?;
    if !matches!(set, ObjSet::Zone { players: None, .. }) {
        return Err(shape("choose objects set"));
    }
    Ok(Effect::ChooseAct(Box::new(ChooseAct {
        player,
        set,
        n: p.n,
        act,
    })))
}

/// What the act `act` of kind `k` does to the permanents it names.
fn act_kind(k: &str, act: &Value) -> Result<ChooseActKind, Refusal> {
    Ok(match k {
        "Move" => {
            let dest = field(act, "destination");
            if dest.get("Battlefield").is_some() {
                return Err(shape("choose act onto the battlefield"));
            }
            ChooseActKind::Move(destination(dest)?)
        }
        "Destroy" if matches!(act.get("regeneration"), Some(Value::Bool(false))) => {
            ChooseActKind::DestroyNoRegen
        }
        "Destroy" => ChooseActKind::Destroy,
        _ => match act.get("tapped") {
            Some(Value::Bool(true)) => ChooseActKind::Tap,
            _ => ChooseActKind::Untap,
        },
    })
}

/// The effect the pair at `ins[at]` lowers to and the instructions it uses.
pub(crate) fn pair(ins: &[Value], at: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    if let Some(k) = matched_kinds(ins, at) {
        return Some((2, lower_kinds(&k, &ins[at + 2..])));
    }
    if let Some(r) = matched_rest(ins, at) {
        return Some((2, lower_rest(&r, &ins[at + 2..])));
    }
    if let Some(e) = each::matched(ins, at) {
        return Some((2, each::lower(&e, &ins[at + 2..])));
    }
    let p = matched(ins, at)?;
    Some((2, lower(&p, &ins[at + 2..])))
}

/// A choice and an act on the rest of a set (module docs).
struct Rest<'a> {
    player: &'a Value,
    each: bool,
    objects: &'a Value,
    n: u8,
    up_to: bool,
    act_kind: &'a str,
    act: &'a Value,
    res: i64,
    /// The act's set without the leave-out conjunct.
    rest: Value,
}

/// "up to n" (`true`), "as many as can" or "exactly n".
fn count_up(v: &Value) -> Option<(u8, bool)> {
    let [(k, x)] = v.obj()? else { return None };
    if k != "UpTo" {
        return count(v).map(|n| (n, false));
    }
    let n = (kind(x) == Some("Constant")).then(|| args(x).int()).flatten()?;
    (1..=MAX_N).contains(&n).then_some((n as u8, true))
}

fn battlefield(objects: &Value) -> bool {
    kind(objects) == Some("Zone")
        && kind(args(objects)) == Some("Permanent")
        && field(field(args(objects), "scope"), "Shared").str() == Some("Battlefield")
}

/// Whether `x` is "not the chosen ones" of result `res`: `Not(InSet(Selected))`
/// or `Not(SameObject(Result))`.
fn leaves_out(x: &Value, res: i64) -> bool {
    if kind(x) != Some("Not") {
        return false;
    }
    let inner = args(x);
    match kind(inner) {
        Some("InSet") => kind(args(inner)) == Some("Selected") && args(args(inner)).int() == Some(res),
        Some("SameObject") => {
            kind(args(inner)) == Some("Result") && field(args(args(inner)), "result").int() == Some(res)
        }
        _ => false,
    }
}

fn matched_rest(ins: &[Value], at: usize) -> Option<Rest<'_>> {
    let first = ins.get(at)?;
    let (each, choose) = if kind(first) == Some("ForEachPlayer") {
        let a = args(first);
        let body = field(field(a, "body"), "instructions").arr()?;
        let ok = kind(field(a, "players")) == Some("All")
            && field(a, "starting_with").is_null()
            && !matches!(a.get("in_chosen_direction"), Some(Value::Bool(true)))
            && body.len() == 1;
        (ok.then_some(true)?, body.first()?)
    } else {
        (false, first)
    };
    let (res, "ChooseObjects", ca) = effect_op(choose)? else {
        return None;
    };
    let (_, act_kind, act) = effect_op(ins.get(at + 1)?)?;
    let objects = field(ca, "objects");
    let target = field(act, "objects");
    let act_ok = match act_kind {
        "Move" => empty(act.get("qualifiers")),
        "Destroy" => true,
        "SetTapped" => matches!(act.get("tapped"), Some(Value::Bool(_))),
        _ => false,
    };
    if !(battlefield(objects) && battlefield(target) && act_ok && empty(ca.get("constraints"))) {
        return None;
    }
    let rest = strip(target, |x| leaves_out(x, res))?;
    let (n, up_to) = count_up(field(ca, "count"))?;
    Some(Rest {
        player: field(ca, "player"),
        each,
        objects,
        n,
        up_to,
        act_kind,
        act,
        res,
        rest,
    })
}

fn lower_rest(r: &Rest<'_>, tail: &[Value]) -> Result<Effect, Refusal> {
    if tail.iter().any(|x| reads(x, r.res, false)) || reads(&r.rest, r.res, false) {
        return Err(shape("choose rest result read"));
    }
    let refused = || shape("choose another player's permanents");
    let you = r.player.get("kind").is_some_and(|k| k.str() == Some("AbilityController"));
    let (chooser, pick) = match (r.each, without_control(r.objects, r.player)) {
        // Each player: the loop's own player is the chooser.
        (true, Some(p)) if kind(r.player) == Some("Bound") => (RestChooser::EachControls, p),
        (true, _) => return Err(refused()),
        (false, Some(p)) => {
            let since = crate::fields::mark();
            let who = player_ref(r.player)?;
            read_control(since, r.objects, r.player);
            (RestChooser::Controls(who), p)
        }
        (false, None) if you && !has_control(r.objects) => {
            if !r.up_to {
                return Err(shape("choose rest of any controller, not up to"));
            }
            (RestChooser::Any, r.objects.clone())
        }
        (false, None) => return Err(refused()),
    };
    if has_control(&pick) && chooser != RestChooser::Any {
        return Err(refused());
    }
    let act = act_kind(r.act_kind, r.act)?;
    let (pick, rest) = (set(&pick)?, set(&r.rest)?);
    for s in [&pick, &rest] {
        if !matches!(s, ObjSet::Zone { players: None, .. }) {
            return Err(shape("choose objects set"));
        }
    }
    Ok(Effect::ChooseRest(Box::new(ChooseRest {
        chooser,
        pick,
        rest,
        n: r.n,
        up_to: r.up_to,
        act,
    })))
}

/// Whether the kind `k` is lowered here inside ability `a`: every
/// `ChooseObjects` is a pair [`pair`] takes.
fn exempt(a: &Value, k: &str) -> bool {
    match k {
        "Operation::ChooseObjects" => all_paired(a),
        // The constraint and the "not picked" set belong to a kinds pair.
        "SelectionConstraint::OneForEach" | "ObjectSet::Unselected" => {
            all_paired(a) && has_kinds(a)
        }
        _ => false,
    }
}

fn has_kinds(v: &Value) -> bool {
    if let Some(xs) = v.arr() {
        return (0..xs.len()).any(|i| matched_kinds(xs, i).is_some()) || xs.iter().any(has_kinds);
    }
    v.obj().is_some_and(|kv| kv.iter().any(|(_, x)| has_kinds(x)))
}

fn all_paired(v: &Value) -> bool {
    if let Some(xs) = v.arr() {
        let mut i = 0;
        while i < xs.len() {
            if matched_kinds(xs, i).is_some() || matched_rest(xs, i).is_some() || each::matched(xs, i).is_some() {
                i += 2;
                continue;
            }
            if matches!(effect_op(&xs[i]), Some((_, "ChooseObjects", _))) {
                if matched(xs, i).is_none() {
                    return false;
                }
                i += 2;
                continue;
            }
            if !all_paired(&xs[i]) {
                return false;
            }
            i += 1;
        }
        return true;
    }
    v.obj().is_none_or(|kv| kv.iter().all(|(_, x)| all_paired(x)))
}

/// What a `ChooseKinds` pair acts on and who chooses (module docs).
enum KindsMode<'a> {
    /// Each player (or controller for each) picks, and every other permanent of
    /// `named` (or `pick`) is sacrificed.
    Rest {
        each_controls: bool,
        binding: i64,
        named: Option<&'a Value>,
    },
    /// Each player picks among their own permanents, and the picks themselves
    /// are acted on.
    EachPicked {
        binding: i64,
        act_kind: &'a str,
        act: &'a Value,
    },
    /// One player picks among their own permanents, and the picks themselves
    /// are acted on.
    OnePicked {
        player: &'a Value,
        act_kind: &'a str,
        act: &'a Value,
    },
}

/// One permanent per kind is picked, and either the picks or the rest are acted on.
struct Kinds<'a> {
    mode: KindsMode<'a>,
    kinds: &'a [Value],
    up_to: bool,
    objects: &'a Value,
    res: i64,
}

fn bound_control(binding: i64) -> impl Fn(&Value) -> bool {
    move |x| {
        kind(x) == Some("ControlledBy")
            && kind(args(x)) == Some("One")
            && kind(args(args(x))) == Some("Bound")
            && args(args(args(x))).int() == Some(binding)
    }
}

/// The `OneForEach` filter list on a `ChooseObjects` payload `ca`, when its
/// count matches the list's length.
fn one_for_each(ca: &Value) -> Option<(&[Value], bool)> {
    let [cons] = field(ca, "constraints").arr()? else {
        return None;
    };
    let [(name, list)] = cons.obj()? else {
        return None;
    };
    let kinds = (name == "OneForEach").then(|| list.arr()).flatten()?;
    let (n, up_to) = count_up(field(ca, "count"))?;
    (usize::from(n) == kinds.len()).then_some((kinds, up_to))
}

/// Whether an action on `Selected` picks is one `ChooseKinds` compiles.
fn picked_act_ok(act_kind: &str, act: &Value, sac_players_ok: bool) -> bool {
    match act_kind {
        "Sacrifice" => field(act, "choose").is_null() && sac_players_ok,
        "Move" => empty(act.get("qualifiers")),
        "Destroy" => true,
        "SetTapped" => matches!(act.get("tapped"), Some(Value::Bool(_))),
        _ => false,
    }
}

fn matched_kinds(ins: &[Value], at: usize) -> Option<Kinds<'_>> {
    let first = ins.get(at)?;
    let (_, act_kind, act) = effect_op(ins.get(at + 1)?)?;
    if kind(first) == Some("ForEachPlayer") {
        matched_kinds_each(args(first), act_kind, act)
    } else {
        matched_kinds_one(first, act_kind, act)
    }
}

fn matched_kinds_each<'a>(a: &'a Value, act_kind: &'a str, act: &'a Value) -> Option<Kinds<'a>> {
    let body = field(field(a, "body"), "instructions").arr()?;
    let ok = kind(field(a, "players")) == Some("All")
        && field(a, "starting_with").is_null()
        && !matches!(a.get("in_chosen_direction"), Some(Value::Bool(true)))
        && body.len() == 1;
    let (res, "ChooseObjects", ca) = effect_op(body.first().filter(|_| ok)?)? else {
        return None;
    };
    let binding = a.get("binding").and_then(Value::int)?;
    let (kinds, up_to) = one_for_each(ca)?;
    let objects = field(ca, "objects");
    if !battlefield(objects) {
        return None;
    }
    let target = field(act, "objects");
    let who = field(ca, "player");
    let bound_who = kind(who) == Some("Bound") && args(who).int() == Some(binding);
    // Each player picks among their own and the picked permanents are acted on.
    if bound_who && kind(target) == Some("Selected") && args(target).int() == Some(res) {
        let sac_all = kind(field(act, "players")) == Some("All");
        return picked_act_ok(act_kind, act, sac_all).then_some(Kinds {
            mode: KindsMode::EachPicked { binding, act_kind, act },
            kinds,
            up_to,
            objects,
            res,
        });
    }
    if act_kind != "Sacrifice"
        || !field(act, "choose").is_null()
        || kind(field(act, "players")) != Some("All")
    {
        return None;
    }
    let named = (kind(target) != Some("Unselected") || args(target).int() != Some(res))
        .then_some(target);
    let each_controls = match kind(who) {
        Some("Bound") => args(who).int() == Some(binding),
        Some("AbilityController") => false,
        _ => return None,
    };
    named.is_none_or(battlefield).then_some(Kinds {
        mode: KindsMode::Rest { each_controls, binding, named },
        kinds,
        up_to,
        objects,
        res,
    })
}

fn matched_kinds_one<'a>(first: &'a Value, act_kind: &'a str, act: &'a Value) -> Option<Kinds<'a>> {
    let (res, "ChooseObjects", ca) = effect_op(first)? else {
        return None;
    };
    let (kinds, up_to) = one_for_each(ca)?;
    let objects = field(ca, "objects");
    let target = field(act, "objects");
    if !battlefield(objects) || kind(target) != Some("Selected") || args(target).int() != Some(res)
    {
        return None;
    }
    let player = field(ca, "player");
    let players = field(act, "players");
    let sac_one = kind(players) == Some("One") && args(players) == player;
    picked_act_ok(act_kind, act, sac_one).then_some(Kinds {
        mode: KindsMode::OnePicked { player, act_kind, act },
        kinds,
        up_to,
        objects,
        res,
    })
}

fn lower_kinds(k: &Kinds<'_>, tail: &[Value]) -> Result<Effect, Refusal> {
    if tail.iter().any(|x| reads(x, k.res, false)) {
        return Err(shape("choose kinds result read"));
    }
    let refused = || shape("choose another player's permanents");
    let kinds = k.kinds.iter().map(filter).collect::<Result<Vec<_>, _>>()?;
    let (chooser, pick, rest, act) = match k.mode {
        KindsMode::Rest { each_controls, binding, named } => {
            let pick = strip(k.objects, bound_control(binding)).ok_or_else(refused)?;
            if has_control(&pick) {
                return Err(refused());
            }
            let rest = match named {
                None => pick.clone(),
                Some(t) => strip(t, |x| leaves_out(x, k.res)).ok_or_else(|| shape("choose kinds rest"))?,
            };
            let (pick, rest) = (set(&pick)?, set(&rest)?);
            let chooser = if each_controls { KindsChooser::EachControls } else { KindsChooser::ForEachPlayer };
            (chooser, pick, Some(rest), ChooseActKind::Sacrifice)
        }
        KindsMode::EachPicked { binding, act_kind: ak, act } => {
            let pick = strip(k.objects, bound_control(binding)).ok_or_else(refused)?;
            if has_control(&pick) {
                return Err(refused());
            }
            let act = if ak == "Sacrifice" { ChooseActKind::Sacrifice } else { act_kind(ak, act)? };
            (KindsChooser::EachControls, set(&pick)?, None, act)
        }
        KindsMode::OnePicked { player, act_kind: ak, act } => {
            let since = crate::fields::mark();
            let who = player_ref(player)?;
            let pick = without_control(k.objects, player).ok_or_else(refused)?;
            read_control(since, k.objects, player);
            if has_control(&pick) {
                return Err(refused());
            }
            let act = if ak == "Sacrifice" {
                crate::fields::read_rewritten(since, args(field(act, "players")), player);
                ChooseActKind::Sacrifice
            } else {
                act_kind(ak, act)?
            };
            (KindsChooser::Controls(who), set(&pick)?, None, act)
        }
    };
    for s in std::iter::once(&pick).chain(rest.as_ref()) {
        if !matches!(s, ObjSet::Zone { players: None, .. }) {
            return Err(shape("choose objects set"));
        }
    }
    Ok(Effect::ChooseKinds(Box::new(ChooseKinds {
        chooser,
        kinds,
        pick,
        rest,
        up_to: k.up_to,
        act,
    })))
}
