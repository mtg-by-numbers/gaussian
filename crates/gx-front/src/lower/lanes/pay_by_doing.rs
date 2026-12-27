//! `gx-front::lower::lanes::pay_by_doing`: "you may [do something]; if you do,
//! [effect]" where the thing done is an action of the controller, not a cost
//! (CR 118.12, 121.3, 608.2c, 608.2d).
//!
//! The release spells it as an optional `PayCost` of the controller with one
//! cost part, a `Draw` or a `PlayerAction`, then an `If` on it with an empty
//! else arm. An action is done, not paid, so the shared lowering refuses both
//! parts. The lane reads the pair in any instruction list and lowers it to one
//! [`Effect::May`] over the action and the `then` arm, as a plain "you may"
//! around both steps does (608.2d): one question, nothing after it on a no
//! (608.2c), a draw from an empty library still chosen (121.3).
//!
//! The action is one the controller does: a draw, a gain or loss of life,
//! damage, a token, a counter or a pump, a destroy or a move, naming no object
//! but the source and the ability's targets; a discard of cards from the hand
//! (a count or the whole hand, which a later step may read, 608.2c); or one card
//! chosen from the hand and moved; or an attach of the source to a target (CR
//! 701.3a); or a search of the controller's library whose found cards are revealed or moved and the library shuffled (CR 118.12b: the
//! "if you do" reads the choice to search, whatever was found). A target may be gone when the question
//! comes: the compile then asks nothing and runs no step (118.3, 608.2d). A
//! chosen, observed or recorded object outside that one pick, or the event's
//! subject, keeps its refusal, as do a payment that is not optional, another
//! payer, a second cost part and a second payment (or a read of one) in the
//! list.
//!
//! The action may be the controller's choice of a colour that the steps after
//! it read: the shared colour lane lowers the
//! choice and the steps that read it to one pick list inside the `May`, so the
//! question comes first and a no chooses nothing (CR 608.2c, 608.2d). The choice
//! of another player keeps its refusal.
//!
//! "If you don't" is the same pair read the other way: the `If` is a `Not` of
//! the payment, or has an `otherwise` arm of its own. The lane lowers that to
//! one [`Effect::MayElse`] whose second list is what a no does, which also runs
//! when nothing could be chosen (608.2d). A discard or a pick of cards among
//! the actions has no else arm: the steps after it read what it moved. The
//! one exception is the pick of one card from among those an earlier mill
//! milled and its move to the hand (a land card among them, with a second
//! list for a no): the pick is the one pick list, and the
//! else arm runs when no card moved, a done or nothing to pick (608.2d).
//!
//! A payment by another player, the controller of a target ("destroy it unless
//! its controller has it deal 2 damage to them"), is one [`Effect::MayByElse`]
//! asking that player: the damage dealt to them alone is the action, and what
//! "if they don't" says is the second list (CR 118.12, 608.2c, 608.2d).
//!
//! The controller of a target may pay by discarding cards that no later step
//! reads ("counter it unless its controller discards their hand"), and a target
//! opponent may have the controller create tokens whose recipe has abilities of
//! its own (their picks are the token's, CR 111.4): the same `MayByElse`.
//!
//! A target player may make the payment as well, either by having the source
//! deal damage to them or by having the controller draw or make a token: the
//! same `MayByElse`, asking that player, whose action is their own or the
//! controller's.
//!
//! "You may forage; if you do, ..." is no pair this lane lowers: the shared cost
//! lowering takes the `PlayerAction` of the one `Keyword(Forage)` as the forage
//! cost part (CR 701.61a), and the lane only lets the census pass it. The same
//! holds for an activated ability's "put a card from your hand on top of your
//! library" cost part (CR 118.3, 400.3, 602.2b).
//!
//! The doer may be a player the ability targets ("you may have target player
//! lose 3 life"): the controller makes the choice, the actions on that player
//! alone are one `May` as before.
//!
//! A mandatory payment by a target player or the triggering event's player
//! whose one action is an indefinite `SetController` to that player on a target
//! or the source, followed by "if they do" with no else arm, lowers to one
//! [`Effect::GainControlThen`] (CR 613.1b, 611.2a, 608.2b, 608.2c, 609.3,
//! 800.4b): the follow-up runs only if control actually changes.

use super::Hooks;
use crate::json::Value;
use super::m1_thisway::{EFFECT, mover, with};
use crate::lower::ability::instructions;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::effect::Effect;

