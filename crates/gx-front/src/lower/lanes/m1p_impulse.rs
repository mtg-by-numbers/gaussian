//! `gx-front::lower::lanes::m1p_impulse`: the M1P-1 lane's lowering (CR 406.1,
//! 601.2, 305.1, 611.2a, 513.1).
//!
//! "Exile the top N cards of your library. You may play them until ..." is
//! two instructions of the release: a `Move` of `Take { Top, N, your library }`
//! to face-up exile (result `r`), then a `CreateContinuousEffect` over the
//! controller whose one change is a `PlayPermission` of `Either` (play = cast
//! or land) for the cards of that result (`One(Result { index 0, After, r })`,
//! `Transition { After, r }`, or the cards of exile in `InSet(Transition {
//! After, r })`) from exile, `filter` `Any`. The count is a constant or a
//! number the shared lowering reads, read as the instruction runs (CR 608.2h)
//! and never below zero (CR 107.1b). The kinds taken: a count of objects ("the
//! top X cards, where X is the number of ..."), the opponents you attacked this
//! turn, a property of one object (power, mana value), X as announced, a count of
//! kinds or a sum over a set, and a sum, difference or product of those.
//! The number may not read the result of this same exile; any other kind refuses by name.
//!
//! | `duration` | `PlayUntil` | CR |
//! |---|---|---|
//! | `EndOfTurn` | `ThisTurn` | 611.2a |
//! | `UntilEndOfNextTurn(AbilityController)` | `EndOfYourNextTurn` | 611.2a |
//! | `UntilNext { EndStepBegins, AbilityController }` | `YourNextEndStep` | 513.1 |
//!
//! The held form (CR 611.2a, 400.7, 609.4b, 406.3) lowers to
//! [`Library::ExileHeld`]: the library may be the event's player's or a
//! target's (the cards stay their owner's), the permission's `action` may be
//! `CastSpell` (cast only), its `terms` may hold a `Normal` cost and `spend_as`
//! `AnyColor` (mana of any colour, not {C}) or `AnyType` (mana of any type), and the `duration` may be
//! `WhileExiled` or `WhileAnyExiled` of the exile's result (a mark per card
//! that ends only when the card leaves exile, so the two are one rule). Cast
//! only and any type lower only with that duration; another library lowers
//! with the three windows above and `Either`. The held form also takes the
//! terms' `condition` "during any turn you attacked with a [filter]" (#4402,
//! CR 508.1a): this turn's `Attacks` of objects you control that pass a filter
//! of the watched kind (`m1p_history::held_condition`), at least 1. Any other
//! term (another condition, a limit, an added cost, a granted effect, flash, a look) keeps
//! `shape:impulse permission`.
//!
//! A face-down exile (CR 406.3) lowers only when the same effect also lets the
//! player it gives the permission to look at the same cards (a `Visibility`
//! change of audience `AffectedPlayer` beside the `PlayPermission`), and only
//! held: `face_down`. Without the look, with a look at other cards or for
//! another audience, or with a window that ends on time, it refuses
//! `shape:impulse face down`, as does a look beside a face-up exile.
//!
//! One permission after a loop: a `ForEachPlayer` whose body is exactly the
//! exile from the loop's player's library, then the permission over the
//! `Transition` of its result (the cards of every pass): each card gets its own
//! mark, so one permission over all and one per card are the same rule (CR
//! 611.2a, 400.7). With any other instruction in the body the pair is not matched.
//!
//! The pair is one effect with no result of its own, so the `ability` hook
//! rewrites every body (a spell, a trigger or an activated ability's own, a
//! modal option, a conditional's branch, a granted ability's) holding a pair
//! into one instruction of the lane's own operation kind `ImpulseExile`, and
//! the `effect` hook lowers that to [`Library::ExilePlayable`]. A pair whose
//! permission is any other shape (another action, origin, filter or duration)
//! refuses `shape:impulse permission`; a later instruction that reads the
//! exiled cards' result refuses `shape:impulse result`; a `Take` with no
//! permission after it keeps the shared refusal by kind. A "you may exile"
//! whose permission follows it lowers as the same effect inside the choice.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use super::m1_thisway::body_map_with;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerRef;
use gx_ir::library::{HeldUntil, Library, PlayUntil};

