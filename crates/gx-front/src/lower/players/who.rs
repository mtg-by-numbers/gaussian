//! `gx-front::lower::players::who`: "a player who ..." and "each player who ...", the one reader
//! of `ExistsPlayer` and of a `CountPlayers` over a `Matching` (CR 102.1, 603.4, 608.2h).
//!
//! Any condition [`condition`](crate::lower::flow::condition) reads with the player as a bound one
//! lowers to [`Cond::SomePlayer`] or [`Expr::PlayersWho`], over all players or the controller's
//! opponents. The forms that a trigger row or an activation tests outside a routine have a word of
//! their own, and are asked first:
//!
//!
//! - An opponent having more life than you, or controlling
//!   more creatures than you: an `ExistsPlayer` over the controller's
//!   opponents whose condition compares a bound player's measure with the
//!   controller's, `Greater`, lowers to [`Cond::OpponentHasMore`]. The
//!   release writes the bound side as the same expression as the
//!   controller's with the loop's player in place of the controller, so the
//!   two sides must lower to one number once the bound player is read as the
//!   controller (a life total, or the count of a set).
//! - A count of the opponents with more cards in hand than you: the
//!   `CountPlayers` of the opponents intersected with the same match lowers to
//!   [`Expr::OpponentsWithMore`]; a count of the players with fewer
//!   creatures than you (a `Matching` of all players, `Less`) lowers to
//!   [`Expr::OpponentsWithFewer`].
//! - Controlling the artifact of the highest mana value (a tie counts): a
//!   controls reading (`flow::controls`) of at least one `Extreme` of a set lowers to
//!   [`Cond::HighestAmong`] (the highest only, never the lowest).

use super::super::filter::{comparison, number, relation_of, set};
use crate::json::Value;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::effect::Counter;
use gx_ir::filter::{Filter, ObjSet, PlayerRef, Prop, Relation, Zone};
use gx_ir::flow::{Cond, Measure};
use gx_ir::players::{Seats, Who};
use gx_ir::value::{Cmp, Value as Num};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// `v` with every player bound by loop `b` read as the ability's controller.
pub(in crate::lower) fn unbound(v: &Value, b: i64) -> Value {
    if kind(v) == Some("Bound") && args(v).int() == Some(b) {
        return Value::Obj(vec![(
            "kind".to_owned(),
            Value::Str("AbilityController".to_owned()),
        )]);
    }
    match v {
        Value::Arr(a) => Value::Arr(a.iter().map(|x| unbound(x, b)).collect()),
        Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), unbound(x, b))).collect()),
        other => other.clone(),
    }
}

/// Whether the instructions `steps` discard cards, which are the same before and after (CR 701.9a).
fn discards(steps: &[Value], r: i64) -> bool {
    steps.iter().any(|s| {
        let a = args(s);
        a.get("result").and_then(Value::int) == Some(r)
            && matches!(
                a.get("operation").and_then(kind),
                Some("Discard" | "DiscardObjects")
            )
    })
}

/// The named player, the binding and the steps of a loop `x` over that one player.
fn over_one(x: &Value) -> Option<(&Value, i64, &[Value])> {
    let a = (kind(x) == Some("ForEachPlayer")).then(|| args(x))?;
    let set = a.get("players").filter(|p| kind(p) == Some("One"))?;
    let plain = a.get("starting_with").is_none_or(Value::is_null)
        && !matches!(a.get("in_chosen_direction"), Some(Value::Bool(true)))
        && !super::holds_word(set, "Bound");
    let b = a.get("binding").and_then(Value::int).filter(|_| plain)?;
    Some((args(set), b, a.get("body")?.get("instructions")?.arr()?))
}

/// `a` lowered with each loop over one named player (a target who discards and then draws as many)
/// as the steps that player follows (CR 608.2c); `None` without one.
pub(in crate::lower) fn of_one_player(a: &Value) -> Option<Result<Ability, Refusal>> {
    let mut found = false;
    let copy = without_loops(a, &mut found);
    found.then(|| {
        let since = crate::fields::mark();
        let lowered = crate::lower::ability::ability(&copy)?;
        crate::fields::read_rewritten(since, a, &copy);
        credit(since, a, &copy);
        Ok(lowered)
    })
}