/// None: the two cost parts are accepted through [`exempt`], only in a pair
/// this lane lowers.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: the census exemption (`pair` is called from
/// `ability::instructions`).
pub const HOOKS: Hooks = Hooks {
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The operations an action may be: each happens whenever it is chosen.
const ACTIONS: &[&str] = &[
    "Draw",
    "GainLife",
    "LoseLife",
    "DealDamage",
    "CreateTokens",
    "CreateContinuousEffect",
    "PutCounters",
    "Destroy",
    "Move",
    "Discard",
    "Attach",
    "ChooseValue",
    "Keyword",
    "Reveal",
];

/// Nodes naming an object that is not the ability's own target or the one
/// card the action picks.
const OBJECTS: &[&str] = &["Selected", "Observed", "Recorded", "EventSubject"];
/// Same without `EventSubject`, for effects that read the event subject safely
/// (damage, continuous effects, token copies; CR 603.2, 608.2h).
const OBJECTS_NO_EV: &[&str] = &["Selected", "Observed", "Recorded"];

pub(super) fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether `v` holds a node of kind `k` anywhere.
pub(super) fn holds(v: &Value, k: &str) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(|x| holds(x, k)),
        Value::Obj(m) => kind(v) == Some(k) || m.iter().any(|(_, x)| holds(x, k)),
        _ => false,
    }
}

/// An object node from its members.
fn o(members: Vec<(&str, Value)>) -> Value {
    Value::Obj(members.into_iter().map(|(k, v)| (k.into(), v)).collect())
}

/// A `{"kind": k, "args": a}` node, or just `{"kind": k}` for a null `a`.
fn node(k: &str, a: Value) -> Value {
    let kv = ("kind", Value::Str(k.into()));
    o(if a.is_null() { vec![kv] } else { vec![kv, ("args", a)] })
}

pub(super) fn instrs(b: &Value) -> &[Value] {
    field(b, "instructions").arr().unwrap_or(&[])
}

pub(super) fn is_you(v: &Value) -> bool {
    kind(v) == Some("AbilityController")
}

/// Whether `v` is the one player, the ability's controller.
fn one_you(v: &Value) -> bool {
    kind(v) == Some("One") && is_you(args(v))
}

/// What the lane read: the action's instructions, what follows "if you do" and
/// what follows "if you don't" (empty when the text has none).
struct Plan<'a> {
    action: Vec<Value>,
    /// The payer, when it is not the controller (CR 118.12): it is asked.
    payer: Option<Value>,
    then: &'a [Value],
    declined: &'a [Value],
}

/// Whether `v` holds a node of one of `ks` other than a `Selected` of `pick`.
fn holds_other(v: &Value, ks: &[&str], pick: Option<&Value>) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(|x| holds_other(x, ks, pick)),
        Value::Obj(m) => {
            let own = kind(v).is_some_and(|k| ks.contains(&k))
                && !(kind(v) == Some("Selected") && pick.is_some_and(|p| args(v) == p));
            // A token's defined recipe holds abilities of its own, whose picks
            // are theirs (CR 111.4): the objects they name are not the action's.
            own || m.iter().any(|(k, x)| k != "Defined" && holds_other(x, ks, pick))
        }
        _ => false,
    }
}

/// The two instructions of a pick of cards from `who`'s hand and the move of
/// what was picked to a library (CR 608.2d, 400.3).
fn hand_pick_by(body: &[Value], who: &Value) -> bool {
    let [pick, put] = body else { return false };
    if kind(pick) != Some("Effect") || kind(put) != Some("Effect") {
        return false;
    }
    let (p, m) = (field(args(pick), "operation"), field(args(put), "operation"));
    let a = args(p);
    let result = field(args(pick), "result");
    let hand = field(a, "objects");
    let own_hand = kind(hand) == Some("Zone")
        && field(field(field(args(hand), "scope"), "Players"), "zone").str() == Some("Hand")
        && kind(field(field(field(args(hand), "scope"), "Players"), "players")) == Some("One")
        && args(field(field(field(args(hand), "scope"), "Players"), "players")) == who;
    kind(p) == Some("ChooseObjects")
        && field(a, "player") == who
        && super::pick_read::unconstrained(a)
        && own_hand
        && matches!(result, Value::Int(n) if *n != i64::from(u32::MAX))
        && kind(m) == Some("Move")
        && args(field(args(m), "objects")) == result
        && kind(field(args(m), "objects")) == Some("Selected")
        && !holds_other(m, OBJECTS, Some(result))
}

/// The two instructions of a pick of cards from the controller's hand and the
/// move of what was picked: "put a card from your hand on the library".
fn hand_pick(body: &[Value]) -> bool {
    hand_pick_by(body, &node("AbilityController", Value::Null))
}

/// The two instructions of choosing any number of cards from the controller's
/// hand and discarding them (CR 608.2d, 701.9b).
fn hand_discard_pick(body: &[Value]) -> bool {
    let [pick, disc] = body else { return false };
    if kind(pick) != Some("Effect") || kind(disc) != Some("Effect") {
        return false;
    }
    let (p, d) = (field(args(pick), "operation"), field(args(disc), "operation"));
    let a = args(p);
    let result = field(args(pick), "result");
    let hand = field(a, "objects");
    let own_hand = kind(hand) == Some("Zone")
        && field(field(field(args(hand), "scope"), "Players"), "zone").str() == Some("Hand")
        && one_you(field(field(field(args(hand), "scope"), "Players"), "players"));
    kind(p) == Some("ChooseObjects")
        && is_you(field(a, "player"))
        && field(a, "count").str() == Some("AnyNumber")
        && super::pick_read::unconstrained(a)
        && own_hand
        && matches!(result, Value::Int(n) if *n != i64::from(u32::MAX))
        && kind(d) == Some("DiscardObjects")
        && kind(field(args(d), "objects")) == Some("Selected")
        && args(field(args(d), "objects")) == result
}