/// The parser kinds this lane lowers (joined to `lower::lowered`). Each is
/// read only by the shared effects that refuse an unknown shape by name.
pub const KINDS: &[&str] = &[
    "ObjectSet::Take",
    "ObjectFilter::InSet",
    "SequenceEnd::Top",
    "Duration::UntilEndOfNextTurn",
    "Duration::UntilNext",
    "Duration::WhileExiled",
    "Duration::WhileAnyExiled",
];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// Whether kind `k` is lowered here inside ability `a`: every `ChooseObjects`
/// is the pick of a matched exile, pick and permission ([`permission_after`]),
/// so no other choice slips past the judge.
fn exempt(a: &Value, k: &str) -> bool {
    k == "Operation::ChooseObjects" && picks_only(a)
}

/// Whether every `ChooseObjects` under `v` stands between an exile and its
/// permission.
fn picks_only(v: &Value) -> bool {
    if let Some(xs) = v.arr() {
        let mut i = 0;
        while i < xs.len() {
            let top = exile(&xs[i]).or_else(|| each(&xs[i]));
            if let Some(top) = top
                && matches!(permission_after(xs, i, &top), Some((_, _, true)))
            {
                i += 3;
                continue;
            }
            if !picks_only(&xs[i]) {
                return false;
            }
            i += 1;
        }
        return true;
    }
    kind(v) != Some("ChooseObjects") && v.obj().is_none_or(|kv| kv.iter().all(|(_, x)| picks_only(x)))
}

/// The lane's own operation kind a rewritten pair carries.
pub(super) const OP: &str = "ImpulseExile";

/// An ability holding a pair, lowered from a copy with the pair rewritten.
fn ability(a: &Value) -> Answer<Ability> {
    // CR 603.7c: "those cards that are still exiled", read by a delayed trigger, is held first.
    let held = match body_map_with(a, &super::m1p_delayed::held_after) {
        Ok(h) => h,
        Err(e) => return Some(Err(e)),
    };
    match rewrite(held.as_ref().unwrap_or(a)) {
        Ok(Some(copy)) => Some(super::fold_credit::lowered(a, &copy, super::fold_credit::impulse)),
        Ok(None) => None,
        Err(e) => Some(Err(e)),
    }
}

/// The rewritten `ImpulseExile` as an effect.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k != OP {
        return None;
    }
    let n = match a.get("count") {
        Some(c) => crate::lower::filter::number(c),
        None => Err(shape("impulse permission")),
    };
    let flag = |k: &str| matches!(a.get(k), Some(Value::Bool(true)));
    let (cast_only, any_mana, any_colour) = (flag("cast_only"), flag("any"), flag("colour"));
    let face_down = flag("face_down");
    let until = match a.get("until").and_then(Value::str) {
        Some("this") => HeldUntil::ThisTurn,
        Some("next") => HeldUntil::EndOfYourNextTurn,
        Some("end") => HeldUntil::YourNextEndStep,
        Some("held") => HeldUntil::WhileExiled,
        _ => return Some(Err(shape("impulse permission"))),
    };
    let condition = match a.get("condition").filter(|c| !c.is_null()) {
        Some(c) => match super::m1p_history::held_condition(c) {
            Ok(c) => Some(c),
            Err(e) => return Some(Err(e)),
        },
        None => None,
    };
    if until != HeldUntil::WhileExiled && face_down {
        return Some(Err(shape("impulse face down")));
    }
    // Mana of any type or colour and a condition need the permission's own mark.
    if until != HeldUntil::WhileExiled && (any_mana || any_colour || condition.is_some())
        || any_mana && any_colour
    {
        return Some(Err(shape("impulse permission")));
    }
    let choose = flag("choose_one");
    let owner = match a.get("owner").map(crate::lower::filter::player_ref) {
        Some(Ok(p)) => p,
        Some(Err(e)) => return Some(Err(e)),
        None => PlayerRef::You,
    };
    let n = match n {
        Ok(n) => n,
        Err(e) => return Some(Err(e)),
    };
    if choose && (owner != PlayerRef::You || until == HeldUntil::WhileExiled) {
        return Some(Err(shape("impulse choose one")));
    }
    // Today's own-library windows stay `ExilePlayable`.
    let plain = match until {
        HeldUntil::ThisTurn => Some(PlayUntil::ThisTurn),
        HeldUntil::EndOfYourNextTurn => Some(PlayUntil::EndOfYourNextTurn),
        HeldUntil::YourNextEndStep => Some(PlayUntil::YourNextEndStep),
        HeldUntil::WhileExiled => None,
    };
    Some(Ok(Effect::Library(Box::new(match plain {
        Some(until) if owner == PlayerRef::You && !cast_only => Library::ExilePlayable {
            player: PlayerRef::You,
            n,
            choose_one: choose,
            until,
        },
        _ => Library::ExileHeld {
            owner,
            n,
            player: PlayerRef::You,
            until,
            cast_only,
            any_mana,
            condition,
            any_colour,
            face_down,
        },
    }))))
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

