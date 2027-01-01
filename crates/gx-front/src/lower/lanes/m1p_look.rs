//! `gx-front::lower::lanes::m1p_look`: the M1P-2 lane's lowering: looking at
//! the top of your library and arranging it (CR 701.20a, 701.20e, 401.4,
//! 701.23a).
//!
//! | Chain (a body's instructions) | Lowers to | CR |
//! |---|---|---|
//! | `LookAt(Take(1, Top, your library))` + `Optional(MoveTopCard(you, filter, your hand, reveal))` | `Library::LookArrange { n: 1, pick, take: UpTo(1), reveal, to: Hand, rest: Top }` | 701.20e, 701.20a, 401.4 |
//! | the same with the choice an optional `PayCost` of yours, then an `If` on it | the same look, then an `If` of whether it took a card | 608.2c |
//! | a `LookAt` or `Reveal` of `Take(n, Top, your library)`, a take of the looked-at cards, the rest to the graveyard or the bottom at random (read part by part by [`look_read`], which names the part it refuses: `shape:look <part>`) | `Library::LookArrange { player: You, n, pick, take, reveal, to, tapped, rest }` or `Library::RevealArrange` (a reveal) | 701.20a, 701.20e, 608.2d, 401.4 |
//! | a `Reveal` of `Take(n, Top, your library)`, a mandatory take of one card that enters the battlefield under you with one counter entry, no rest instruction | `Library::RevealArrangeCounters { n, pick, take, tapped, counter, count, rest: Stay }`, its effect answering for the `Move`'s result so a later `Transition { After }` reads it as `Created(i)` (`entered_ref`) | 701.20a, 122.6, 608.2c |
//! | `Reveal(Take(1, Top, P's library))` + `MoveTopCard(P, filter, battlefield under its owner \| P's hand)`, no `Optional` | `Library::RevealArrange { player: P, n: 1, pick, take: Exactly(1), to, rest: Top }` | 701.20a, 110.2a |
//! | right before that chain, with P the owner of object O: `Move(One(O) -> Library, Shuffled)` | the same move to the top, then `Shuffle(One(P))` | 701.24a |
//! | after a `Search` `i`: `Shuffle(you, excluding Selected(i))` + `ReorderLibrary(you, Top, Chosen, Selected(i))` | `Library::Shuffle(you)` + `Library::PutFoundOnTop(0)` | 701.23a, 401.4 |
//!
//! The chains span several instructions, and the shared lowering sees one
//! operation at a time, so the `ability` hook rewrites a copy of the ability:
//! each matched chain becomes instructions of two operations of this lane's
//! own (`GxLookArrange`, `GxPutFoundOnTop`), which the `effect` hook lowers
//! (a chain nested in an `Optional` is found at any depth). A shuffle
//! excluding the found card lowers as a plain shuffle of the library only
//! when the very next instruction puts that card on top: the shuffled-in card
//! is then back on top, the same library state (CR 401.4: the card is not
//! shuffled, then put on top). Every other shuffle excluding cards, order,
//! chooser, destination or count keeps its refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::{filter, number, player_ref};
use crate::lower::library::look::restrict_to_permanent;
use crate::lower::library::{look_read, top_else};
use crate::lower::{Refusal, args, empty, kind, null, shape};
use gx_ir::ability::Ability;
use gx_ir::effect::{Destination, Effect};
use gx_ir::filter::{Filter, PlayerRef};
use gx_ir::library::{Dest, Library, Rest, Take};

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    ..Hooks::NONE
};

/// The synthetic operation a matched look chain becomes.
pub(in crate::lower) const LOOK: &str = "GxLookArrange";
/// The synthetic operation a matched put-on-top becomes.
const TOP: &str = "GxPutFoundOnTop";

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn obj(members: Vec<(&str, Value)>) -> Value {
    Value::Obj(
        members
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect(),
    )
}

/// An `Effect` instruction of the synthetic operation `op`.
fn synthetic(op: &str, a: Value) -> Value {
    let op = obj(vec![("kind", Value::Str(op.into())), ("args", a)]);
    let a = obj(vec![("result", Value::Int(0xffff_ffff)), ("operation", op)]);
    obj(vec![("kind", Value::Str("Effect".into())), ("args", a)])
}