/// A single battlefield permanent pick (`ChooseObjects` of `AsManyAsCan 1` or
/// `Exactly 1` by the controller) whose result the following `then` arm reads
/// via `Result` and not `Selected` (CR 608.2c, 608.2d).
fn battlefield_pick(body: &[Value]) -> Option<i64> {
    let [one] = body else { return None };
    let r = super::pick_read::pick_id(one)?;
    let a = args(field(args(one), "operation"));
    is_you(field(a, "player")).then_some(r)
}

/// The two instructions of a pick of one card from among the cards an earlier
/// instruction milled, and the move of it to the hand (CR 701.17a, 608.2d). No card among them to
/// pick is a no (608.2d), so "if you don't" has its else arm.
fn milled_pick(body: &[Value]) -> bool {
    let [pick, put] = body else { return false };
    if kind(pick) != Some("Effect") || kind(put) != Some("Effect") {
        return false;
    }
    let (p, m) = (field(args(pick), "operation"), field(args(put), "operation"));
    let a = args(p);
    let result = field(args(pick), "result");
    let objects = field(a, "objects");
    let after = |t: &Value| kind(t) == Some("Transition") && field(args(t), "phase").str() == Some("After");
    let milled = match kind(objects) {
        Some("Matching") => after(field(args(objects), "objects")),
        _ => after(objects),
    };
    let to_hand = field(field(args(m), "destination"), "OwnersHand");
    kind(p) == Some("ChooseObjects")
        && is_you(field(a, "player"))
        && milled
        && super::pick_read::unconstrained(a)
        && matches!(result, Value::Int(n) if *n != i64::from(u32::MAX))
        && kind(m) == Some("Move")
        && kind(field(args(m), "objects")) == Some("Selected")
        && args(field(args(m), "objects")) == result
        && !to_hand.is_null()
}

/// Whether `op` is a `Keyword` action allowed in an optional payment body:
/// gaining energy (CR 107.14) or transforming the source (CR 701.27a).
fn keyword_action_ok(a: &Value) -> bool {
    let act = field(a, "action");
    one_you(field(a, "actor"))
        && (act.get("GainEnergy").is_some()
            || act
                .get("Transform")
                .is_some_and(|t| kind(field(t, "object")) == Some("Source")))
}

/// Whether `op` is a `Reveal` of the controller's whole hand (CR 701.20a).
fn reveal_hand_ok(a: &Value) -> bool {
    let objs = field(a, "objects");
    let z = args(objs);
    kind(objs) == Some("Zone")
        && kind(z) == Some("Card")
        && kind(field(z, "filter")) == Some("Any")
        && field(z, "scope").get("Players").is_some_and(|pl| {
            field(pl, "zone").str() == Some("Hand") && one_you(field(pl, "players"))
        })
}

/// One instruction of an action: an effect of the controller on nothing but
/// the source and the ability's targets (or the event subject for damage,
/// continuous effects and token copies). When the doer is another player
/// (`aimed`), the instruction is one of a few that act on that player or on a
/// target alone.
fn action_ok(inst: &Value, aimed: Option<&Value>) -> bool {
    if kind(inst) != Some("Effect") {
        return false;
    }
    let op = field(args(inst), "operation");
    let a = args(op);
    let ok_kind = kind(op);
    if ok_kind == Some("Keyword") && (aimed.is_some() || !keyword_action_ok(a)) {
        return false;
    }
    if ok_kind == Some("Reveal") && (aimed.is_some() || !reveal_hand_ok(a)) {
        return false;
    }
    // A destroy, a move or an attach acts on a target: any other set may be empty.
    let aimed_at = !matches!(ok_kind, Some("Destroy" | "Move" | "Attach")) || holds(op, "Target");
    let who = |p: &Value| match aimed {
        None => one_you(p),
        Some(t) => kind(p) == Some("One") && args(p) == t,
    };
    // A discard no later step reads (its result is unused) is its own too.
    let unread = ok_kind == Some("Discard") && field(args(inst), "result") == &Value::Int(i64::from(u32::MAX));
    // A target or event-player doer acts on itself or on a target alone.
    let target_move = ok_kind == Some("Move")
        && kind(field(a, "objects")) == Some("One")
        && kind(args(field(a, "objects"))) == Some("Target");
    let target_dmg = ok_kind == Some("DealDamage")
        && kind(field(a, "recipients")) == Some("Objects")
        && holds(field(a, "recipients"), "Target");
    let own = aimed.is_none()
        || unread
        || target_move
        || target_dmg
        || matches!(ok_kind, Some("LoseLife" | "GainLife" | "Draw"))
        || (ok_kind == Some("DealDamage")
            && kind(field(a, "recipients")) == Some("Players")
            && who(args(field(a, "recipients"))));
    let ban = if matches!(
        ok_kind,
        Some("DealDamage" | "CreateContinuousEffect" | "CreateTokens" | "LoseLife" | "GainLife" | "Draw")
    ) {
        OBJECTS_NO_EV
    } else {
        OBJECTS
    };
    ok_kind.is_some_and(|k| ACTIONS.contains(&k))
        && own
        && aimed_at
        && a.get("players").is_none_or(who)
        && a.get("choosers").is_none_or(who)
        && !holds_other(op, ban, None)
}