/// An instruction array with each pair replaced by one `ImpulseExile`
/// instruction (and nested pairs rewritten); `None` when it holds none.
fn pairs(ins: &[Value]) -> Result<Option<Value>, Refusal> {
    let mut out: Vec<Value> = Vec::with_capacity(ins.len());
    let mut changed = false;
    let mut i = 0;
    while i < ins.len() {
        if let Some(top) = top_of(&ins[i])
            && let Some((next, r, chose)) = permission_after(ins, i, &top)
        {
            let window = until_of(next, r)?;
            if top.face_down != looks(next)? {
                return Err(shape("impulse face down"));
            }
            let wrapped = kind(&ins[i]) != Some("Effect");
            if kind(&ins[i]) == Some("ForEachPlayer") && !all_of(next) {
                return Err(shape("impulse permission"));
            }
            // CR 406.1, 608.2d: a pick is one card of the own library, timed.
            if chose && (wrapped || top.face_down || window.until == "held") {
                return Err(shape("impulse choose one"));
            }
            // CR 608.2c: a later reader of the result has no register here, nor
            // of the permission's own (an id under `0x8000_0000` is one something reads).
            let used = i + 2 + usize::from(chose);
            let own = args(next).get("result").and_then(Value::uint);
            if own.is_some_and(|n| n < 0x8000_0000)
                || ins[used..].iter().any(|x| mentions(x, r) || mentions(x, top.result))
            {
                return Err(shape("impulse result"));
            }
            let one = instruction(&top, &window, chose);
            out.push(if wrapped { with_body(&ins[i], one) } else { one });
            changed = true;
            i = used;
            continue;
        }
        out.push(
            rewrite(&ins[i])?
                .inspect(|_| changed = true)
                .unwrap_or_else(|| ins[i].clone()),
        );
        i += 1;
    }
    Ok(changed.then_some(Value::Arr(out)))
}

/// The permission after the exile at `i` and the result it reads: the next
/// instruction, or the one after a pick of one of the exiled cards by the
/// controller (CR 608.2d), whose result the permission then names. The flag
/// is whether a pick stood between.
pub(super) fn permission_after<'a>(ins: &'a [Value], i: usize, top: &Top<'_>) -> Option<(&'a Value, i64, bool)> {
    let next = ins.get(i + 1)?;
    if (permission_of(next).is_some() && reads(next, top.result))
        || play_cards_of(next, top.result).is_some()
    {
        return Some((next, top.result, false));
    }
    let res = pick_of(next, top.result)?;
    let after = ins.get(i + 2).filter(|n| permission_of(n).is_some() && reads(n, res))?;
    Some((after, res, true))
}