/// `(result, operation kind, operation arguments)` of an `Effect` instruction.
fn effect_op(inst: &Value) -> Option<(Option<i64>, &str, &Value)> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = field(a, "operation");
    Some((a.get("result").and_then(Value::int), kind(op)?, args(op)))
}

fn is_you(v: &Value) -> bool {
    kind(v) == Some("AbilityController")
}

/// `{"kind":"One","args":{"kind":"AbilityController"}}`.
fn one_you(v: &Value) -> bool {
    kind(v) == Some("One") && is_you(args(v))
}

fn selected_id(v: &Value) -> Option<i64> {
    (kind(v) == Some("Selected"))
        .then(|| args(v).int())
        .flatten()
}

/// `Zone` of the cards of one player's library: that player.
fn library_of(v: &Value) -> Option<&Value> {
    if kind(v) != Some("Zone") {
        return None;
    }
    let a = args(v);
    if !matches!(field(a, "kind").str(), Some("Card" | "Any"))
        || kind(field(a, "filter")) != Some("Any")
    {
        return None;
    }
    let p = field(a, "scope").get("Players")?;
    let one = field(p, "players");
    (field(p, "zone").str() == Some("Library") && kind(one) == Some("One")).then(|| args(one))
}

/// A `Take` of the top of a player's library: its count node and the player.
pub(crate) fn top_take_of(v: &Value) -> Option<(&Value, &Value)> {
    if kind(v) != Some("Take") {
        return None;
    }
    let a = args(v);
    if field(a, "from").str() != Some("Top") {
        return None;
    }
    library_of(field(a, "objects")).map(|p| (field(a, "count"), p))
}

/// A `Take` of the top of your library: its count node.
fn top_take(v: &Value) -> Option<&Value> {
    top_take_of(v).and_then(|(n, p)| is_you(p).then_some(n))
}

/// A plain destination's arrival (no counters, no states).
fn plain(d: &Value) -> bool {
    let arr = d.get("arrival").unwrap_or(d);
    empty(arr.get("counters")) && empty(arr.get("states"))
}

/// `LookAt(Take 1 of your library)` then `Optional(MoveTopCard to hand or the battlefield)`.
fn match_top_card(ins: &[Value], at: usize) -> Option<(usize, Value)> {
    let (_, "LookAt", la) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let count = top_take(field(la, "objects"))?;
    if !is_you(field(la, "player"))
        || kind(count) != Some("Constant")
        || args(count).int() != Some(1)
    {
        return None;
    }
    let opt = ins.get(at + 1)?;
    if kind(opt) != Some("Optional") || !is_you(field(args(opt), "decider")) {
        return None;
    }
    let [only] = field(field(args(opt), "body"), "instructions").arr()? else {
        return None;
    };
    let (_, "MoveTopCard", m) = effect_op(only)? else {
        return None;
    };
    let d = field(m, "destination");
    if !one_you(field(m, "actor")) {
        return None;
    }
    // Hand, or the battlefield under its owner (CR 701.20e, 110.2a), tapped or not.
    let (to, tapped, permanent) = if let Some(b) = d.get("Battlefield") {
        let arr = field(b, "arrival");
        let tapped = match arr.get("tapped") {
            None | Some(Value::Null | Value::Bool(false)) => false,
            Some(Value::Bool(true)) => true,
            Some(_) => return None,
        };
        if field(b, "controller").str() != Some("Owner")
            || !null(arr.get("controller"))
            || !plain(b)
        {
            return None;
        }
        ("Battlefield", tapped, true)
    } else if d.get("OwnersHand").is_some_and(plain) {
        ("Hand", false, false)
    } else {
        return None;
    };
    let reveal = matches!(m.get("reveal"), Some(Value::Bool(true)));
    let a = obj(vec![
        ("n", count.clone()),
        ("pick", field(m, "cards").clone()),
        ("take", Value::Int(1)),
        ("reveal", Value::Bool(reveal)),
        ("to", Value::Str(to.into())),
        ("tapped", Value::Bool(tapped)),
        ("rest", Value::Str("Top".into())),
        ("permanent", Value::Bool(permanent)),
    ]);
    Some((2, synthetic(LOOK, a)))
}