/// A search of the controller's own library and what it does with the found
/// cards: the search, then a reveal, a move of what it found and a shuffle of
/// the controller's library (CR 701.23a). Choosing to search is the "may"
/// (CR 118.12b), whether or not a card is found.
fn search_action(body: &[Value]) -> bool {
    let Some((first, rest)) = body.split_first() else { return false };
    if kind(first) != Some("Effect") {
        return false;
    }
    let op = field(args(first), "operation");
    let a = args(op);
    let found = field(args(first), "result");
    let own = |k: &str| is_you(field(a, k));
    let search = kind(op) == Some("Search")
        && own("searcher")
        && own("library_owner")
        && matches!(found, Value::Int(n) if *n != i64::from(u32::MAX));
    search && rest.iter().all(|i| {
        let op = field(args(i), "operation");
        let objs = field(args(op), "objects");
        kind(i) == Some("Effect")
            && match kind(op) {
                Some("Reveal") => true,
                Some("Move") => kind(objs) == Some("Selected") && args(objs) == found,
                Some("Shuffle") => one_you(field(args(op), "players")),
                _ => false,
            }
            && !holds_other(op, &OBJECTS[1..], None)
            && (kind(objs) != Some("Selected") || args(objs) == found)
    })
}

/// The action of the optional payment `a`, or `None` when it is not one the
/// lane takes. A `Draw` part is the draw of its count.
fn action(a: &Value) -> Option<(Vec<Value>, Option<Value>)> {
    if !matches!(a.get("optional"), Some(Value::Bool(true))) {
        return None;
    }
    let payer = field(a, "player");
    if !is_you(payer) {
        return other_payer(a, payer).map(|body| (body, Some(payer.clone())));
    }
    let [part] = field(field(a, "cost"), "parts").arr()? else {
        return None;
    };
    if let Some(d) = part.get("Draw") {
        let you = node("One", node("AbilityController", Value::Null));
        let draw = o(vec![("amount", field(d, "count").clone()), ("players", you)]);
        let none = Value::Int(i64::from(u32::MAX));
        let args = o(vec![("operation", node("Draw", draw)), ("result", none)]);
        let eff = node("Effect", args);
        return Some((vec![eff], None));
    }
    if let Some(placed) = part.get("PutCounters") {
        return counters_action(placed).map(|body| (body, None));
    }
    let pa = part.get("PlayerAction")?;
    let doer = field(pa, "player");
    let other_doer = kind(doer) == Some("Target")
        || kind(doer) == Some("EventSubject")
        || (kind(doer) == Some("OwnerOf") && kind(args(doer)) == Some("EventSubject"));
    let aimed = other_doer.then_some(doer);
    if !is_you(doer) && aimed.is_none() {
        return None;
    }
    let body = instrs(field(pa, "body"));
    let own = aimed.is_none()
        && (hand_pick(body)
            || hand_discard_pick(body)
            || search_action(body)
            || milled_pick(body)
            || battlefield_pick(body).is_some());
    let ok = own || (!body.is_empty() && body.iter().all(|i| action_ok(i, aimed)));
    ok.then(|| (body.to_vec(), None))
}

/// An optional placement of a counter, then a step that follows a yes: the part is the placement
/// itself, which the controller does on the source or a target of the ability
/// (CR 122.1, 118.12). One placement is one `PutCounters` effect; the same
/// checks as any other action apply, so a chosen or recorded object keeps
/// its refusal.
fn counters_action(placed: &Value) -> Option<Vec<Value>> {
    let [one] = placed.arr()? else {
        return None;
    };
    let op = node("PutCounters", o(vec![("placements", Value::Arr(vec![one.clone()]))]));
    let none = Value::Int(i64::from(u32::MAX));
    let inst = node("Effect", o(vec![("operation", op), ("result", none)]));
    action_ok(&inst, None).then(|| vec![inst])
}