/// A bare `PlayCards` permission over the cards of exile `r` ("you may play
/// them", with no duration, normal cost, lands or spells, CR 406.1, 611.2a).
fn play_cards_of(inst: &Value, r: i64) -> Option<&Value> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let op = args(inst).get("operation")?;
    if kind(op) != Some("PlayCards") {
        return None;
    }
    let a = args(op);
    if a.get("action").and_then(Value::str) != Some("Either") {
        return None;
    }
    let actor = a.get("actor")?;
    if kind(actor) != Some("One") || kind(args(actor)) != Some("AbilityController") {
        return None;
    }
    let (cost, into_exile) = crate::lower::play::plain_terms(a)?;
    if cost.str() != Some("Normal") || !matches!(into_exile, Value::Bool(false)) {
        return None;
    }
    let count = a.get("count")?;
    let count_ok = count.str() == Some("AnyNumber")
        || crate::lower::ability::count_one(count).ok() == Some(1);
    if !count_ok {
        return None;
    }
    let node = play_cards_node(a.get("cards")?)?;
    let same = matches!(kind(node), Some("Result" | "Transition"))
        && args(node).get("result").and_then(Value::int) == Some(r)
        && args(node).get("phase").and_then(Value::str) == Some("After")
        && (kind(node) != Some("Result")
            || args(node).get("index").and_then(Value::int) == Some(0));
    same.then_some(a)
}

/// The transition or result node inside a `PlayCards` `cards` field: bare,
/// `One`, or `InZone { zone: Exile, objects }`.
fn play_cards_node(cards: &Value) -> Option<&Value> {
    if kind(cards) == Some("InZone") {
        let z = args(cards);
        return (z.get("zone").and_then(Value::str) == Some("Exile"))
            .then(|| z.get("objects"))
            .flatten();
    }
    Some(cards_node(cards))
}

/// The result of an instruction that has the controller choose exactly one of
/// the cards of result `r` ("choose one of them").
fn pick_of(inst: &Value, r: i64) -> Option<i64> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = a.get("operation").filter(|o| kind(o) == Some("ChooseObjects"))?;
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
pub(super) struct Top<'a> {
    /// How many: the count node.
    count: &'a Value,
    /// Whose library: the player node.
    owner: &'a Value,
    /// The instruction's result id.
    pub(super) result: i64,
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
pub(super) fn exile(inst: &Value) -> Option<Top<'_>> {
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
        Some("CountDistinct" | "Aggregate" | "CountCounters") => true,
        Some("CountPlayers") => kind(args(count)) == Some("OpponentsAttackedBy"),
        Some("Add" | "Subtract" | "Multiply") => args(count)
            .arr()
            .is_some_and(|xs| xs.iter().all(counted)),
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

/// The `PlayerRule` changes of an instruction that is one
/// `CreateContinuousEffect`: its `PlayPermission` and, beside it, at most one
/// `Visibility` (a look).
fn rules_of(inst: &Value) -> Option<(&Value, Option<&Value>)> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let op = args(inst).get("operation")?;
    if kind(op) != Some("CreateContinuousEffect") {
        return None;
    }
    let changes = args(op).get("changes")?.arr()?;
    if changes.iter().any(|c| kind(c) != Some("PlayerRule")) {
        return None;
    }
    let rule = |c: &'_ Value, k: &str| args(c).get(k).is_some();
    let (play, look) = match changes {
        [p] => (p, None),
        [l, p] | [p, l] if rule(l, "Visibility") && rule(p, "PlayPermission") => (p, Some(l)),
        _ => return None,
    };
    let look = look.and_then(|l| args(l).get("Visibility"));
    args(play).get("PlayPermission").map(|p| (p, look))
}

/// The `PlayPermission` of [`rules_of`] with no effect or payment of its own.
fn permission_of(inst: &Value) -> Option<&Value> {
    rules_of(inst).map(|(p, _)| p).filter(|p| {
        ["cast_effects", "counter_payment"]
            .iter()
            .all(|k| p.get(k).is_none_or(Value::is_null))
    })
}

/// Whether the permission comes with a look at its own cards for the player it
/// is given to (CR 406.3); a look at other cards, for another audience or with a
/// part this lane does not know refuses.
fn looks(inst: &Value) -> Result<bool, Refusal> {
    let deny = || shape("impulse face down");
    let Some((p, Some(look))) = rules_of(inst) else {
        return Ok(false);
    };
    crate::lower::statics::check_keys(look, &["audience", "objects"]).map_err(|_| deny())?;
    let same = look.get("objects").is_some() && look.get("objects") == p.get("cards");
    if !same || look.get("audience").and_then(Value::str) != Some("AffectedPlayer") {
        return Err(deny());
    }
    Ok(true)
}