/// [`match_top_card`] with the choice spelled as a payment of yours, which it is not, and an `If` on it: the
/// card may be put onto the battlefield, and what follows depends on that. The `If` asks whether the look
/// took a card (CR 608.2c, 608.2d).
fn match_top_paid(ins: &[Value], at: usize) -> Option<(usize, [Value; 2])> {
    use super::entered_ref::TAKEN;
    use super::m1_thisway::{EFFECT, map_node, with};
    let (Some(paid), "PayCost", pay) = effect_op(ins.get(at + 1)?)? else {
        return None;
    };
    let [part] = field(field(pay, "cost"), "parts").arr()? else {
        return None;
    };
    let act = part.get("PlayerAction")?;
    let yours = is_you(field(pay, "player")) && is_you(field(act, "player"));
    if !yours || !matches!(pay.get("optional"), Some(Value::Bool(true))) {
        return None;
    }
    let node = |k: &str, a: Value| obj(vec![("kind", Value::Str(k.into())), ("args", a)]);
    let may = obj(vec![
        ("decider", field(act, "player").clone()),
        ("body", field(act, "body").clone()),
    ]);
    let (_, look) = match_top_card(&[ins[at].clone(), node("Optional", may)], 0)?;
    let iff = ins.get(at + 2).filter(|x| kind(x) == Some("If"))?;
    let k = i64::try_from(crate::lower::results::start(&ins[..at]).ok()?).ok()?;
    let result = vec![
        ("phase", Value::Str("Before".into())),
        ("result", Value::Int(paid)),
    ];
    let taken = with(&node("Transition", obj(result)), EFFECT, Value::Int(k));
    let some = obj(vec![
        ("comparison", Value::Str("GreaterOrEqual".into())),
        ("value", node("Constant", Value::Int(1))),
    ]);
    let took = obj(vec![
        (
            "left",
            node("CountObjects", with(&taken, TAKEN, Value::Bool(true))),
        ),
        ("test", node("Compare", some)),
    ]);
    let took = node("Compare", took);
    let asks = |c: &Value| kind(c) == Some("PaymentChosen") && args(c).int() == Some(paid);
    let cond = map_node(field(args(iff), "condition"), &mut |c| {
        Ok(asks(c).then(|| took.clone()))
    });
    let iff = with(iff, "args", with(args(iff), "condition", cond.ok()??));
    Some((3, [look, iff]))
}

/// The chain `look_read` reads at `at`: its operation, or the part it refuses.
fn match_look(ins: &[Value], at: usize) -> Option<(usize, Value)> {
    let (used, read) = look_read::read(ins, at)?;
    let a = match read {
        Ok(parts) => obj(parts),
        Err(part) => obj(vec![("refuse", Value::Str(part.into()))]),
    };
    // A take that enters with counters is read by a later instruction as the
    // result of its `Move` (CR 608.2c).
    let moved = a.get("moved").and_then(Value::int);
    let mut one = synthetic(LOOK, a);
    if let Some(r) = moved
        && let Value::Obj(m) = &mut one
        && let Some((_, Value::Obj(x))) = m.iter_mut().find(|(k, _)| k == "args")
        && let Some((_, res)) = x.iter_mut().find(|(k, _)| k == "result")
    {
        *res = Value::Int(r);
    }
    Some((used, one))
}