/// The body of a payment by `payer`, the controller of a target or of the
/// triggering event subject, the defending player of the source, or a target
/// player (CR 118.12): one action of that payer, or for a target player or
/// defending player also an action of the controller, or for a target player
/// putting a card from their hand on top of their library.
fn other_payer(a: &Value, payer: &Value) -> Option<Vec<Value>> {
    let of_target = kind(payer) == Some("ControllerOf")
        && matches!(kind(args(payer)), Some("Target" | "EventSubject"));
    let player = kind(payer) == Some("Target");
    let defender = kind(payer) == Some("DefendingPlayerOf") && kind(args(payer)) == Some("Source");
    if !of_target && !player && !defender {
        return None;
    }
    let [part] = field(field(a, "cost"), "parts").arr()? else {
        return None;
    };
    let pa = part.get("PlayerAction")?;
    let doer = field(pa, "player");
    let body = instrs(field(pa, "body"));
    if player && doer == payer && hand_pick_by(body, payer) {
        return Some(body.to_vec());
    }
    let aimed = if doer == payer {
        Some(payer)
    } else if (player || defender) && is_you(doer) {
        None
    } else {
        return None;
    };
    // A choice is the controller's own: another payer's yes does not make it.
    let own = !body.iter().any(|i| holds(i, "ChooseValue"));
    (own && !body.is_empty() && body.iter().all(|i| action_ok(i, aimed))).then(|| body.to_vec())
}

/// The pair at `at`, if it is exactly one in `ins`.
fn matched(ins: &[Value], at: usize) -> Option<Plan<'_>> {
    let (pay, iff) = (ins.get(at)?, ins.get(at + 1)?);
    if kind(pay) != Some("Effect") || kind(iff) != Some("If") {
        return None;
    }
    let op = field(args(pay), "operation");
    if kind(op) != Some("PayCost") {
        return None;
    }
    let (action, payer) = action(args(op))?;
    let result = field(args(pay), "result");
    let a = args(iff);
    let cond = field(a, "condition");
    let chosen = |c: &Value| kind(c) == Some("PaymentChosen") && args(c) == result;
    // "If you do": the `then` arm. "If you don't": a `Not` of the same
    // condition, whose `then` arm is what a no does (CR 608.2c).
    let (then, declined) = if chosen(cond) {
        (field(a, "then"), field(a, "otherwise"))
    } else if kind(cond) == Some("Not") && chosen(args(cond)) {
        (field(a, "otherwise"), field(a, "then"))
    } else {
        return None;
    };
    let (then, declined) = (instrs(then), instrs(declined));
    // A battlefield permanent pick (`ChooseObjects` alone) requires `then` to
    // read its `Result` (never `Selected`) and has no else arm (CR 608.2d).
    if let Some(r) = battlefield_pick(&action)
        && (!declined.is_empty()
            || !then.iter().any(|i| super::pick_read::reads(i, r, "Result"))
            || then.iter().any(|i| super::pick_read::reads(i, r, "Selected")))
    {
        return None;
    }
    // A pick of cards or a count of them, a discard among them, is read by
    // the steps that follow it: only a plain "may" has no else arm.
    // (A discard of another payer whose result nothing reads, or another
    // payer's one-card hand pick, is no such step.)
    let other_hand = payer
        .as_ref()
        .is_some_and(|p| hand_pick_by(&action, p) && then.is_empty());
    if !declined.is_empty()
        && ((payer.is_none()
            && (action.iter().any(|i| holds(i, "Discard") || holds(i, "DiscardObjects"))))
            || (!milled_pick(&action)
                && !other_hand
                && action.iter().any(|i| holds(i, "ChooseObjects"))))
    {
        return None;
    }
    // One payment in the list: a later `Paid` number counts the payments in
    // order, and this one no longer is.
    let others = ins
        .iter()
        .enumerate()
        .any(|(i, x)| i != at && i != at + 1 && (holds(x, "PayCost") || holds(x, "PaymentChosen")));
    let inner = |x: &Value| holds(x, "PayCost") || holds(x, "PaymentChosen");
    (!others && !then.iter().any(inner) && !declined.iter().any(inner))
        .then_some(Plan { action, payer, then, declined })
}

/// `v` with each `Transition` of the discard `result` marked as the effect
/// `idx`'s move (CR 608.2c, 701.9a): the "may" is that effect, and the discard
/// inside it records its cards under the "may"'s index.
fn marked(v: &Value, result: &Value, idx: i64) -> Value {
    match v {
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| marked(x, result, idx)).collect()),
        Value::Obj(m) => {
            let inner = Value::Obj(m.iter().map(|(k, x)| (k.clone(), marked(x, result, idx))).collect());
            if kind(v) == Some("Transition") && args(v).get("result") == Some(result) && v.get(EFFECT).is_none() {
                with(&inner, EFFECT, Value::Int(idx))
            } else {
                inner
            }
        }
        _ => v.clone(),
    }
}

