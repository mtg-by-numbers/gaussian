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
//! number the shared lowering reads (a count of objects: "the top X cards,
//! where X is the number of ..."), read as the instruction runs.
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
//! The pair is one effect with no result of its own, so the `ability` hook
//! rewrites every body (a spell, a trigger or an activated ability's own, a
//! modal option, a conditional's branch, a granted ability's) holding a pair
//! into one instruction of the lane's own operation kind `ImpulseExile`, and
//! the `effect` hook lowers that to [`Library::ExilePlayable`]. A pair whose
//! permission is any other shape (another action, origin, filter or duration)
//! refuses `shape:impulse permission`; a later instruction that reads the
//! exiled cards' result refuses `shape:impulse result`; a `Take` with no
//! permission after it keeps the shared refusal by kind. The "choose one of
//! them" form has no parse tree in the release yet and refuses with the
//! other kinds.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::ability as lower_ability;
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
    ..Hooks::NONE
};

/// The lane's own operation kind a rewritten pair carries.
const OP: &str = "ImpulseExile";

/// An ability holding a pair, lowered from a copy with the pair rewritten.
fn ability(a: &Value) -> Answer<Ability> {
    match rewrite(a) {
        Ok(Some(copy)) => Some(lower_ability(&copy)),
        Ok(None) => None,
        Err(e) => Some(Err(e)),
    }
}

/// The rewritten `ImpulseExile` operation as an effect.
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
    // Cast only, mana of any type or colour and a condition need the permission's own mark.
    if until != HeldUntil::WhileExiled && (cast_only || any_mana || any_colour || condition.is_some())
        || any_mana && any_colour
    {
        return Some(Err(shape("impulse permission")));
    }
    let owner = match a.get("owner").map(crate::lower::filter::player_ref) {
        Some(Ok(p)) => p,
        Some(Err(e)) => return Some(Err(e)),
        None => PlayerRef::You,
    };
    let n = match n {
        Ok(n) => n,
        Err(e) => return Some(Err(e)),
    };
    // Today's own-library windows stay `ExilePlayable`.
    let plain = match until {
        HeldUntil::ThisTurn => Some(PlayUntil::ThisTurn),
        HeldUntil::EndOfYourNextTurn => Some(PlayUntil::EndOfYourNextTurn),
        HeldUntil::YourNextEndStep => Some(PlayUntil::YourNextEndStep),
        HeldUntil::WhileExiled => None,
    };
    Some(Ok(Effect::Library(Box::new(match plain {
        Some(until) if owner == PlayerRef::You => Library::ExilePlayable {
            player: PlayerRef::You,
            n,
            choose_one: false,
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
            face_down: false,
        },
    }))))
}