/// `Reveal(Take 1 of P's library)` then `MoveTopCard` by P of a passing card
/// onto the battlefield under its owner's control or into P's hand: a
/// mandatory take (CR 701.20a, 110.2a).
fn match_reveal_top(ins: &[Value], at: usize) -> Option<(usize, Value)> {
    let (_, "Reveal", ra) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let (count, who) = top_take_of(field(ra, "objects"))?;
    if kind(count) != Some("Constant") || args(count).int() != Some(1) {
        return None;
    }
    let (_, "MoveTopCard", m) = effect_op(ins.get(at + 1)?)? else {
        return None;
    };
    let actor = field(m, "actor");
    // CR 701.20a: the reveal before already showed the card, so the move's own
    // reveal flag changes nothing; a flag of another form keeps the refusal.
    let flag = matches!(m.get("reveal"), None | Some(Value::Null | Value::Bool(_)));
    if kind(actor) != Some("One") || args(actor) != who || !flag {
        return None;
    }
    let d = field(m, "destination");
    let (to, tapped, permanent) = if let Some(b) = d.get("Battlefield") {
        let arr = field(b, "arrival");
        let owner = field(b, "controller").str() == Some("Owner")
            || (is_you(who) && field(b, "controller").get("Player").is_some_and(is_you));
        let tapped = match arr.get("tapped") {
            None | Some(Value::Null | Value::Bool(false)) => false,
            Some(Value::Bool(true)) => true,
            Some(_) => return None,
        };
        if !owner || !null(arr.get("controller")) || !plain(b) {
            return None;
        }
        ("Battlefield", tapped, true)
    } else if d.get("OwnersHand").is_some_and(plain) {
        ("Hand", false, false)
    } else {
        return None;
    };
    let a = obj(vec![
        ("n", count.clone()),
        ("pick", field(m, "cards").clone()),
        ("take", Value::Str("Exactly".into())),
        ("to", Value::Str(to.into())),
        ("tapped", Value::Bool(tapped)),
        ("rest", Value::Str("Top".into())),
        ("permanent", Value::Bool(permanent)),
        ("reveal_all", Value::Bool(true)),
        ("player", who.clone()),
    ]);
    Some((2, synthetic(LOOK, a)))
}

/// A move of one object to its owner's library, shuffled, right before a
/// [`match_reveal_top`] of that library: the move to the top, then a shuffle
/// of the owner's library (a shuffle randomizes every card of it, CR 701.24a,
/// so where the object went in is lost).
fn match_shuffle_in(ins: &[Value], at: usize) -> Option<(usize, [Value; 2])> {
    let (_, "Move", m) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let lib = field(m, "destination").get("Library")?;
    let one = field(m, "objects");
    let (_, "Reveal", ra) = effect_op(ins.get(at + 1)?)? else {
        return None;
    };
    let (_, who) = top_take_of(field(ra, "objects"))?;
    if !empty(m.get("qualifiers"))
        || kind(one) != Some("One")
        || field(lib, "position").str() != Some("Shuffled")
        || field(lib, "order").str() != Some("DestinationDefault")
        || !plain(lib)
        || kind(who) != Some("OwnerOf")
        || args(who) != args(one)
        || match_reveal_top(ins, at + 1).is_none()
    {
        return None;
    }
    let mut top = ins[at].clone();
    if let Value::Obj(a) = &mut top
        && let Some((_, a)) = a.iter_mut().find(|(k, _)| k == "args")
        && let Value::Obj(a) = a
        && let Some((_, op)) = a.iter_mut().find(|(k, _)| k == "operation")
    {
        *op = obj(vec![
            ("kind", Value::Str("Move".into())),
            ("args", with_top(m)),
        ]);
    }
    let shuffle = obj(vec![
        ("kind", Value::Str("Shuffle".into())),
        (
            "args",
            obj(vec![
                ("excluding", Value::Null),
                (
                    "players",
                    obj(vec![
                        ("kind", Value::Str("One".into())),
                        ("args", who.clone()),
                    ]),
                ),
            ]),
        ),
    ]);
    let a = obj(vec![
        ("result", Value::Int(0xffff_fffe)),
        ("operation", shuffle),
    ]);
    let shuffle = obj(vec![("kind", Value::Str("Effect".into())), ("args", a)]);
    Some((1, [top, shuffle]))
}

/// A move's arguments with its library destination on top.
fn with_top(m: &Value) -> Value {
    match m {
        Value::Obj(xs) => Value::Obj(
            xs.iter()
                .map(|(k, x)| {
                    let x = match (k.as_str(), x) {
                        ("position", Value::Str(_)) => Value::Str("Top".into()),
                        _ => with_top(x),
                    };
                    (k.clone(), x)
                })
                .collect(),
        ),
        _ => m.clone(),
    }
}