/// `v` with each unmarked `After` `Transition` of an earlier mill (instruction
/// `at` of `ins` reads it) marked with the mill's effect index (CR 608.2c,
/// 701.17a): the action's body is a nested body, which the shared pass leaves.
fn mill_marked(v: &Value, ins: &[Value], at: usize) -> Result<Value, Refusal> {
    Ok(match v {
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| mill_marked(x, ins, at)).collect::<Result<_, _>>()?),
        Value::Obj(m) => {
            let r = args(v).get("result").and_then(Value::int);
            let after = kind(v) == Some("Transition")
                && v.get(EFFECT).is_none()
                && field(args(v), "phase").str() == Some("After");
            if after && let Some((idx, _)) = r.map(|r| mover(ins, at, r, &["Mill"])).transpose()?.flatten() {
                return Ok(with(v, EFFECT, Value::Int(idx)));
            }
            let inner = m.iter().map(|(k, x)| Ok((k.clone(), mill_marked(x, ins, at)?))).collect::<Result<_, Refusal>>()?;
            Value::Obj(inner)
        }
        _ => v.clone(),
    })
}

/// The results of the discards in an action (`Discard` and `DiscardObjects`).
fn discards(action: &[Value]) -> Vec<&Value> {
    let results = action.iter().filter_map(|i| {
        let op = field(args(i), "operation");
        matches!(kind(op), Some("Discard" | "DiscardObjects")).then(|| field(args(i), "result"))
    });
    results.filter(|r| !matches!(r, Value::Int(n) if *n == i64::from(u32::MAX))).collect()
}

/// A mandatory milled-card pick (`optional: false`, `Exactly 1`) followed by
/// an `If(Not(PaymentChosen))` fallback arm (CR 608.2c, 608.2d, 701.17a):
/// returns `(body, declined)`.
fn milled_mandatory_pair(ins: &[Value], at: usize) -> Option<(&[Value], &[Value])> {
    let (pay, iff) = (ins.get(at)?, ins.get(at + 1)?);
    let op = field(args(pay), "operation");
    if kind(pay) != Some("Effect") || kind(iff) != Some("If") || kind(op) != Some("PayCost") {
        return None;
    }
    let pa_args = args(op);
    if pa_args.get("optional") != Some(&Value::Bool(false)) || !is_you(field(pa_args, "player")) {
        return None;
    }
    let [part] = field(field(pa_args, "cost"), "parts").arr()? else {
        return None;
    };
    let pa = part.get("PlayerAction")?;
    let body = instrs(field(pa, "body"));
    if !is_you(field(pa, "player")) || !milled_pick(body) {
        return None;
    }
    let count = field(args(field(args(&body[0]), "operation")), "count");
    let exact_one = count
        .get("Exactly")
        .is_some_and(|n| kind(n) == Some("Constant") && args(n).int() == Some(1));
    let iff_a = args(iff);
    let cond = field(iff_a, "condition");
    let not_paid = kind(cond) == Some("Not")
        && kind(args(cond)) == Some("PaymentChosen")
        && args(args(cond)) == field(args(pay), "result");
    let declined = instrs(field(iff_a, "then"));
    if !exact_one
        || !not_paid
        || declined.is_empty()
        || !instrs(field(iff_a, "otherwise")).is_empty()
    {
        return None;
    }
    let has_pay = |x: &Value| holds(x, "PayCost") || holds(x, "PaymentChosen");
    let others = ins
        .iter()
        .enumerate()
        .any(|(i, x)| i != at && i != at + 1 && has_pay(x));
    (!others && !declined.iter().any(has_pay)).then_some((body, declined))
}

/// Lowers [`milled_mandatory_pair`] to `If(Count(set) == 0, declined, [choose_cards])`
/// (CR 608.2c, 608.2d, 701.17a): when no milled card matches, `declined` runs
/// with no choice; otherwise the mandatory pick runs.
fn lower_milled_mandatory(
    ins: &[Value],
    at: usize,
    body: &[Value],
    declined: &[Value],
) -> Result<Vec<Effect>, Refusal> {
    use gx_ir::flow::Cond;
    use gx_ir::value::{Cmp, Value as Num};
    let marked: Vec<Value> = body
        .iter()
        .map(|i| mill_marked(i, ins, at))
        .collect::<Result<_, _>>()?;
    let since = crate::fields::mark();
    let mut pick = instructions(&marked)?;
    let [Effect::ChooseCards(cc)] = pick.as_mut_slice() else {
        return Err(shape("milled mandatory pick"));
    };
    cc.upto = false;
    let cond = Cond::Compare(Num::Count(Box::new(cc.set.clone())), Cmp::Eq, Num::Fixed(0));
    let then = instructions(declined)?;
    if crate::fields::is_armed() {
        body.iter()
            .zip(&marked)
            .for_each(|(o, n)| crate::fields::read_rewritten(since, o, n));
    }
    Ok(vec![Effect::If {
        cond,
        then,
        otherwise: pick,
    }])
}