/// `v` with the steps of each loop over one player in its place; `found` is set when it holds one.
fn without_loops(v: &Value, found: &mut bool) -> Value {
    match v {
        Value::Arr(xs) => match steps(xs) {
            Some((out, _)) => {
                *found = true;
                Value::Arr(out)
            }
            None => Value::Arr(xs.iter().map(|x| without_loops(x, found)).collect()),
        },
        Value::Obj(m) => {
            let of = m.iter().map(|(k, x)| (k.clone(), without_loops(x, found)));
            Value::Obj(of.collect())
        }
        x => x.clone(),
    }
}

/// Credits what the lowering of `copy`, [`without_loops`] of `v`, read of those steps to `v`.
fn credit(since: crate::fields::Mark, v: &Value, copy: &Value) {
    match (v, copy) {
        (Value::Arr(xs), Value::Arr(ys)) => match steps(xs) {
            Some((_, from)) => {
                for (old, at) in from {
                    crate::fields::read_rewritten(since, old, &ys[at]);
                }
            }
            None => xs.iter().zip(ys).for_each(|(x, y)| credit(since, x, y)),
        },
        (Value::Obj(m), Value::Obj(n)) => {
            m.iter()
                .zip(n)
                .for_each(|((_, x), (_, y))| credit(since, x, y));
        }
        _ => {}
    }
}

/// The instructions without their loops, and each loop's body with the place it had.
type Steps<'a> = (Vec<Value>, Vec<(&'a Value, usize)>);

/// The instructions `ins` with the steps of each loop over one player in its place, and each
/// instruction beside its copy; `None` without such a loop.
fn steps(ins: &[Value]) -> Option<Steps<'_>> {
    ins.iter().find_map(over_one)?;
    let (mut out, mut from) = (Vec::new(), Vec::new());
    // The results of the discards so far, and whose they are.
    let mut done: Vec<(i64, &Value)> = Vec::new();
    for x in ins {
        let Some((p, b, steps)) = over_one(x) else {
            from.push((x, out.len()));
            out.push(x.clone());
            continue;
        };
        for s in steps {
            from.push((s, out.len()));
            let theirs = |r| done.iter().any(|(d, who)| *d == r && *who == p);
            out.push(step_of(s, (b, p), &theirs));
            let r = args(s).get("result").and_then(Value::int);
            done.extend(r.filter(|r| discards(steps, *r)).map(|r| (r, p)));
        }
    }
    Some((out, from))
}

/// The step `v` with the player `p` in place of the loop's player `b`. What `b` discarded by a
/// result that is all `theirs` is all that instruction discarded.
fn step_of(v: &Value, (b, p): (i64, &Value), theirs: &dyn Fn(i64) -> bool) -> Value {
    let bound = |v: &Value| kind(v) == Some("Bound") && args(v).int() == Some(b);
    if bound(v) {
        return p.clone();
    }
    let own = (kind(v) == Some("MovedBy")).then(|| args(v)).filter(|a| {
        a.get("player").is_some_and(bound)
            && a.get("result").and_then(Value::int).is_some_and(theirs)
            // A discarded card is the same card before the move and after it (CR 701.9a).
            && crate::lower::before(a).is_some()
    });
    if let Some(a) = own {
        let kept = a.obj().unwrap_or(&[]).iter();
        let of = kept.filter(|(k, _)| k == "result").cloned();
        let of = of
            .chain([("phase".to_owned(), Value::Str("Before".to_owned()))])
            .collect();
        return Value::Obj(vec![
            ("kind".to_owned(), Value::Str("Transition".to_owned())),
            ("args".to_owned(), Value::Obj(of)),
        ]);
    }
    match v {
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| step_of(x, (b, p), theirs)).collect()),
        Value::Obj(m) => {
            let of = |(k, x): &(String, Value)| (k.clone(), step_of(x, (b, p), theirs));
            Value::Obj(m.iter().map(of).collect())
        }
        x => x.clone(),
    }
}

