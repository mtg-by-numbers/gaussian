//! `gx-front::lower::player_rule::top`: the top cards of a library exiled for a player to play, two
//! instructions of the release that are one effect (CR 406.1, 601.3, 611.2a).
//!
//! "Exile the top N cards of your library. You may play them until ..." is a `Move` of `Take { Top, N,
//! a library }` to exile (result `r`), then a permission over the cards of `r`. The permission is read
//! where every permission over named cards is, [`named::play`]; this module finds the pair, and lowers
//! it to [`Library::ExilePlayable`]. It leaves to `named` the ones that say more than the pair's one
//! instruction has room for ([`named::ability`] is asked first).
//!
//! The library is the controller's, the triggering event's player's or a target's; the cards stay
//! their owner's (CR 108.3). The count is a constant or a number the shared lowering reads, read as
//! the instruction runs (CR 608.2h) and never below zero (CR 107.1b): [`counted`]. It may not read the
//! result of this same exile.
//!
//! Between the two may stand the pick of one of the cards by the controller (CR 608.2d), whose card the
//! permission then names: `choose_one`, of the own library and for a time.
//!
//! A face-down exile (CR 406.3) lowers only when the same effect also lets its player look at the same
//! cards (a `Visibility` change of audience `AffectedPlayer` beside the `PlayPermission`), for as long
//! as they stay: [`PlayTerms::look`]. Every other look, or none, refuses `shape:impulse face down`.
//!
//! One permission after a loop: a `ForEachPlayer` whose body is exactly the
//! exile from the loop's player's library, then the permission over the
//! `Transition` of its result (the cards of every pass): each card gets its own
//! mark, so one permission over all and one per card are the same rule (CR
//! 611.2a, 400.7). "You may play one of those cards" is one permission over all of them, which [`named`]
//! reads after the loop. With any other instruction in the body the pair is not matched.
//!
//! "You may play them" with no window (CR 611.2a: it lasts), which the release writes
//! as a `PlayCards` of any number of the exiled cards, at their cost, lasts while they stay
//! ([`play_them`]): nobody plays a land while an ability resolves (CR 305.1).
//!
//! [`ability`] rewrites every body holding a pair into one instruction of the module's own operation
//! kind [`OP`], with the permission as it was, and [`effect`] lowers that. A later instruction that
//! reads the exiled cards' result refuses `shape:impulse result`; a "you may exile" whose permission
//! follows it lowers as the same effect inside the choice.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{named, only};
use crate::json::Value;
use crate::lower::lanes::m1_thisway::body_map_with;
use crate::lower::lanes::{Answer, fold_credit, m1p_delayed};
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::ability::Ability;
use gx_ir::effect::{Effect, GrantCount, GrantUntil, PlayTerms};
use gx_ir::filter::PlayerRef;
use gx_ir::library::Library;

/// The operation kind a rewritten pair carries.
pub(in crate::lower) const OP: &str = "ImpulseExile";

/// Rewrites impulse-exile pairs inside a standalone instruction list (`lanes::exert`).
pub(in crate::lower) fn rewrite_branch(v: &Value) -> Result<Option<Value>, Refusal> {
    rewrite(v)
}

/// An ability holding a pair, lowered from a copy with the pair rewritten.
pub fn ability(a: &Value) -> Answer<Ability> {
    // CR 603.7c: "those cards that are still exiled", read by a delayed trigger, is held first.
    let held = match body_map_with(a, &m1p_delayed::held_after) {
        Ok(h) => h,
        Err(e) => return Some(Err(e)),
    };
    match rewrite(held.as_ref().unwrap_or(a)) {
        Ok(Some(copy)) => Some(fold_credit::lowered(a, &copy, fold_credit::impulse)),
        Ok(None) => None,
        Err(e) => Some(Err(e)),
    }
}

/// The rewritten pair as an effect.
pub fn effect(k: &str, a: &Value) -> Answer<Effect> {
    let part = |k: &str| a.get(k).unwrap_or(&Value::Null);
    (k == OP).then(|| {
        let mut play = match part("of") {
            Value::Null => PlayTerms::plain(PlayerRef::You, GrantUntil::WhileThere),
            of => {
                let (p, _) = changes(of).ok_or_else(named::deny)?;
                named::play(of, p)?
            }
        };
        play.look = part("face_down") == &Value::Bool(true);
        Ok(Effect::Library(Box::new(Library::ExilePlayable {
            owner: crate::lower::filter::player_ref(part("owner"))?,
            n: crate::lower::filter::number(part("count"))?,
            choose_one: part("choose_one") == &Value::Bool(true),
            play,
        })))
    })
}

