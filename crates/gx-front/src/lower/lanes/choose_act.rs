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
//! or `Not(SameObject(Result))` conjunct), or that is `Unselected`, lowers to
//! `Effect::ChooseRest`. So does `SacrificeAllBut n` in such a loop: each player
//! keeps `n` of their choice (CR 701.21a, 101.4). Where each player chooses, `n` may be the
//! greatest or least of a number among all players: it is the same for each of them.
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
use super::m1_thisway::with;
use crate::json::Value;
use crate::lower::ability::destination;
use crate::lower::filter::{filter, number, player_ref, set};
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::effect::{
    ChooseAct, ChooseActKind, ChooseKinds, ChooseRest, Effect, KindsChooser, RestChooser,
};
use gx_ir::filter::ObjSet;

pub const HOOKS: Hooks = Hooks::NONE;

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
        "Sacrifice" | "SacrificeAllBut" => ChooseActKind::Sacrifice,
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
        return Some((r.used, lower_rest(&r, &ins[at + r.used..])));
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
    n: &'a Value,
    up_to: bool,
    act_kind: &'a str,
    act: &'a Value,
    res: i64,
    /// The act's set without the leave-out conjunct.
    rest: Value,
    /// The instructions the choice and the act take: one for "all but `n`".
    used: usize,
}

/// "up to n" (`true`), "as many as can" or "exactly n".
fn count_up(v: &Value, each: bool) -> Option<(&Value, bool)> {
    let [(k, n)] = v.obj()? else { return None };
    let up = k == "UpTo";
    ((up || k == "AsManyAsCan" || k == "Exactly") && keepable(n, each && !up)).then_some((n, up))
}

/// Whether `n` is a number of permanents to choose: one from 1 to [`MAX_N`], or for `each` player
/// the greatest or least of a number among all players.
fn keepable(n: &Value, each: bool) -> bool {
    match kind(n) {
        Some("Constant") => args(n).int().is_some_and(|n| (1..=MAX_N).contains(&n)),
        Some("AmongPlayers") => each && kind(field(args(n), "players")) == Some("All"),
        _ => false,
    }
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
            let a = args(args(inner));
            kind(args(inner)) == Some("Result")
                && field(a, "result").int() == Some(res)
                && field(a, "index").int() == Some(0)
                && crate::lower::before(a) == Some(false)
        }
        _ => false,
    }
}

fn matched_rest(ins: &[Value], at: usize) -> Option<Rest<'_>> {
    let first = ins.get(at)?;
    let (binding, choose) = if kind(first) == Some("ForEachPlayer") {
        let a = args(first);
        let body = field(field(a, "body"), "instructions").arr()?;
        let ok = kind(field(a, "players")) == Some("All")
            && field(a, "starting_with").is_null()
            && !matches!(a.get("in_chosen_direction"), Some(Value::Bool(true)))
            && body.len() == 1;
        (ok.then(|| field(a, "binding"))?, body.first()?)
    } else {
        (&Value::Null, first)
    };
    let each = !binding.is_null();
    let (res, op, ca) = effect_op(choose)?;
    if op == "SacrificeAllBut" && each {
        return all_but(binding, ca);
    }
    if op != "ChooseObjects" {
        return None;
    }
    let (_, act_kind, act) = effect_op(ins.get(at + 1)?)?;
    let objects = field(ca, "objects");
    let target = field(act, "objects");
    let act_ok = match act_kind {
        "Move" => empty(act.get("qualifiers")),
        "Destroy" => true,
        "SetTapped" => matches!(act.get("tapped"), Some(Value::Bool(_))),
        "Sacrifice" => each && field(act, "choose").is_null() && kind(field(act, "players")) == Some("All"),
        _ => false,
    };
    if !(battlefield(objects) && act_ok && empty(ca.get("constraints"))) {
        return None;
    }
    let unpicked = kind(target) == Some("Unselected") && args(target).int() == Some(res);
    let rest = if unpicked {
        without_control(objects, field(ca, "player"))?
    } else {
        strip(Some(target).filter(|t| battlefield(t))?, |x| leaves_out(x, res))?
    };
    let (n, up_to) = count_up(field(ca, "count"), each)?;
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
        used: 2,
    })
}