/// The filter a counted set `s` is tested by for one seat: its zone, what it
/// holds, and for a hand or other hidden zone "owned by that seat" (the
/// engine reads each seat as the filter's "you", CR 603.4).
pub(super) fn counted(s: &ObjSet) -> Result<Filter, Refusal> {
    let ObjSet::Zone {
        zone,
        players,
        filter,
    } = s
    else {
        return Err(shape("measure set"));
    };
    let mut all = vec![Filter::Zone(*zone), filter.clone()];
    if let Some(p) = players {
        match relation_of(*p) {
            Some(r @ Relation::You) if *zone == Zone::Battlefield => {
                all.insert(1, Filter::Controller(r))
            }
            Some(r @ Relation::You) => all.push(Filter::Owner(r)),
            _ => return Err(shape("measure players")),
        }
    }
    Ok(Filter::AllOf(all))
}

/// What a player has more of: a `Compare` of `Greater` whose left side is the
/// bound player `binding`'s measure and whose right side is the controller's
/// (CR 603.4).
fn measure(binding: &Value, cond: &Value) -> Result<Measure, Refusal> {
    measure_by(binding, cond, Cmp::Gt)
}

/// [`measure`] for the comparison `want`: `Gt` is "has more", `Lt` "has
/// fewer" (the bound player's side compared with the controller's).
pub(super) fn measure_by(binding: &Value, cond: &Value, want: Cmp) -> Result<Measure, Refusal> {
    let b = binding
        .int()
        .ok_or_else(|| shape("exists player binding"))?;
    let a = args(cond);
    let t = field(a, "test");
    if kind(cond) != Some("Compare") || kind(t) != Some("Compare") {
        return Err(shape("exists player condition"));
    }
    let ta = args(t);
    if comparison(field(ta, "comparison"))? != want {
        return Err(shape("exists player comparison"));
    }
    measure_of_both(b, field(a, "left"), field(ta, "value"))
}

/// What both the player bound by `b` has in `left` and the controller in `right`.
pub(super) fn measure_of_both(b: i64, left: &Value, right: &Value) -> Result<Measure, Refusal> {
    let theirs = unbound(left, b);
    if theirs == *left {
        return Err(shape("exists player binding unused"));
    }
    let yours = number(right)?;
    let since = crate::fields::mark();
    if yours != number(&theirs)? {
        return Err(shape("exists player sides differ"));
    }
    // #3536: the bound side lowered as its copy with the controller in place.
    crate::fields::read_rewritten(since, left, &theirs);
    measure_of(yours)
}

/// The measure `yours` is of the controller: its life total or a count of the
/// objects it controls or owns.
pub(in crate::lower) fn measure_of(yours: Num) -> Result<Measure, Refusal> {
    match yours {
        Num::Expr(e) if *e == Expr::Life(PlayerRef::You) => Ok(Measure::Life),
        Num::Count(s) => counted(&s).map(Measure::Count),
        _ => Err(shape("exists player measure")),
    }
}

/// `a` is the controller's opponents.
fn opponents(p: &Value) -> bool {
    kind(p) == Some("OpponentsOf") && kind(args(p)) == Some("AbilityController")
}

/// `p` is every player other than the controller (CR 102.3).
fn others(p: &Value) -> bool {
    kind(p) == Some("OthersThan") && kind(args(p)) == Some("AbilityController")
}

/// `p` is the controller alone.
fn you(p: &Value) -> bool {
    kind(p) == Some("One") && kind(args(p)) == Some("AbilityController")
}