/// A shuffle excluding the card a search found, then that card put on top
/// (directly, or in the `otherwise` arm of a conditional move).
fn match_found(ins: &[Value], at: usize, searched: &[i64]) -> Option<(usize, [Value; 2])> {
    let (_, "Shuffle", sh) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let id = selected_id(field(sh, "excluding"))?;
    let players = field(sh, "players");
    if searched.last() != Some(&id) || kind(players) != Some("One") {
        return None;
    }
    let who = args(players);
    let is_put_top = |inst: &Value| {
        matches!(effect_op(inst), Some((_, "ReorderLibrary", ro))
            if selected_id(field(ro, "objects")) == Some(id)
                && field(ro, "chooser") == who
                && field(ro, "library_owner") == who
                && field(ro, "end").str() == Some("Top")
                && field(ro, "order").str() == Some("Chosen"))
    };
    let next = ins.get(at + 1)?;
    if is_put_top(next) {
        // The same shuffle with no card excluded (the found card is put on top
        // right after, so it is back where an exclusion would have left it).
        return Some((2, [nulled(&ins[at]), synthetic(TOP, Value::Int(0))]));
    }
    if kind(next) == Some("If")
        && let [only] = field(field(args(next), "otherwise"), "instructions").arr()?
        && is_put_top(only)
    {
        let mut iff = next.clone();
        if let Value::Obj(m) = &mut iff
            && let Some((_, Value::Obj(a))) = m.iter_mut().find(|(k, _)| k == "args")
            && let Some((_, Value::Obj(ow))) = a.iter_mut().find(|(k, _)| k == "otherwise")
            && let Some((_, ins_v)) = ow.iter_mut().find(|(k, _)| k == "instructions")
        {
            *ins_v = Value::Arr(vec![synthetic(TOP, Value::Int(0))]);
        }
        return Some((2, [nulled(&ins[at]), iff]));
    }
    None
}

/// `v` with every `excluding` member null.
fn nulled(v: &Value) -> Value {
    match v {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| {
                    let x = if k == "excluding" {
                        Value::Null
                    } else {
                        nulled(x)
                    };
                    (k.clone(), x)
                })
                .collect(),
        ),
        _ => v.clone(),
    }
}

/// `PayCost(you, optional, PlayerAction(LookAt(Take(1, Top, P's library))))`
/// then `If(PaymentChosen)` of `Optional(you, Move(Take(1, Top, P's library) ->
/// bottom))`: one `Optional` over `LookArrange`/`LookOther` with `take: 0` and
/// `rest: MayBottom` (CR 701.20e, 608.2d, 401.4).
fn match_may_look_bottom(ins: &[Value], at: usize) -> Option<(usize, Value)> {
    let (Some(paid), "PayCost", pay) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let [part] = field(field(pay, "cost"), "parts").arr()? else {
        return None;
    };
    let act = part.get("PlayerAction")?;
    let [look] = field(field(act, "body"), "instructions").arr()? else {
        return None;
    };
    let (_, "LookAt", la) = effect_op(look)? else {
        return None;
    };
    let (n, who) = top_take_of(field(la, "objects"))?;
    let look_ok = matches!(pay.get("optional"), Some(Value::Bool(true)))
        && is_you(field(pay, "player"))
        && is_you(field(act, "player"))
        && is_you(field(la, "player"))
        && kind(n) == Some("Constant")
        && args(n).int() == Some(1);
    let iff = ins.get(at + 1).filter(|i| kind(i) == Some("If"))?;
    let ia = args(iff);
    let cond = field(ia, "condition");
    let [opt] = field(field(ia, "then"), "instructions").arr()? else {
        return None;
    };
    let [mv_inst] = field(field(args(opt), "body"), "instructions").arr()? else {
        return None;
    };
    let (_, "Move", mv) = effect_op(mv_inst)? else {
        return None;
    };
    let (n2, who2) = top_take_of(field(mv, "objects"))?;
    let lib = field(mv, "destination").get("Library")?;
    let mv_ok = kind(cond) == Some("PaymentChosen")
        && args(cond).int() == Some(paid)
        && empty(field(ia, "otherwise").get("instructions"))
        && kind(opt) == Some("Optional")
        && is_you(field(args(opt), "decider"))
        && n2 == n
        && who2 == who
        && empty(mv.get("qualifiers"))
        && field(lib, "position").str() == Some("Bottom")
        && field(lib, "order").str() == Some("DestinationDefault")
        && plain(lib);
    if !look_ok || !mv_ok {
        return None;
    }
    let mut parts = vec![
        ("n", n.clone()),
        ("take", Value::Int(0)),
        ("to", Value::Str("Hand".into())),
        ("rest", Value::Str("MayBottom".into())),
    ];
    if !is_you(who) {
        parts.push(("library", who.clone()));
    }
    let body = obj(vec![(
        "instructions",
        Value::Arr(vec![synthetic(LOOK, obj(parts))]),
    )]);
    let you = obj(vec![("kind", Value::Str("AbilityController".into()))]);
    let optional = obj(vec![
        ("kind", Value::Str("Optional".into())),
        ("args", obj(vec![("decider", you), ("body", body)])),
    ]);
    Some((2, optional))
}