/// `v` with every pair under it rewritten; `Ok(None)` when it holds none.
fn rewrite(v: &Value) -> Result<Option<Value>, Refusal> {
    match v {
        Value::Obj(m) => {
            let mut out: Option<Vec<(String, Value)>> = None;
            for (i, (k, x)) in m.iter().enumerate() {
                let swapped = match (k.as_str(), x) {
                    ("instructions", Value::Arr(ins)) => pairs(ins)?,
                    _ => None,
                };
                let swapped = match swapped {
                    Some(n) => Some(n),
                    None => rewrite(x)?,
                };
                if let Some(new) = swapped {
                    out.get_or_insert_with(|| m.clone())[i].1 = new;
                }
            }
            Ok(out.map(Value::Obj))
        }
        Value::Arr(xs) => {
            let mut out: Option<Vec<Value>> = None;
            for (i, x) in xs.iter().enumerate() {
                if let Some(new) = rewrite(x)? {
                    out.get_or_insert_with(|| xs.clone())[i] = new;
                }
            }
            Ok(out.map(Value::Arr))
        }
        _ => Ok(None),
    }
}

/// An instruction array with each pair replaced by one instruction of [`OP`]
/// (and nested pairs rewritten); `None` when it holds none.
fn pairs(ins: &[Value]) -> Result<Option<Value>, Refusal> {
    let mut out: Vec<Value> = Vec::with_capacity(ins.len());
    let mut changed = false;
    let mut i = 0;
    while let Some(first) = ins.get(i) {
        let pair = pair(ins, i)?;
        let one = match &pair {
            Some(_) => None,
            None => rewrite(first)?,
        };
        changed |= pair.is_some() || one.is_some();
        let (new, used) = pair.unwrap_or_else(|| (one.unwrap_or_else(|| first.clone()), 1));
        out.push(new);
        i += used;
    }
    Ok(changed.then_some(Value::Arr(out)))
}

/// The one instruction of the pair whose exile is `ins[i]`, and how many instructions it stands for;
/// `None` when no pair begins there.
fn pair(ins: &[Value], i: usize) -> Result<Option<(Value, usize)>, Refusal> {
    let Some(top) = ins.get(i).and_then(top_of) else {
        return Ok(None);
    };
    let Some((next, r, chose)) = permission_after(ins, i, &top) else {
        return Ok(None);
    };
    let (first, used) = (&ins[i], 2 + usize::from(chose));
    let of = args(next).get("operation").map_or(&Value::Null, args);
    let lasts = until(&top, of)? == GrantUntil::WhileThere;
    if kind(first) == Some("ForEachPlayer") {
        // Of each pass's cards one permission names all.
        if names_one(of) {
            return Err(named::deny());
        }
        // CR 608.2c, 611.2a: one of the cards of every pass is no permission for each pass.
        if of_all(of) && !crate::toggle::on("one-of-the-exiled-tops-is-one-of-each") {
            return Ok(None);
        }
    }
    let wrapped = kind(first) != Some("Effect");
    // CR 406.1, 608.2d: a pick is one card of the own library, timed.
    let own = kind(top.owner) == Some("AbilityController");
    if chose && (wrapped || top.face_down || lasts || !own) {
        return Err(shape("impulse choose one"));
    }
    // CR 608.2c: a later reader of the result has no register here, nor
    // of the permission's own (an id under `0x8000_0000` is one something reads).
    let result = args(next).get("result").and_then(Value::uint);
    let read = |x: &Value| mentions(x, r) || mentions(x, top.result);
    if result.is_some_and(|n| n < 0x8000_0000) || ins.iter().skip(i + used).any(read) {
        return Err(shape("impulse result"));
    }
    let of = changes(of).map_or(Value::Null, |_| of.clone());
    let one = instruction(&top, of, chose);
    let one = if wrapped { with_body(first, one) } else { one };
    Ok(Some((one, used)))
}