/// A condition `c` of kind `ExistsPlayer`, or `None` for another kind
/// (`lower::flow::condition`'s last arm).
///
/// The sets (CR 102.1, 102.3): the opponents, or every other player (all of
/// them opponents in free-for-all), is the opponents' form; the controller
/// alone is the test with the bound player read as the controller; every
/// player is `Any` of the two, tested as it resolves too (CR 603.4).
pub fn condition(c: &Value) -> Option<Result<Cond, Refusal>> {
    (kind(c) == Some("ExistsPlayer")).then(|| {
        let a = args(c);
        let (bound, cond, players) = (
            field(a, "binding"),
            field(a, "condition"),
            field(a, "players"),
        );
        let b = bound.int().ok_or_else(|| shape("exists player binding"))?;
        if you(players) {
            let mine = unbound(cond, b);
            let since = crate::fields::mark();
            let r = super::super::flow::condition(&mine);
            // The bound player read as the controller: what the copy's reader read is read.
            crate::fields::read_rewritten(since, cond, &mine);
            return r;
        }
        // CR 603.4, 601.2i: some player cast two or more spells in the turn before.
        let before = || {
            let (left, test) = compared(cond)?;
            crate::lower::history::last_turn(left, test, Some(b))
        };
        if kind(players) == Some("All")
            && let Some(r) = before()
        {
            return r;
        }
        let own = crate::fields::attempt(|| {
            if kind(players) == Some("All") {
                return every_player(bound, cond, b).ok();
            }
            let theirs = opponents(players) || others(players);
            theirs.then(|| opponent_form(bound, cond).ok())?
        });
        own.map_or_else(
            || Ok(Cond::SomePlayer(Box::new(who(Some(players), bound, cond)?))),
            Ok,
        )
    })
}

/// "That player has more than each other player" (CR 102.1, 603.4): the number `left` of a player is
/// `Greater` than the greatest of the same number among the others. The controller has a form of
/// their own (`Expr::AmongPlayers`); `None` for it and for any other comparison.
pub(in crate::lower) fn leads(left: &Value, test: &Value) -> Option<Result<Cond, Refusal>> {
    let t = args(test);
    if let Some(r) = none_level(left, t) {
        return Some(r);
    }
    let most = field(t, "value");
    let others = field(args(most), "players");
    let who = (kind(most) == Some("AmongPlayers") && kind(others) == Some("OthersThan"))
        .then(|| args(others))
        .filter(|p| kind(p) != Some("AbilityController"))?;
    Some(leads_of(left, t, (args(most), who)))
}

/// [`leads`] as a count of players: no other player has as much as that player.
fn none_level(left: &Value, t: &Value) -> Option<Result<Cond, Refusal>> {
    let zero = field(t, "value");
    if kind(left) != Some("CountPlayers")
        || field(t, "comparison").str() != Some("Equal")
        || kind(zero) != Some("Constant")
        || args(zero).int() != Some(0)
        || kind(args(left)) != Some("Intersection")
    {
        return None;
    }
    let [others, level] = args(args(left)).arr()? else {
        return None;
    };
    let who = args(others);
    if kind(others) != Some("OthersThan")
        || kind(who) == Some("AbilityController")
        || kind(level) != Some("Matching")
    {
        return None;
    }
    let (binding, cond) = (
        field(args(level), "binding"),
        field(args(level), "condition"),
    );
    let since = crate::fields::mark();
    let asked = renamed(cond, who, &you_node());
    let by = match measure_by(binding, &asked, Cmp::Ge) {
        Ok(m) => m,
        Err(e) => return Some(Err(e)),
    };
    crate::fields::read_rewritten(since, cond, &asked);
    Some(super::super::filter::player_ref(who).map(|p| Cond::Leads(p, by)))
}

/// The controller, as the release writes them.
fn you_node() -> Value {
    Value::Obj(vec![(
        "kind".to_owned(),
        Value::Str("AbilityController".to_owned()),
    )])
}