/// The sacrifice of every permanent of a set but the ones each player keeps: the operation `a` in
/// a loop of the players bound by `binding`.
fn all_but<'a>(binding: &Value, a: &'a Value) -> Option<Rest<'a>> {
    let (players, keep, objects) = (field(a, "players"), field(a, "keep"), field(a, "objects"));
    let player = Some(args(players)).filter(|p| kind(players) == Some("One") && args(p) == binding)?;
    let own = battlefield(objects) && !has_control(objects) && keepable(keep, true);
    own.then(|| Rest {
        player,
        each: true,
        objects,
        n: keep,
        up_to: false,
        act_kind: "SacrificeAllBut",
        act: a,
        res: UNUSED,
        rest: objects.clone(),
        used: 1,
    })
}

fn lower_rest(r: &Rest<'_>, tail: &[Value]) -> Result<Effect, Refusal> {
    if tail.iter().any(|x| reads(x, r.res, false)) || reads(&r.rest, r.res, false) {
        return Err(shape("choose rest result read"));
    }
    let refused = || shape("choose another player's permanents");
    let you = r.player.get("kind").is_some_and(|k| k.str() == Some("AbilityController"));
    let (chooser, pick) = match (r.each, without_control(r.objects, r.player)) {
        (true, None) if r.used == 1 && kind(r.player) == Some("Bound") => {
            (RestChooser::EachControls, r.objects.clone())
        }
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
        n: number(r.n)?,
        up_to: r.up_to,
        act,
    })))
}

/// One permanent of each kind is picked: each player sacrifices the rest, or the
/// controller sacrifices the picks (module docs).
struct Kinds<'a> {
    chooser: KindsChooser,
    kinds: &'a [Value],
    up_to: bool,
    objects: &'a Value,
    /// The sacrificed set: `None` for the unpicked candidates themselves.
    named: Option<&'a Value>,
    res: i64,
    /// The loop's binding; `None` for a choice of the controller alone.
    binding: Option<i64>,
}

fn bound_control(binding: i64) -> impl Fn(&Value) -> bool {
    move |x| {
        kind(x) == Some("ControlledBy")
            && kind(args(x)) == Some("One")
            && kind(args(args(x))) == Some("Bound")
            && args(args(args(x))).int() == Some(binding)
    }
}

fn matched_kinds(ins: &[Value], at: usize) -> Option<Kinds<'_>> {
    let first = ins.get(at)?;
    let (choose, binding) = if kind(first) == Some("ForEachPlayer") {
        let a = args(first);
        let body = field(field(a, "body"), "instructions").arr()?;
        let ok = kind(field(a, "players")) == Some("All")
            && field(a, "starting_with").is_null()
            && !matches!(a.get("in_chosen_direction"), Some(Value::Bool(true)))
            && body.len() == 1;
        (body.first().filter(|_| ok)?, Some(a.get("binding").and_then(Value::int)?))
    } else {
        (first, None)
    };
    let (res, "ChooseObjects", ca) = effect_op(choose)? else {
        return None;
    };
    let [cons] = field(ca, "constraints").arr()? else {
        return None;
    };
    let [(name, list)] = cons.obj()? else {
        return None;
    };
    let kinds = (name == "OneForEach").then(|| list.arr()).flatten()?;
    let (n, up_to) = count_up(field(ca, "count"), false)?;
    let (_, "Sacrifice", sac) = effect_op(ins.get(at + 1)?)? else {
        return None;
    };
    let (objects, target) = (field(ca, "objects"), field(sac, "objects"));
    let whole = field(sac, "choose").is_null() && battlefield(objects) && args(n).int() == i64::try_from(kinds.len()).ok();
    let Some(loops) = binding else {
        // "Sacrifice a creature, an artifact, and a land": the picks themselves go.
        let you = |v: &Value| kind(v) == Some("AbilityController");
        let players = field(sac, "players");
        let picks = kind(target) == Some("Selected") && args(target).int() == Some(res);
        let mine = you(field(ca, "player")) && kind(players) == Some("One") && you(args(players));
        return (whole && picks && mine && !up_to)
            .then_some(Kinds { chooser: KindsChooser::You, kinds, up_to, objects, named: None, res, binding });
    };
    let named = if kind(target) == Some("Unselected") && args(target).int() == Some(res) {
        None
    } else {
        Some(target)
    };
    let chooser = match kind(field(ca, "player")) {
        Some("Bound") if args(field(ca, "player")).int() == Some(loops) => KindsChooser::EachControls,
        Some("Bound" | "AbilityController") => KindsChooser::ForEachPlayer,
        _ => return None,
    };
    (whole && kind(field(sac, "players")) == Some("All") && named.is_none_or(battlefield))
        .then_some(Kinds { chooser, kinds, up_to, objects, named, res, binding })
}