/// How long the permission of the effect `of` over the cards of `top` lasts, its terms read here too: the
/// reads of a copy credit nothing of the original. Cards face down stay, and are its player's to look at
/// (CR 406.3).
fn until(top: &Top<'_>, of: &Value) -> Result<GrantUntil, Refusal> {
    let (until, look) = match changes(of) {
        Some((p, look)) => {
            // CR 611.2c: a permission changes the rules, so it is the same whenever it is asked.
            if of.get("evaluation").and_then(Value::str) != Some("LiveObjects") {
                return Err(named::deny());
            }
            let play = named::play(of, p)?;
            let from = p.get("origins").and_then(Value::arr);
            if !matches!(from, Some([Value::Str(z)]) if z == "Exile") {
                return Err(named::deny());
            }
            (play.until, looks(p, look)? || play.look)
        }
        None => {
            crate::lower::play::read_terms(of);
            (GrantUntil::WhileThere, false)
        }
    };
    if top.face_down != look || look && until != GrantUntil::WhileThere {
        return Err(shape("impulse face down"));
    }
    Ok(until)
}

/// The permission of the effect `of`, whose one change it is, or beside it a look (CR 406.3).
fn changes(of: &Value) -> Option<(&Value, Option<&Value>)> {
    let rule = |c, k| {
        let (name, v) = (kind(c) == Some("PlayerRule")).then(|| only(args(c)))??;
        (name == k).then_some(v)
    };
    match of.get("changes")?.arr()? {
        [p] => Some((rule(p, "PlayPermission")?, None)),
        [a, b] => {
            let (l, p) = match rule(a, "Visibility") {
                Some(l) => (l, b),
                None => (rule(b, "Visibility")?, a),
            };
            Some((rule(p, "PlayPermission")?, Some(l)))
        }
        _ => None,
    }
}

/// Whether the look beside the permission `p` is at its own cards for its own player
/// (CR 406.3); any other look refuses.
fn looks(p: &Value, look: Option<&Value>) -> Result<bool, Refusal> {
    let deny = || shape("impulse face down");
    let Some(look) = look else {
        return Ok(false);
    };
    crate::lower::statics::check_keys(look, &["audience", "objects"]).map_err(|_| deny())?;
    let same = look.get("objects").is_some() && look.get("objects") == p.get("cards");
    if !same || look.get("audience").and_then(Value::str) != Some("AffectedPlayer") {
        return Err(deny());
    }
    Ok(true)
}

/// Whether the permission of the effect `of` names one card of its result.
fn names_one(of: &Value) -> bool {
    changes(of).is_some_and(|(p, _)| p.get("cards").and_then(kind) == Some("One"))
}

/// Whether the permission of the effect `of` is for a number of its cards together, not for each of them.
fn of_all(of: &Value) -> bool {
    changes(of).is_some_and(|(p, _)| named::count(p) != Some(GrantCount::Each))
}

/// Whether `inst` is a permission over the cards the result `r` of the move before it is.
fn reads(inst: &Value, r: i64) -> bool {
    let op = args(inst)
        .get("operation")
        .filter(|_| kind(inst) == Some("Effect"));
    let of = op
        .filter(|o| kind(o) == Some("CreateContinuousEffect"))
        .map(args);
    let cards = of.and_then(changes).and_then(|(p, _)| p.get("cards"));
    cards.and_then(named::cards_of).and_then(Value::int) == Some(r)
}

/// The permission after the exile at `i` and the result it reads: the next
/// instruction, or the one after a pick of one of the exiled cards by the
/// controller (CR 608.2d), whose result the permission then names. The flag
/// is whether a pick stood between.
pub(in crate::lower) fn permission_after<'a>(
    ins: &'a [Value],
    i: usize,
    top: &Top<'_>,
) -> Option<(&'a Value, i64, bool)> {
    let next = ins.get(i + 1)?;
    let over = |n: &Value, r| reads(n, r) || play_them(n, r);
    if over(next, top.result) {
        return Some((next, top.result, false));
    }
    let res = pick_of(next, top.result)?;
    let after = ins.get(i + 2).filter(|n| over(n, res))?;
    Some((after, res, true))
}