fn leads_of(left: &Value, t: &Value, (most, who): (&Value, &Value)) -> Result<Cond, Refusal> {
    let refused = || shape("more than each other player");
    if comparison(field(t, "comparison"))? != Cmp::Gt
        || field(most, "aggregation").str() != Some("Maximum")
    {
        return Err(refused());
    }
    let since = crate::fields::mark();
    let mine = renamed(left, who, &you_node());
    if mine == *left {
        return Err(refused());
    }
    let by = measure_of(number(&mine)?)?;
    crate::fields::read_rewritten(since, left, &mine);
    // Both sides are one number, each read for its own player.
    if !same_measure(&by, &measure_named(field(most, "number"))?) {
        return Err(refused());
    }
    Ok(Cond::Leads(super::super::filter::player_ref(who)?, by))
}

/// Whether two measures count the same objects, whatever order their filters are written in. What is
/// on the battlefield is a permanent whether or not the text says so (CR 110.1).
fn same_measure(a: &Measure, b: &Measure) -> bool {
    fn parts(f: &Filter, out: &mut Vec<Filter>) {
        match f {
            Filter::AllOf(fs) => fs.iter().for_each(|f| parts(f, out)),
            f => out.push(f.clone()),
        }
    }
    let of = |f: &Filter| {
        let mut v = Vec::new();
        parts(f, &mut v);
        if v.contains(&Filter::Zone(Zone::Battlefield)) {
            v.retain(|f| *f != Filter::Permanent);
        }
        v.sort();
        v.dedup();
        v
    };
    match (a, b) {
        (Measure::Count(f), Measure::Count(g)) => of(f) == of(g),
        _ => a == b,
    }
}

/// `v` with `new` in place of each `old` (a copy of the text, for a form that is read another way).
pub(in crate::lower) fn renamed(v: &Value, old: &Value, new: &Value) -> Value {
    match v {
        _ if v == old => new.clone(),
        Value::Arr(a) => Value::Arr(a.iter().map(|x| renamed(x, old, new)).collect()),
        Value::Obj(m) => {
            let of = m.iter().map(|(k, x)| (k.clone(), renamed(x, old, new)));
            Value::Obj(of.collect())
        }
        x => x.clone(),
    }
}

/// The measure the release calls `of`: a player's life, their cards in hand or what they control.
pub(in crate::lower) fn measure_named(of: &Value) -> Result<Measure, Refusal> {
    let node = |x: Value| ("kind".to_owned(), x);
    let yours = Value::Obj(vec![
        node(Value::Str("PlayerNumber".into())),
        (
            "args".into(),
            Value::Obj(vec![
                ("number".into(), of.clone()),
                ("player".into(), you_node()),
            ]),
        ),
    ]);
    let since = crate::fields::mark();
    let m = measure_of(number(&yours)?)?;
    crate::fields::read_rewritten(
        since,
        of,
        args(&yours).get("number").unwrap_or(&Value::Null),
    );
    Ok(m)
}

/// The number and the test of the comparison `c` (`Compare` by a `Compare`), `None` for any other
/// condition or test.
fn compared(c: &Value) -> Option<(&Value, &Value)> {
    let test = field(args(c), "test");
    (kind(c) == Some("Compare") && kind(test) == Some("Compare"))
        .then(|| (field(args(c), "left"), test))
}

/// Whether `v` reads what a player did earlier, but for a read of what each of them moved that
/// `results` has marked with its instruction, and for what an instruction moved as it
/// last existed: whose it was then never changes (CR 608.2h).
fn unread(v: &Value) -> bool {
    let was = kind(v) == Some("Transition") && field(args(v), "phase").str() == Some("Before");
    if was || crate::lower::results::marked(v) {
        return false;
    }
    match v {
        Value::Str(s) => matches!(&**s, "PlayerTook" | "MovedBy" | "Transition"),
        Value::Arr(xs) => xs.iter().any(unread),
        Value::Obj(m) => m.iter().any(|(_, x)| unread(x)),
        _ => false,
    }
}