/// Whether the permission is over every card of the exile's result, not one.
fn all_of(inst: &Value) -> bool {
    let from_perm = permission_of(inst)
        .and_then(|p| p.get("cards"))
        .is_some_and(|c| kind(cards_node(c)) == Some("Transition"));
    let from_play = (kind(inst) == Some("Effect"))
        .then(|| args(inst).get("operation"))
        .flatten()
        .filter(|op| kind(op) == Some("PlayCards"))
        .and_then(|op| play_cards_node(args(op).get("cards")?))
        .is_some_and(|n| kind(n) == Some("Transition"));
    from_perm || from_play
}

/// Whether the permission's cards are the result `r` of the exile before it.
fn reads(inst: &Value, r: i64) -> bool {
    let Some(cards) = permission_of(inst).and_then(|p| p.get("cards")) else {
        return false;
    };
    let node = cards_node(cards);
    matches!(kind(node), Some("Result" | "Transition"))
        && args(node).get("result").and_then(Value::int) == Some(r)
}

/// The node that names the exile's result inside a permission's `cards`: the
/// `One` of it, the `Transition` itself, or the `Transition` a `Zone` of cards
/// in exile is the `InSet` of (CR 406.1: the cards the move made).
fn cards_node(cards: &Value) -> &Value {
    let z = args(cards);
    let in_exile = z.get("scope").and_then(|s| s.get("Shared")).and_then(Value::str) == Some("Exile")
        && kind(z) == Some("Card");
    let set = z.get("filter").filter(|f| kind(f) == Some("InSet"));
    match (kind(cards), set) {
        (Some("Zone"), Some(f)) if in_exile => args(f),
        (Some("One"), _) => args(cards),
        _ => cards,
    }
}

/// What a pair's permission says beyond the cards: window, cast only, mana.
struct Window {
    until: &'static str,
    cast_only: bool,
    any: bool,
    colour: bool,
    /// The condition node of the terms, only with a held window.
    condition: Option<Value>,
}

/// What a permission's terms hold: mana of any type or colour (CR 609.4b), and
/// the node of a condition on the turn.
type Spend = (bool, bool);
type Terms<'a> = (Spend, Option<&'a Value>);

/// The permission's terms: `Some` when they hold only a normal cost, a
/// `spend_as` of any colour or type and a condition, `None` for any other term
/// (a limit, an added cost, an effect, flash, a look).
fn terms_of(p: &Value) -> Option<Terms<'_>> {
    let Some(terms) = p.get("terms").filter(|t| !t.is_null()) else {
        return Some(((false, false), None));
    };
    let mut any = (false, false);
    let mut condition = None;
    for (k, _) in terms.obj()? {
        // #3536: each term is checked, so read by `get` (by copy on a rewrite).
        let v = terms.get(k)?;
        let inert = v.is_null()
            || matches!(v, Value::Bool(false))
            || v.arr().is_some_and(<[_]>::is_empty);
        match (k.as_str(), v.str()) {
            _ if inert => {}
            ("cost", Some("Normal")) => {}
            ("spend_as", Some("AnyColor")) => any = (false, true),
            ("spend_as", Some("AnyType")) => any = (true, false),
            ("condition", _) => condition = Some(v),
            _ => return None,
        }
    }
    Some((any, condition))
}

/// The mana flags, cast only and the condition of a permission.
type Shape<'a> = (Spend, bool, Option<&'a Value>);

/// The permission's own shape: its terms, cards, origin and action (CR 601.2, 305.1).
fn permission_shape(p: &Value) -> Result<Shape<'_>, Refusal> {
    let deny = || shape("impulse permission");
    crate::lower::statics::check_keys(p, &["action", "cards", "filter", "origins", "terms"])
        .map_err(|_| deny())?;
    let (any, condition) = terms_of(p).ok_or_else(deny)?;
    let cards = p.get("cards").ok_or_else(deny)?;
    let node = cards_node(cards);
    // One card is `Result` index 0 after the move; many are a `Transition`.
    let phase = args(node).get("phase").and_then(Value::str) == Some("After");
    let index =
        kind(node) != Some("Result") || args(node).get("index").and_then(Value::int) == Some(0);
    let origin =
        matches!(p.get("origins").and_then(Value::arr), Some([Value::Str(z)]) if z == "Exile");
    let cast_only = match p.get("action").and_then(Value::str) {
        Some("Either") => false,
        Some("CastSpell") => true,
        _ => return Err(deny()),
    };
    if kind(p.get("filter").ok_or_else(deny)?) != Some("Any") || !origin || !phase || !index {
        return Err(deny());
    }
    Ok((any, cast_only, condition))
}