/// An instruction array with its matched chains replaced; `None` when none matched.
///
/// A chain `look_read` refuses becomes its refusal, or is left for `shown_set` when `general` is set.
fn rewrite(ins: &[Value], general: bool) -> Option<Vec<Value>> {
    match super::shown_set::in_full(ins) {
        Some(full) => Some(folds(&full, general).unwrap_or(full)),
        None => folds(ins, general),
    }
}

/// `ins` with a look whose take a reflexive trigger follows as the one instruction it is, before the
/// trigger asks which instruction it waits for (CR 603.12).
pub(super) fn before_reflexive(ins: &[Value]) -> Option<Vec<Value>> {
    let waits = |i: &Value| matches!(effect_op(i), Some((_, "ReflexiveTrigger", _)));
    let plain = (0..ins.len()).find_map(|i| look_read::plain_form(ins, i));
    plain.filter(|p| p.iter().any(waits)).and_then(|p| folds(&p, false))
}

fn folds(ins: &[Value], general: bool) -> Option<Vec<Value>> {
    let plain = (0..ins.len()).find_map(|i| look_read::plain_form(ins, i));
    let ins = plain.as_deref().unwrap_or(ins);
    // Read part by part the rest stays where the text has it.
    let first = (0..ins.len()).filter(|_| !general);
    let first = first.filter_map(|i| look_read::rest_first(ins, i)).next();
    let ins = first.as_deref().unwrap_or(ins);
    let mut out = Vec::with_capacity(ins.len());
    let mut same = 0;
    let mut searched: Vec<i64> = Vec::new();
    let mut i = 0;
    while i < ins.len() {
        if let Some(parts) = top_else::read(ins, i) {
            out.push(synthetic(LOOK, obj(parts)));
            i += 3;
        } else if let Some((used, two)) = match_top_paid(ins, i) {
            out.extend(two);
            i += used;
        } else if let Some((used, one)) = match_may_look_bottom(ins, i) {
            out.push(one);
            i += used;
        } else if let Some((used, one)) = match_top_card(ins, i) {
            out.push(one);
            i += used;
        } else if let Some((used, one)) = match_look(ins, i) {
            if general && (refused(&one) || read_later(ins, i, used)) {
                out.push(super::shown_set::to_mark(&ins[i]));
                i += 1;
            } else {
                out.push(one);
                i += used;
            }
        } else if let Some((used, two)) = match_shuffle_in(ins, i) {
            out.extend(two);
            i += used;
        } else if let Some((used, one)) = match_reveal_top(ins, i) {
            out.push(one);
            i += used;
        } else if let Some((used, two)) = match_found(ins, i, &searched) {
            out.extend(two);
            i += used;
        } else if general && folded(ins, i).is_some_and(|used| read_later(ins, i, used)) {
            out.push(super::shown_set::to_mark(&ins[i]));
            i += 1;
        } else {
            if let Some((Some(r), "Search", _)) = effect_op(&ins[i]) {
                searched.push(r);
            }
            out.push(ins[i].clone());
            same += 1;
            i += 1;
        }
    }
    (same < ins.len()).then_some(out)
}

/// Whether `one` is a chain `look_read` refused.
fn refused(one: &Value) -> bool {
    effect_op(one).is_some_and(|(_, _, a)| a.get("refuse").is_some())
}