/// The players of `players` (all of them without a set) of whom `cond` is true, `bound` its name
/// for that player.
fn who(players: Option<&Value>, bound: &Value, cond: &Value) -> Result<Who, Refusal> {
    // What a player did earlier in the body is read by the loop that asked it
    // (`super::took`, `super::moved_by`), and what they lost is no longer theirs.
    if unread(cond) {
        return Err(shape("players who did"));
    }
    if bound.int().is_none_or(|b| unbound(cond, b) == *cond) {
        return Err(shape("exists player binding unused"));
    }
    // CR 402.3: how many cards are in a hand is public, what they are is not.
    let hand = shape("exists player hand filter");
    if bound_player_count(bound, cond).is_err_and(|e| e == hand) {
        return Err(hand);
    }
    let seats = players.map_or(Ok(Seats::All), super::seats)?;
    Ok(Who {
        seats,
        binding: super::binding(bound)?,
        cond: super::super::flow::condition(cond)?,
    })
}

/// "A player ..." over every player: the lowest life total, or the test of
/// the controller alone and of some opponent. Only a form that has both
/// halves lowers; any other measure refuses by its shape.
fn every_player(bound: &Value, cond: &Value, b: i64) -> Result<Cond, Refusal> {
    // CR 119.1, 800.4a: "a player has N or less life".
    if let Some((left, t)) = compared(cond)
        && bound_life(left, b)
    {
        let (op, n) = (
            comparison(field(args(t), "comparison"))?,
            number(field(args(t), "value"))?,
        );
        return match (op, n) {
            (Cmp::Le, n @ Num::Fixed(_)) => Ok(Cond::Compare(
                Num::Expr(Box::new(Expr::LowestLife)),
                Cmp::Le,
                n,
            )),
            _ => Err(shape("exists player life")),
        };
    }
    // "A player was dealt combat damage by ...": one was exactly when the table's sum is not none.
    if let Some((left, t)) = compared(cond)
        && kind(left) == Some("EventHistory")
        && let Some(all) =
            crate::fields::attempt(|| crate::lower::history::opponent(b, left, t, true).ok())
    {
        return Ok(all);
    }
    let theirs = opponent_form(bound, cond)?;
    if !matches!(theirs, Cond::OpponentHistory(..) | Cond::OpponentCount(..)) {
        return Err(shape("exists player players"));
    }
    let yours = super::super::flow::condition(&unbound(cond, b))?;
    Ok(Cond::Any(vec![yours, theirs]))
}

/// `v` is the life total of the bound player `b`.
fn bound_life(v: &Value, b: i64) -> bool {
    kind(v) == Some("PlayerNumber")
        && field(args(v), "number").str() == Some("Life")
        && kind(field(args(v), "player")) == Some("Bound")
        && args(field(args(v), "player")).int() == Some(b)
}

/// The condition of an `ExistsPlayer` over the controller's opponents.
fn opponent_form(bound: &Value, cond: &Value) -> Result<Cond, Refusal> {
    // M1P-5c: the compared side is an event history, not a measure.
    if let Some((left, t)) = compared(cond)
        && kind(left) == Some("EventHistory")
    {
        let b = bound.int().ok_or_else(|| shape("exists player binding"))?;
        return crate::lower::history::opponent(b, left, t, false);
    }
    // "During an opponent's turn": every other player is an opponent (CR 102.3), so you are not
    // the active player (CR 102.1).
    if kind(cond) == Some("PlayerIsActive") {
        let p = args(cond);
        if kind(p) != Some("Bound") || bound.int().is_none_or(|b| args(p).int() != Some(b)) {
            return Err(shape("exists player active"));
        }
        return Ok(Cond::Not(Box::new(Cond::ActivePlayerIs(PlayerRef::You))));
    }
    // CR 122.1f, 102.2: "an opponent has N or more poison counters" (corrupted)
    // or "an opponent is poisoned".
    if kind(cond) == Some("Compare") && kind(field(args(cond), "left")) == Some("CountCounters") {
        return opponent_counters(bound, cond);
    }
    if bound_poisoned(bound, cond) {
        return Ok(Cond::OpponentCounters(
            Counter::Poison,
            Cmp::Ge,
            Num::Fixed(1),
        ));
    }
    if let Some(c) = opponent_count(bound, cond)? {
        return Ok(c);
    }
    measure(bound, cond).map(Cond::OpponentHasMore)
}