/// Whether `inst` is "you may play them", any number of the cards result `r` exiled,
/// with no window and at their cost (module docs).
fn play_them(inst: &Value, r: i64) -> bool {
    let a = args(
        args(inst)
            .get("operation")
            .filter(|o| kind(o) == Some("PlayCards"))
            .unwrap_or(&Value::Null),
    );
    let word = |k: &str| a.get(k).and_then(Value::str);
    let actor = a.get("actor").filter(|p| kind(p) == Some("One")).map(args);
    let zone = a
        .get("cards")
        .filter(|c| kind(c) == Some("InZone"))
        .map_or(&Value::Null, args);
    let cards = zone.get("objects").unwrap_or(&Value::Null);
    let normal = crate::lower::play::plain_terms(a).is_some_and(|(cost, exiled)| {
        cost.str() == Some("Normal") && matches!(exiled, Value::Bool(false))
    });
    normal
        && (word("action"), word("count")) == (Some("Either"), Some("AnyNumber"))
        && actor.and_then(kind) == Some("AbilityController")
        && zone.get("zone").and_then(Value::str) == Some("Exile")
        && kind(cards) == Some("Transition")
        && args(cards).get("phase").and_then(Value::str) == Some("After")
        && args(cards).get("result").and_then(Value::int) == Some(r)
}

/// The result of an instruction that has the controller choose exactly one of
/// the cards of result `r` ("choose one of them").
fn pick_of(inst: &Value, r: i64) -> Option<i64> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = a
        .get("operation")
        .filter(|o| kind(o) == Some("ChooseObjects"))?;
    let c = args(op);
    let one = c
        .get("count")?
        .get("AsManyAsCan")
        .is_some_and(|n| kind(n) == Some("Constant") && args(n).int() == Some(1));
    let free = c
        .get("constraints")
        .is_none_or(|x| x.is_null() || x.arr().is_some_and(<[_]>::is_empty));
    let objs = c.get("objects")?;
    let of_r = kind(objs) == Some("Transition")
        && args(objs).get("result").and_then(Value::int) == Some(r)
        && args(objs).get("phase").and_then(Value::str) == Some("After");
    let you = kind(c.get("player")?) == Some("AbilityController");
    (one && free && of_r && you).then(|| a.get("result").and_then(Value::int))?
}

/// An instruction that exiles the top cards of one library.
pub(in crate::lower) struct Top<'a> {
    /// How many: the count node.
    count: &'a Value,
    /// Whose library: the player node.
    owner: &'a Value,
    /// The instruction's result id.
    pub(in crate::lower) result: i64,
    /// They are exiled face down (CR 406.3).
    face_down: bool,
}

/// The [`Top`] of a `ForEachPlayer` whose body is exactly the exile of the top
/// cards of the loop's player's library (CR 608.2c, 101.4).
fn each(inst: &Value) -> Option<Top<'_>> {
    if kind(inst) != Some("ForEachPlayer") {
        return None;
    }
    let a = args(inst);
    let [one] = a.get("body")?.get("instructions")?.arr()? else {
        return None;
    };
    let top = take(one).filter(|t| kind(t.owner) == Some("Bound"))?;
    let own = args(top.owner).int()? == a.get("binding").and_then(Value::int)?;
    own.then_some(top)
}

/// The [`Top`] of an exile, alone, in a loop or in a choice.
fn top_of(inst: &Value) -> Option<Top<'_>> {
    exile(inst).or_else(|| each(inst)).or_else(|| lone(inst))
}

/// The [`Top`] of a controller's `Optional` holding only such an exile.
fn lone(inst: &Value) -> Option<Top<'_>> {
    let a = args(inst);
    let [one] = a.get("body")?.get("instructions")?.arr()? else {
        return None;
    };
    let mine = |v: &Value| kind(v) == Some("AbilityController");
    (kind(inst) == Some("Optional") && mine(a.get("decider")?))
        .then(|| exile(one))?
        .filter(|t| mine(t.owner))
}

/// The loop `inst` with `one` as its whole body.
fn with_body(inst: &Value, one: Value) -> Value {
    let mut out = inst.clone();
    if let Value::Obj(m) = &mut out
        && let Some((_, Value::Obj(a))) = m.iter_mut().find(|(k, _)| *k == "args")
        && let Some((_, Value::Obj(b))) = a.iter_mut().find(|(k, _)| *k == "body")
        && let Some((_, ins)) = b.iter_mut().find(|(k, _)| *k == "instructions")
    {
        *ins = Value::Arr(vec![one]);
    }
    out
}

/// The [`Top`] of an instruction outside a loop: the library is the
/// controller's, the triggering event's player's or a target's.
pub(in crate::lower) fn exile(inst: &Value) -> Option<Top<'_>> {
    take(inst).filter(|t| {
        matches!(
            kind(t.owner),
            Some("AbilityController" | "EventSubject" | "Target")
        )
    })
}