/// A mandatory control-transfer payment by a target player or event player
/// followed by "if they do" with no else arm (CR 613.1b, 611.2a, 608.2c):
/// returns `(payer, object, then)` and the two players the payment names, each
/// equal to the payer.
fn gain_control_pair(ins: &[Value], at: usize) -> Option<(&Value, &Value, &[Value], [&Value; 2])> {
    let (pay, iff) = (ins.get(at)?, ins.get(at + 1)?);
    let op = field(args(pay), "operation");
    if kind(pay) != Some("Effect") || kind(iff) != Some("If") || kind(op) != Some("PayCost") {
        return None;
    }
    let pa_args = args(op);
    let payer = field(pa_args, "player");
    if pa_args.get("optional") != Some(&Value::Bool(false))
        || !matches!(kind(payer), Some("Target" | "EventSubject"))
    {
        return None;
    }
    let [part] = field(field(pa_args, "cost"), "parts").arr()? else { return None };
    let pa = part.get("PlayerAction")?;
    let [inst] = instrs(field(pa, "body")) else { return None };
    let ce_op = field(args(inst), "operation");
    let ce = args(ce_op);
    let objs = field(field(ce, "affected"), "Objects");
    let obj = args(objs);
    let [ch] = field(ce, "changes").arr()? else { return None };
    let ok = field(pa, "player") == payer
        && kind(inst) == Some("Effect")
        && kind(ce_op) == Some("CreateContinuousEffect")
        && ce.get("duration").and_then(Value::str) == Some("Indefinite")
        && ce.get("evaluation").and_then(Value::str) == Some("Snapshot")
        && kind(field(ce, "source")) == Some("Source")
        && kind(objs) == Some("One")
        && matches!(kind(obj), Some("Source" | "Target"))
        && kind(ch) == Some("SetController")
        && args(ch) == payer;
    let iff_a = args(iff);
    let cond = field(iff_a, "condition");
    if !ok
        || kind(cond) != Some("PaymentChosen")
        || args(cond) != field(args(pay), "result")
        || !instrs(field(iff_a, "otherwise")).is_empty()
    {
        return None;
    }
    let then = instrs(field(iff_a, "then"));
    let has_pay = |x: &Value| holds(x, "PayCost") || holds(x, "PaymentChosen");
    let others = ins.iter().enumerate().any(|(i, x)| i != at && i != at + 1 && has_pay(x));
    let named = [field(pa, "player"), args(ch)];
    (!others && !then.iter().any(has_pay)).then_some((payer, obj, then, named))
}

/// Lowers [`gain_control_pair`] to `Effect::GainControlThen`.
fn lower_gain_control(
    payer: &Value,
    obj: &Value,
    then: &[Value],
    named: [&Value; 2],
) -> Result<Vec<Effect>, Refusal> {
    let since = crate::fields::mark();
    let to = crate::lower::filter::player_ref(payer)?;
    // CR 118.12: the doer and the new controller are the payer, so what
    // lowering the payer read is theirs, read (#3536).
    named
        .iter()
        .for_each(|n| crate::fields::read_rewritten(since, n, payer));
    let on = crate::lower::filter::obj_ref(obj)?;
    let then = instructions(then)?;
    Ok(vec![Effect::GainControlThen(to, on, then)])
}