/// `ChooseObjects { OneForEach(kinds), UpTo(kinds) }` and the `Move` of what was chosen: up to one card
/// for each of the kinds, by you, among what an earlier instruction moved, and the move of the
/// picks. One card is picked for one kind, so it is a "you may" for each kind in turn, the later
/// among what is left there (CR 608.2c, 608.2d). `None` for any other body.
pub(super) fn one_for_each(ins: &[Value]) -> Option<Vec<Value>> {
    let at = ins.iter().position(|x| matches!(effect_op(x), Some((_, "ChooseObjects", _))))?;
    let (res, _, ca) = effect_op(&ins[at])?;
    let [cons] = field(ca, "constraints").arr()? else {
        return None;
    };
    let kinds = cons.get("OneForEach")?.arr()?;
    let (_, "Move", act) = effect_op(ins.get(at + 1)?)? else {
        return None;
    };
    let picks = field(act, "objects");
    let among = field(ca, "objects");
    let ok = count_up(field(ca, "count"), false)
        .is_some_and(|(n, up)| up && args(n).int() == i64::try_from(kinds.len()).ok())
        && kind(field(ca, "player")) == Some("AbilityController")
        && kind(among) == Some("Transition")
        && kind(picks) == Some("Selected")
        && args(picks).int() == Some(res)
        && !ins[at + 2..].iter().any(|x| reads(x, res, false));
    if !ok {
        return None;
    }
    let obj = |m: Vec<(&str, Value)>| Value::Obj(m.into_iter().map(|(k, v)| (k.into(), v)).collect());
    let set = |inst: &Value, r: i64, a: Value| {
        let op = with(field(args(inst), "operation"), "args", a);
        with(inst, "args", with(&with(args(inst), "operation", op), "result", Value::Int(r)))
    };
    let mut out = ins[..at].to_vec();
    for (k, f) in (0i64..).zip(kinds) {
        // Result numbers no instruction of the release has.
        let (picked, moved) = (-2 * k - 1, -2 * k - 2);
        let left = node("Matching", obj(vec![("filter", f.clone()), ("objects", among.clone())]));
        let one = obj(vec![("Exactly", node("Constant", Value::Int(1)))]);
        let choice = with(&with(ca, "constraints", Value::Arr(Vec::new())), "count", one);
        let steps = vec![
            set(&ins[at], picked, with(&choice, "objects", left)),
            set(&ins[at + 1], moved, with(act, "objects", node("Selected", Value::Int(picked)))),
        ];
        out.push(node(
            "Optional",
            obj(vec![
                ("body", obj(vec![("instructions", Value::Arr(steps))])),
                ("decider", field(ca, "player").clone()),
            ]),
        ));
    }
    out.extend(ins[at + 2..].iter().cloned());
    Some(out)
}

fn lower_kinds(k: &Kinds<'_>, tail: &[Value]) -> Result<Effect, Refusal> {
    if tail.iter().any(|x| reads(x, k.res, false)) {
        return Err(shape("choose kinds result read"));
    }
    let refused = || shape("choose another player's permanents");
    let pick = match k.binding {
        Some(b) => strip(k.objects, bound_control(b)),
        None => {
            let you = Value::Obj(vec![("kind".into(), Value::Str("AbilityController".into()))]);
            without_control(k.objects, &you)
        }
    };
    let pick = pick.ok_or_else(refused)?;
    if has_control(&pick) {
        return Err(refused());
    }
    let rest = match k.named {
        None => pick.clone(),
        Some(t) => strip(t, |x| leaves_out(x, k.res)).ok_or_else(|| shape("choose kinds rest"))?,
    };
    let kinds = k.kinds.iter().map(filter).collect::<Result<Vec<_>, _>>()?;
    let (pick, rest) = (set(&pick)?, set(&rest)?);
    for s in [&pick, &rest] {
        if !matches!(s, ObjSet::Zone { players: None, .. }) {
            return Err(shape("choose objects set"));
        }
    }
    Ok(Effect::ChooseKinds(Box::new(ChooseKinds {
        chooser: k.chooser,
        kinds,
        pick,
        rest,
        up_to: k.up_to,
        act: ChooseActKind::Sacrifice,
    })))
}