/// The length of the chain from the look `ins[at]` that `library::look` reads as one effect.
fn folded(ins: &[Value], at: usize) -> Option<usize> {
    let (_, "LookAt", _) = effect_op(&ins[at])? else {
        return None;
    };
    crate::lower::library::look::lower_at(ins, at, &[]).map(|(used, _)| used)
}

/// Whether an instruction after the chain `ins[at..at + used]` reads what a move in it moved.
fn read_later(ins: &[Value], at: usize, used: usize) -> bool {
    fn reads(v: &Value, moves: &[i64]) -> bool {
        match v {
            Value::Obj(m) => {
                let of = matches!(kind(v), Some("Transition" | "TransitionWhere" | "Result"));
                let r = args(v).get("result").and_then(Value::int).filter(|_| of);
                r.is_some_and(|r| moves.contains(&r)) || m.iter().any(|(_, x)| reads(x, moves))
            }
            Value::Arr(xs) => xs.iter().any(|x| reads(x, moves)),
            _ => false,
        }
    }
    let (chain, later) = ins[at..].split_at(used);
    let moves: Vec<i64> = chain.iter().filter_map(|x| effect_op(x)?.0).collect();
    later.iter().any(|x| reads(x, &moves))
}

/// `v` with every `instructions` array (at any depth) rewritten by `rw`; `None` when nothing matched.
fn walk_by(v: &Value, rw: fn(&[Value]) -> Option<Vec<Value>>) -> Option<Value> {
    match v {
        Value::Obj(m) => {
            let mut out: Option<Vec<(String, Value)>> = None;
            for (i, (k, x)) in m.iter().enumerate() {
                let inner = walk_by(x, rw);
                let base = inner.as_ref().unwrap_or(x);
                let again = (k == "instructions")
                    .then(|| base.arr())
                    .flatten()
                    .and_then(rw);
                if let Some(new) = again {
                    out.get_or_insert_with(|| m.clone())[i].1 = Value::Arr(new);
                } else if let Some(new) = inner {
                    out.get_or_insert_with(|| m.clone())[i].1 = new;
                }
            }
            out.map(Value::Obj)
        }
        Value::Arr(xs) => {
            let mut out: Option<Vec<Value>> = None;
            for (i, x) in xs.iter().enumerate() {
                if let Some(new) = walk_by(x, rw) {
                    out.get_or_insert_with(|| xs.clone())[i] = new;
                }
            }
            out.map(Value::Arr)
        }
        _ => None,
    }
}

/// An ability holding a look chain of this lane: lowered from a copy whose
/// chains are this lane's synthetic operations; `None` for any other. A chain
/// `look_read` refuses may be one `shown_set` reads instruction by instruction, and so is a chain
/// whose moved cards a later instruction names ([`read_later`]).
fn ability(a: &Value) -> Answer<Ability> {
    let mut refusal = None;
    let copy = walk_by(a, |l| rewrite(l, false));
    let own = copy.as_ref().and_then(|copy| {
        crate::fields::attempt(|| {
            let lowered = super::m1_thisway::lowered_copy(a, copy);
            lowered.map_err(|e| refusal = Some(e)).ok()
        })
    });
    let general = || {
        crate::fields::attempt(|| {
            let rest = walk_by(a, |l| rewrite(l, true));
            super::shown_set::looked(a, rest.as_ref().or(copy.as_ref().map(|_| a))?)
        })
    };
    own.or_else(general).map(Ok).or(refusal.map(Err))
}

/// The two synthetic operations.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    match k {
        LOOK => Some(arrange(a)),
        TOP => Some(match a.int().and_then(|n| u8::try_from(n).ok()) {
            Some(n) => Ok(Effect::Library(Box::new(Library::PutFoundOnTop(n)))),
            None => Err(shape("put found on top")),
        }),
        _ => None,
    }
}