/// The effects of the pair at `at` in `ins` and the instructions it took, or
/// `None` for any other shape (`ability::instructions`).
pub fn pair(ins: &[Value], at: usize) -> Option<(usize, Result<Vec<Effect>, Refusal>)> {
    if let Some((body, declined)) = milled_mandatory_pair(ins, at) {
        return Some((2, lower_milled_mandatory(ins, at, body, declined)));
    }
    if let Some((payer, obj, then, named)) = gain_control_pair(ins, at) {
        return Some((2, lower_gain_control(payer, obj, then, named)));
    }
    let p = matched(ins, at)?;
    // Wrong lowering (scenario mutant): the action is forced, never asked.
    let forced = crate::toggle::on("pay-by-doing-not-asked");
    // Wrong lowering (scenario mutant `else-dropped`, below): "if you don't" is lost.
    // Wrong lowering (scenario mutant): the rest happens on a no too.
    let beside = crate::toggle::on("pay-by-doing-rest-unconditional");
    // A later step that reads what a discard took names the "may"'s own index.
    let mut then = p.then.to_vec();
    let read = discards(&p.action);
    if !read.is_empty() && then.iter().any(|x| holds(x, "Transition")) {
        let idx = match crate::lower::results::start(&ins[..at]).map(i64::try_from) {
            Ok(Ok(n)) => n,
            Ok(Err(_)) => return Some((2, Err(shape("this way source")))),
            Err(e) => return Some((2, Err(e))),
        };
        then = then.iter().map(|x| read.iter().fold(x.clone(), |x, r| marked(&x, r, idx))).collect();
    }
    let mut inner = Vec::new();
    // Wrong lowering (scenario mutant): the attach is never done, only what follows it.
    let dropped = crate::toggle::on("pay-by-doing-attach-dropped");
    for i in p.action.iter().filter(|i| !(dropped && holds(i, "Attach"))) {
        match mill_marked(i, ins, at) {
            Ok(i) => inner.push(i),
            Err(e) => return Some((2, Err(e))),
        }
    }
    if !beside {
        inner.extend(then.iter().cloned());
    }
    // Wrong lowering (scenario mutant): the controller is asked, not the payer.
    let decider = match &p.payer {
        Some(_) if crate::toggle::on("pay-by-doing-asks-controller") => None,
        Some(v) => match crate::lower::filter::player_ref(v) {
            Ok(who) => Some(who),
            Err(e) => return Some((2, Err(e))),
        },
        None => None,
    };
    let since = crate::fields::mark();
    let res = if forced {
        instructions(&inner)
    } else if let Some(who) = decider {
        // CR 118.12, 608.2d: the payer is asked, not the controller.
        instructions(&inner).and_then(|e| {
            Ok(vec![if p.declined.is_empty() || crate::toggle::on("pay-by-doing-else-dropped") {
                Effect::MayBy(who, e)
            } else {
                Effect::MayByElse(who, Box::new([e, instructions(p.declined)?]))
            }])
        })
    } else if p.declined.is_empty() || crate::toggle::on("pay-by-doing-else-dropped") {
        instructions(&inner).map(|e| vec![Effect::May(e)])
    } else {
        // CR 608.2c: what "if you don't" says is a list of its own.
        instructions(&inner).and_then(|e| Ok(vec![Effect::MayElse(Box::new([e, instructions(p.declined)?]))]))
    };
    let res = res.and_then(|mut e| {
        if beside {
            e.extend(instructions(&then)?);
        }
        Ok(e)
    });
    credit((res.is_ok(), since, beside), &p, dropped, (&inner, &then));
    Some((2, res))
}

/// #3536: once the pair lowered (`ok`, since `since`), its action and the steps
/// after it lowered as their marked copies: `inner` starts with the actions
/// done, and the steps lowered are the rest of `inner`, or `then` when they run
/// beside the "may" (`beside`). Each is credited where the lowering read it.
fn credit(
    (ok, since, beside): (bool, crate::fields::Mark, bool),
    p: &Plan<'_>,
    dropped: bool,
    (inner, then): (&[Value], &[Value]),
) {
    if !ok || !crate::fields::is_armed() {
        return;
    }
    let acts: Vec<&Value> = p.action.iter().filter(|i| !(dropped && holds(i, "Attach"))).collect();
    let steps = if beside { then } else { inner.get(acts.len()..).unwrap_or(&[]) };
    let pairs = acts.into_iter().zip(inner).chain(p.then.iter().zip(steps));
    pairs.for_each(|(o, n)| crate::fields::read_rewritten(since, o, n));
}

/// The number of pairs this lane takes in `v`.
fn pairs(v: &Value) -> usize {
    match v {
        Value::Arr(xs) => {
            let own = (0..xs.len())
                .filter(|&i| {
                    matched(xs, i).is_some()
                        || gain_control_pair(xs, i).is_some()
                        || milled_mandatory_pair(xs, i).is_some()
                })
                .count();
            own + xs.iter().map(pairs).sum::<usize>()
        }
        Value::Obj(m) => m.iter().map(|(_, x)| pairs(x)).sum(),
        _ => 0,
    }
}

/// The two cost parts are lowered only in an ability holding a pair this lane
/// takes; a part left over keeps the shared lowering's refusal.
fn exempt(a: &Value, k: &str) -> bool {
    (matches!(k, "CostPart::Draw" | "CostPart::PlayerAction" | "CostPart::PutCounters") && pairs(a) > 0)
        || (k == "CostPart::PlayerAction"
            && (crate::lower::pay::holds_any_energy(a)
                || holds_forage(a)
                || holds_put_hand_top(a)))
}

/// Whether `a` is an activated ability whose cost puts a card from the
/// controller's hand on top of their library (CR 118.3, 400.3, 602.2b), which
/// the shared cost lowering takes as `CostPart::Move` to `LibraryTop`.
fn holds_put_hand_top(a: &Value) -> bool {
    kind(a) == Some("Activated")
        && field(field(args(a), "cost"), "parts")
            .arr()
            .is_some_and(|ps| {
                ps.iter().any(|p| {
                    p.get("PlayerAction")
                        .is_some_and(crate::lower::ability::is_put_hand_top_action)
                })
            })
}

/// Whether `v` holds a `PlayerAction` cost part that is the forage keyword
/// (CR 701.61a), which the shared cost lowering takes as the forage cost part.
fn holds_forage(v: &Value) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(holds_forage),
        Value::Obj(m) => {
            v.get("PlayerAction").is_some_and(crate::lower::ability::is_forage_action)
                || m.iter().any(|(_, x)| holds_forage(x))
        }
        _ => false,
    }
}