/// The window the pair's permission names, or the shape refusal for any part
/// this lane does not lower. `r` is the exile's result (`WhileExiled` names it).
fn until_of(inst: &Value, r: i64) -> Result<Window, Refusal> {
    if let Some(a) = play_cards_of(inst, r) {
        crate::lower::play::read_terms(a);
        return Ok(Window {
            until: "held",
            cast_only: false,
            any: false,
            colour: false,
            condition: None,
        });
    }
    let deny = || shape("impulse permission");
    let op = args(inst).get("operation").ok_or_else(deny)?;
    let a = args(op);
    let p = permission_of(inst).ok_or_else(deny)?;
    let ((any, colour), cast_only, condition) = permission_shape(p)?;
    let who = |v: &Value| kind(v) == Some("AbilityController");
    let affected = a
        .get("affected")
        .and_then(|x| x.get("Players"))
        .ok_or_else(deny)?;
    if kind(affected) != Some("One")
        || !who(args(affected))
        || kind(a.get("source").ok_or_else(deny)?) != Some("Source")
        || a.get("evaluation").and_then(Value::str) != Some("LiveObjects")
    {
        return Err(deny());
    }
    let d = a.get("duration").ok_or_else(deny)?;
    let window = |until| Window {
        until,
        cast_only,
        any,
        colour,
        condition: condition.cloned(),
    };
    let held = d.get("WhileExiled").or_else(|| d.get("WhileAnyExiled"));
    if let Some(n) = held {
        // CR 611.2a, 400.7: the permission of each card ends when it leaves exile
        // whether or not another of the cards stays, so both durations are one.
        let same = matches!(kind(n), Some("Result" | "Transition"))
            && args(n).get("result").and_then(Value::int) == Some(r)
            && args(n).get("phase").and_then(Value::str) == Some("After");
        return if same { Ok(window("held")) } else { Err(deny()) };
    }
    // The windows that end on time hold no any type: the mark that carries
    // them has no bit for it. Cast only has one (CR 601.2, 305.1).
    if any || colour || condition.is_some() {
        return Err(deny());
    }
    if d.str() == Some("EndOfTurn") {
        return Ok(window("this"));
    }
    if let Some(p) = d.get("UntilEndOfNextTurn")
        && who(p)
    {
        return Ok(window("next"));
    }
    if let Some(u) = d.get("UntilNext")
        && u.get("point").and_then(Value::str) == Some("EndStepBegins")
        && let Some(players) = u.get("players")
        && kind(players) == Some("One")
        && who(args(players))
    {
        return Ok(window("end"));
    }
    Err(deny())
}

/// Whether `v` holds a `Result` or `Transition` node of result `r`.
fn mentions(v: &Value, r: i64) -> bool {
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

/// The one `ImpulseExile` instruction for `top` and the permission's `window`.
fn instruction(top: &Top<'_>, window: &Window, choose: bool) -> Value {
    let obj =
        |m: Vec<(&str, Value)>| Value::Obj(m.into_iter().map(|(k, v)| (k.to_owned(), v)).collect());
    obj(vec![
        ("kind", Value::Str("Effect".into())),
        (
            "args",
            obj(vec![
                ("result", Value::Int(4_294_967_295)),
                (
                    "operation",
                    obj(vec![
                        ("kind", Value::Str(OP.into())),
                        (
                            "args",
                            obj(vec![
                                ("count", top.count.clone()),
                                ("owner", top.owner.clone()),
                                ("until", Value::Str(window.until.into())),
                                ("cast_only", Value::Bool(window.cast_only)),
                                ("any", Value::Bool(window.any)),
                                ("colour", Value::Bool(window.colour)),
                                ("face_down", Value::Bool(top.face_down)),
                                ("choose_one", Value::Bool(choose)),
                                ("condition", window.condition.clone().unwrap_or(Value::Null)),
                            ]),
                        ),
                    ]),
                ),
            ]),
        ),
    ])
}