/// Where a taken card goes, and the others, as `look_read` names them.
fn places(a: &Value) -> (Dest, Rest) {
    let to = match field(a, "to").str() {
        Some("Battlefield") => Dest::Battlefield,
        Some("Graveyard") => Dest::Zone(Destination::Graveyard),
        Some("Exile") => Dest::Zone(Destination::Exile),
        Some("ExileFaceDown") => Dest::Zone(Destination::ExileFaceDown),
        Some("LibraryTop") => Dest::Zone(Destination::LibraryTop),
        _ => Dest::Zone(Destination::Hand),
    };
    let rest = match field(a, "rest").str() {
        Some("Exile") => Rest::Exile,
        Some("Hand") => Rest::Hand,
        Some("Graveyard") => Rest::Graveyard,
        Some("Bottom") => Rest::Bottom,
        Some("BottomChosen") => Rest::BottomChosen,
        Some("Stay") => Rest::Stay,
        Some("MayGraveyard") => Rest::MayGraveyard,
        Some("MayBottom") => Rest::MayBottom,
        Some(super::super::library::look_read::BOTTOM_THEN_EXILE) => Rest::BottomThenExile,
        _ => Rest::Top,
    };
    (to, rest)
}

/// A `GxLookArrange` operation's `Library::LookArrange`.
fn arrange(a: &Value) -> Result<Effect, Refusal> {
    // A chain `look_read` read and refused: the part it names.
    if let Some(part) = field(a, "refuse").str() {
        return Err(shape(&format!("look {part}")));
    }
    // CR 107.3m: a pick `look_read` took reads the source's cast X as X; what
    // lowering that rewrite read is the pick's (#3536).
    let raw = field(a, "pick");
    let x = matches!(field(a, "cast_x"), Value::Bool(true)).then(|| look_read::cast_x(raw));
    let since = crate::fields::mark();
    let pick = match x.as_ref().unwrap_or(raw) {
        Value::Null => Filter::Any,
        f => filter(f)?,
    };
    if let Some(x) = &x {
        crate::fields::read_rewritten(since, raw, x);
    }
    // CR 400.6: only a permanent card can go onto the battlefield.
    let pick = if matches!(field(a, "permanent"), Value::Bool(true)) {
        restrict_to_permanent(pick)
    } else {
        pick
    };
    let take = match field(a, "take") {
        Value::Int(k) => Take::UpTo(u8::try_from(*k).map_err(|_| shape("look take"))?),
        Value::Str(k) if k == "Exactly" => {
            let k = field(a, "take_n").int().unwrap_or(1);
            Take::Exactly(u8::try_from(k).map_err(|_| shape("look take"))?)
        }
        _ => Take::Any,
    };
    let bool_of = |k: &str| matches!(field(a, k), Value::Bool(true));
    let (to, rest) = places(a);
    let n = number(field(a, "n")).map_err(|_| shape("look count"))?;
    // CR 122.6: a card that enters with counters is a reveal's put onto the
    // battlefield; a look has no such arrival.
    if let Some(kind) = a.get("counter") {
        if !bool_of("reveal_all") || to != Dest::Battlefield {
            return Err(shape("look to"));
        }
        return Ok(Effect::Library(Box::new(Library::RevealArrangeCounters {
            player: PlayerRef::You,
            n,
            pick,
            take,
            tapped: bool_of("tapped"),
            counter: crate::lower::counter::object_kind(kind)?,
            count: number(field(a, "count"))?,
            rest,
        })));
    }
    // CR 701.20a: every card is revealed, from the named player's library.
    if bool_of("reveal_all") {
        let player = match field(a, "player") {
            Value::Null => PlayerRef::You,
            p => player_ref(p)?,
        };
        return Ok(Effect::Library(Box::new(Library::RevealArrange {
            player,
            n,
            pick,
            take,
            to,
            tapped: bool_of("tapped"),
            rest,
        })));
    }
    // CR 701.20e: you look at another player's library.
    if let (Some(p), Dest::Zone(to)) = (a.get("library"), to) {
        return Ok(Effect::Library(Box::new(Library::LookOther {
            library: player_ref(p)?,
            n,
            pick,
            take,
            to,
            rest,
        })));
    }
    Ok(Effect::Library(Box::new(Library::LookArrange {
        player: PlayerRef::You,
        n,
        pick,
        take,
        reveal: bool_of("reveal"),
        to,
        tapped: bool_of("tapped"),
        rest,
    })))
}