fn bound_poisoned(bound: &Value, cond: &Value) -> bool {
    let p = field(args(cond), "player");
    bound.int().is_some_and(|b| {
        kind(cond) == Some("PlayerState")
            && field(args(cond), "state").str() == Some("Poisoned")
            && kind(p) == Some("Bound")
            && args(p).int() == Some(b)
    })
}

/// A count of a bound player's objects compared with a constant that does not
/// mention that player (CR 402.3, 404.1, 109.1, 102.2, 508.3a). `None` when
/// the other side is not a constant.
///
/// A hand is a hidden zone: its size is public, what it holds is not, so a
/// filter on the cards of a hand refuses (CR 402.3). Any other zone (a library,
/// exile) refuses by its shape.
pub(crate) fn bound_player_count(
    bound: &Value,
    cond: &Value,
) -> Result<Option<(Filter, Cmp, Num)>, Refusal> {
    let b = bound.int().ok_or_else(|| shape("exists player binding"))?;
    let a = args(cond);
    let t = field(a, "test");
    let (left, right) = (field(a, "left"), field(args(t), "value"));
    if kind(cond) != Some("Compare") || kind(t) != Some("Compare") {
        return Ok(None);
    }
    let n = match number(right) {
        Ok(n @ Num::Fixed(_)) if unbound(right, b) == *right => n,
        _ => return Ok(None),
    };
    if unbound(left, b) == *left {
        return Err(shape("exists player binding unused"));
    }
    let op = comparison(field(args(t), "comparison"))?;
    let copy = unbound(left, b);
    let since = crate::fields::mark();
    let Num::Count(set) = number(&copy)? else {
        return Err(shape("exists player measure"));
    };
    // The bound player read as "you": a member the count read in the copy is read.
    crate::fields::read_rewritten(since, left, &copy);
    let ObjSet::Zone {
        zone,
        players,
        filter,
    } = &*set
    else {
        return Err(shape("measure set"));
    };
    match (zone, players) {
        (Zone::Hand, Some(_)) if !matches!(filter, Filter::Any | Filter::Card) => {
            return Err(shape("exists player hand filter"));
        }
        (Zone::Hand | Zone::Graveyard | Zone::Battlefield, Some(_)) => {}
        (Zone::Battlefield, None) if controlled(filter) => {}
        _ => return Err(shape("exists player zone")),
    }
    Ok(Some((counted(&set)?, op, n)))
}

/// "An opponent has N or more cards in their hand (or graveyard)" and "an
/// opponent controls N or more permanents" (CR 402.3, 404.1, 109.1, 102.2).
fn opponent_count(bound: &Value, cond: &Value) -> Result<Option<Cond>, Refusal> {
    Ok(bound_player_count(bound, cond)?.map(|(f, op, n)| Cond::OpponentCount(f, op, n)))
}

/// `f` holds a "you control" test at its top (the bound player's, read as
/// "you").
fn controlled(f: &Filter) -> bool {
    match f {
        Filter::Controller(Relation::You) => true,
        Filter::AllOf(v) => v.iter().any(controlled),
        _ => false,
    }
}