/// The [`Top`] of an instruction that exiles the top cards of one player's
/// library (CR 406.1, 401.2).
fn take(inst: &Value) -> Option<Top<'_>> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let r = a.get("result").and_then(Value::int)?;
    let op = a.get("operation")?;
    if kind(op) != Some("Move") {
        return None;
    }
    let m = args(op);
    let dest = m.get("destination")?.get("Exile")?;
    let face_down = match dest.get("visibility").and_then(Value::str) {
        Some("FaceUp") => false,
        Some("FaceDown") => true,
        _ => return None,
    };
    if !plain(dest.get("arrival")?) {
        return None;
    }
    if !m
        .get("qualifiers")
        .is_none_or(|q| q.arr().is_some_and(<[_]>::is_empty) || q.is_null())
    {
        return None;
    }
    let take = m.get("objects")?;
    if kind(take) != Some("Take") {
        return None;
    }
    let t = args(take);
    if t.get("from").and_then(Value::str) != Some("Top") {
        return None;
    }
    let count = t.get("count")?;
    if !counted(count) || mentions(count, r) {
        return None;
    }
    let zone = t.get("objects")?;
    let z = args(zone);
    let scope = z.get("scope")?.get("Players")?;
    let you = scope.get("players")?;
    let theirs = kind(zone) == Some("Zone")
        && kind(z) == Some("Card")
        && kind(z.get("filter")?) == Some("Any")
        && scope.get("zone").and_then(Value::str) == Some("Library")
        && kind(you) == Some("One");
    theirs.then_some(Top {
        count,
        owner: args(you),
        result: r,
        face_down,
    })
}

/// Whether `count` is a kind of number this lane takes (the shared lowering
/// then reads it as the instruction runs, CR 608.2h): a constant, a count of
/// objects, the opponents you attacked, a property of one object, X and a sum,
/// difference or product of those, and a count of kinds or a sum over a set.
/// Any other kind refuses by its own name.
fn counted(count: &Value) -> bool {
    match kind(count) {
        Some("Constant") => args(count).int().is_some_and(|n| n >= 0),
        // "That many": the damage of the trigger's event (CR 603.2, 120.3).
        Some("CountObjects" | "ObjectProperty" | "AnnouncedX" | "EventAmount") => true,
        // CR 701.38b: the votes for a word (`players::vote`).
        Some("BoundValue") => true,
        // CR 120.10: the excess damage an earlier instruction dealt (`crate::lower::excess`).
        Some("CountDistinct" | "Aggregate" | "CountCounters" | "ExcessDamage") => true,
        Some("CountPlayers") => kind(args(count)) == Some("OpponentsAttackedBy"),
        Some("Add" | "Subtract" | "Multiply") => {
            args(count).arr().is_some_and(|xs| xs.iter().all(counted))
        }
        _ => false,
    }
}

/// Whether an arrival changes nothing about how the card enters.
fn plain(arrival: &Value) -> bool {
    ["counters", "states"].iter().all(|k| {
        arrival
            .get(k)
            .is_none_or(|v| v.arr().is_some_and(<[_]>::is_empty) || v.is_null())
    })
}

/// Whether `v` holds a `Result` or `Transition` node of result `r`.
pub(in crate::lower) fn mentions(v: &Value, r: i64) -> bool {
    match v {
        Value::Obj(m) => {
            (matches!(kind(v), Some("Result" | "Transition"))
                && args(v).get("result").and_then(Value::int) == Some(r))
                || m.iter().any(|(_, x)| mentions(x, r))
        }
        Value::Arr(xs) => xs.iter().any(|x| mentions(x, r)),
        _ => false,
    }
}

/// The one instruction of [`OP`] for `top` and the effect `of` that gives the permission, `Null` for
/// one with no window ([`play_them`]).
fn instruction(top: &Top<'_>, of: Value, choose: bool) -> Value {
    let obj =
        |m: Vec<(&str, Value)>| Value::Obj(m.into_iter().map(|(k, v)| (k.to_owned(), v)).collect());
    let a = obj(vec![
        ("count", top.count.clone()),
        ("owner", top.owner.clone()),
        ("of", of),
        ("face_down", Value::Bool(top.face_down)),
        ("choose_one", Value::Bool(choose)),
    ]);
    let op = obj(vec![("args", a), ("kind", Value::Str(OP.into()))]);
    let a = obj(vec![
        ("operation", op),
        ("result", Value::Int(4_294_967_295)),
    ]);
    obj(vec![("args", a), ("kind", Value::Str("Effect".into()))])
}