/// `v` with every pair under it rewritten; `Ok(None)` when it holds none.
fn rewrite(v: &Value) -> Result<Option<Value>, Refusal> {
    match v {
        Value::Obj(m) => {
            let mut out = m.clone();
            let mut changed = false;
            for (k, x) in &mut out {
                let swapped = match (k.as_str(), &*x) {
                    ("instructions", Value::Arr(ins)) => pairs(ins)?,
                    _ => None,
                };
                let swapped = match swapped {
                    Some(n) => Some(n),
                    None => rewrite(x)?,
                };
                if let Some(new) = swapped {
                    *x = new;
                    changed = true;
                }
            }
            Ok(changed.then_some(Value::Obj(out)))
        }
        Value::Arr(xs) => {
            let mut out = xs.clone();
            let mut changed = false;
            for x in &mut out {
                if let Some(new) = rewrite(x)? {
                    *x = new;
                    changed = true;
                }
            }
            Ok(changed.then_some(Value::Arr(out)))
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
        if let Some((count, owner, r)) = exile(&ins[i])
            && let Some(next) = ins.get(i + 1).filter(|n| permission_of(n).is_some())
            && reads(next, r)
        {
            let window = until_of(next, r)?;
            // CR 608.2c: a later instruction naming the result reads cards
            // this lane's one effect has no register for.
            if ins[i + 2..].iter().any(|x| mentions(x, r)) {
                return Err(shape("impulse result"));
            }
            out.push(instruction(count.clone(), owner.clone(), &window));
            changed = true;
            i += 2;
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

/// The count node, the library's player node and the result id of an
/// instruction that exiles the top cards of a library face up (CR 406.1,
/// 401.2): the controller's, the triggering event's player's or a target's.
fn exile(inst: &Value) -> Option<(&Value, &Value, i64)> {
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
    if dest.get("visibility").and_then(Value::str) != Some("FaceUp") || !plain(dest.get("arrival")?)
    {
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
    match kind(count) {
        Some("Constant") => {
            args(count).int().filter(|n| *n >= 0)?;
        }
        Some("CountObjects") => {}
        _ => return None,
    }
    let zone = t.get("objects")?;
    let z = args(zone);
    let scope = z.get("scope")?.get("Players")?;
    let you = scope.get("players")?;
    let theirs = kind(zone) == Some("Zone")
        && kind(z) == Some("Card")
        && kind(z.get("filter")?) == Some("Any")
        && scope.get("zone").and_then(Value::str) == Some("Library")
        && kind(you) == Some("One")
        && matches!(
            kind(args(you)),
            Some("AbilityController" | "EventSubject" | "Target")
        );
    theirs.then_some((count, args(you), r))
}

/// Whether an arrival changes nothing about how the card enters.
fn plain(arrival: &Value) -> bool {
    ["counters", "states"].iter().all(|k| {
        arrival
            .get(k)
            .is_none_or(|v| v.arr().is_some_and(<[_]>::is_empty) || v.is_null())
    })
}

/// The `PlayPermission` of an instruction that is one
/// `CreateContinuousEffect` with one `PlayerRule` change.
fn permission_of(inst: &Value) -> Option<&Value> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let op = args(inst).get("operation")?;
    if kind(op) != Some("CreateContinuousEffect") {
        return None;
    }
    let [change] = args(op).get("changes")?.arr()? else {
        return None;
    };
    if kind(change) != Some("PlayerRule") {
        return None;
    }
    args(change).get("PlayPermission").filter(|p| {
        ["cast_effects", "counter_payment"]
            .iter()
            .all(|k| p.get(k).is_none_or(Value::is_null))
    })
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

/// What a pair's permission says beyond the cards: the window, whether it casts
/// only and whether mana of any type pays.
struct Window {
    until: &'static str,
    cast_only: bool,
    any: bool,
    colour: bool,
    /// The condition node of the terms, only with a held window.
    condition: Option<Value>,
}

/// What a permission's terms hold: mana of any type or of any colour (CR
/// 609.4b: the two are not alike, {C} is no colour), and the node of a
/// condition on the turn.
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
    for (k, v) in terms.obj()? {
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

/// What a permission's shape holds: the mana flags, cast only and the condition.
type Shape<'a> = (Spend, bool, Option<&'a Value>);

/// The permission's own shape: its terms, cards, origin and action. Returns the
/// any-type and any-colour flags, the cast-only flag (CR 601.2, 305.1) and the condition.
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

/// The window the pair's permission names, or the shape refusal when any part
/// of the permission is not the one this lane lowers (CR 601.2, 305.1). `r` is
/// the exile's result: a `WhileExiled` duration names it too.
fn until_of(inst: &Value, r: i64) -> Result<Window, Refusal> {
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
    // The windows that end on time hold no cast only and no any type: the
    // mark that carries them has no bit for either.
    if cast_only || any || colour || condition.is_some() {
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

/// The one `ImpulseExile` instruction for the `count` node's cards of
/// `owner`'s library and the permission's `window`.
fn instruction(count: Value, owner: Value, window: &Window) -> Value {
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
                                ("count", count),
                                ("owner", owner),
                                ("until", Value::Str(window.until.into())),
                                ("cast_only", Value::Bool(window.cast_only)),
                                ("any", Value::Bool(window.any)),
                                ("colour", Value::Bool(window.colour)),
                                ("condition", window.condition.clone().unwrap_or(Value::Null)),
                            ]),
                        ),
                    ]),
                ),
            ]),
        ),
    ])
}