/// Compares a bound opponent's seat counter count (`CountCounters` on
/// `Players(One(Bound(b)))`) against a number that does not mention `b`.
fn opponent_counters(binding: &Value, cond: &Value) -> Result<Cond, Refusal> {
    let b = binding
        .int()
        .ok_or_else(|| shape("exists player binding"))?;
    let a = args(cond);
    let (left, t) = (field(a, "left"), field(a, "test"));
    if kind(t) != Some("Compare") {
        return Err(shape("exists player condition"));
    }
    let la = args(left);
    if la.get("information").and_then(Value::str) != Some("CurrentOrLastKnown") {
        return Err(shape("counter information"));
    }
    let rec = field(la, "recipients");
    let one = args(rec);
    if kind(rec) != Some("Players")
        || kind(one) != Some("One")
        || kind(args(one)) != Some("Bound")
        || args(args(one)).int() != Some(b)
    {
        return Err(shape("exists player counter recipient"));
    }
    let k = match field(la, "kind") {
        Value::Null => return Err(shape("player counter kind")),
        k => super::super::counter::kind(k)?,
    };
    if k != gx_ir::effect::Counter::Poison {
        return Err(shape("player counter kind"));
    }
    let ta = args(t);
    let op = comparison(field(ta, "comparison"))?;
    let right = field(ta, "value");
    if unbound(right, b) != *right {
        return Err(shape("exists player condition"));
    }
    Ok(Cond::OpponentCounters(k, op, number(right)?))
}

/// A "controls" `a` of an `Extreme` filter (CR 603.4, 202.3), or `None` for
/// any other filter (`lower::flow::condition`'s controls reading).
pub(crate) fn controls_extreme(
    a: &crate::lower::flow::Controls<'_>,
) -> Option<Result<Cond, Refusal>> {
    let f = a.filter;
    (kind(f) == Some("Extreme")).then(|| {
        let x = args(f);
        let one = a.minimum == 1;
        if !one || kind(a.player) != Some("AbilityController") {
            return Err(shape("controls extreme"));
        }
        if !matches!(field(x, "highest"), Value::Bool(true)) {
            return Err(shape("extreme lowest"));
        }
        let p = match field(x, "property").str() {
            Some("Power") => Prop::Power,
            Some("Toughness") => Prop::Toughness,
            Some("ManaValue") => Prop::ManaValue,
            _ => return Err(shape("extreme property")),
        };
        let among = set(field(x, "among"))?;
        counted(&among).map(|f| Cond::HighestAmong(p, f))
    })
}

/// The number of players a `CountPlayers` `v` of a `Matching` finds, alone or within another set
/// (CR 603.4, 608.2h), or of the players a batch of damage was dealt to; `None` for any other set.
pub(in crate::lower) fn count(v: &Value) -> Option<Result<Num, Refusal>> {
    let ps = args(v);
    if kind(ps) == Some("DamageRecipients") {
        return crate::lower::dmgtrig::dealt_to().map(Ok);
    }
    let (outer, m) = match (kind(ps)?, args(ps).arr()) {
        ("Matching", _) => (None, ps),
        ("Intersection", Some([o, m])) if kind(m) == Some("Matching") => (Some(o), m),
        _ => return None,
    };
    let (b, cond) = (field(args(m), "binding"), field(args(m), "condition"));
    let more = |want| crate::fields::attempt(|| measure_by(b, cond, want).ok());
    // CR 508.1b: nobody attacks themselves, so of every player they are opponents.
    if outer.is_none_or(opponents)
        && let Some(n) = crate::lower::arith::attacked_by_you(b, cond)
    {
        return Some(n.map(|e| Num::Expr(Box::new(e))));
    }
    // The controller never has more or fewer than the controller: of every player the ones with
    // fewer are opponents.
    let e = if outer.is_none_or(opponents) {
        let greater = outer
            .and_then(|_| more(Cmp::Gt))
            .map(Expr::OpponentsWithMore);
        greater.or_else(|| more(Cmp::Lt).map(Expr::OpponentsWithFewer))
    } else {
        None
    };
    let e = e.map_or_else(
        || who(outer, b, cond).map(|w| Expr::PlayersWho(Box::new(w))),
        Ok,
    );
    Some(e.map(|e| Num::Expr(Box::new(e))))
}

/// `a` names the controller and max speed (`speed >= 4`, CR 702.178a, 702.179e).
pub(crate) fn is_max_speed_you(a: &Value) -> bool {
    field(a, "state").str() == Some("MaxSpeed")
        && kind(field(a, "player")) == Some("AbilityController")
}
