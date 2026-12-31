//! `gx-front::lower::lanes::reveal_top`: reveal or look at the top card(s) of a
//! library or a player's hand, then act on what was seen (CR 701.20a, 701.20b,
//! 701.20e, 608.2c, 608.2h, 401.4).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `Reveal { Take { 1, Top, Any card of one player's library } }` with result `r`, read later | `Library::RevealTops`, one player, one card | 701.20a |
//! | `Reveal` or `LookAt` of one player's whole hand with `Observed(r)` readers (not a discard) | `Effect::Reveal` (`shown_set`) / `Effect::LookAtHand` | 701.20a, 701.20e, 402.3 |
//! | `LookAt { Take { n, Top, Any card of one player's library } }` with `Observed(r)` readers | `Effect::LookAtTop { whose, n }` | 701.20e |
//! | `PayCost(opt, [PlayerAction(LookAt\|Reveal top 1)])` + `If(PaymentChosen)` | `If(Count(Library) >= 1) { Optional { LookTop\|RevealTops, body } }` (nested optional reveal supported) | 701.20a, 701.20e |
//! | `Matching { filter, Observed(r) }` | `ObjSet::MovedWhere(i, filter)` (redundant `OwnedBy(owner)` stripped in hand) | 608.2c, 400.3, 108.3 |
//! | `Observed(r)` as a `Move`'s objects | `ObjSet::Moved(i)` | 608.2c, 400.7 |
//! | `ObjectProperty { CurrentOrLastKnown, p, Query { index 0, Observed(r) } }` | `Expr::Sum(p, Moved(i))` (`arith`) | 608.2h, 202.3 |
//! | `Expr::Earlier { what: Revealed, measure: Of(p) }`, of a single card | the same | 608.2c, 608.2h |
//! | `ObjectMatches { filter, Query { index 0, Observed(r) } }` (single-card source only) | `CountObjects(MovedWhere(i, filter)) >= 1` | 701.20e, 608.2c |
//! | `PlayCards { cards: observed / top card, free, up to one, optional mana-value cap }` | `PlayCards { set, free: true, count: 1 }` (wrapped in `May` when un-capped `UpTo 1`) | 118.9, 202.3, 608.2g |
//! | `ChooseObjects { you, up to one, Matching { f, InZone(Library, Observed(r)) }, CanMoveTo d }` then `Move { Selected, d }` | `If(Count(MovedWhere(i, f)) >= 1) { Optional(Move(Moved(i), d)) }` | 608.2d, 400.7 |
//! | `Matching { InSet(the top card again), Observed(r) }` ("if it is still on top") | `ObjSet::MovedWhere(i, Zone(Library))` | 701.20b, 400.7 |
//! | `ReorderLibrary { you, Random, Bottom, InZone(Library, Observed(r)) }` | `Effect::Move(MovedWhere(i, Zone(Library)), LibraryBottomRandom)` | 401.4 |
//!
//! As `m1_thisway` does for a mill, the `ability` hook finds the source, computes
//! its effect index from the prefix before it, and hands the shared lowering a
//! copy whose readers carry that index in a `revealed` member, which the `set`
//! hook reads. Whole-hand `Reveal` stays untouched for `shown_set`. Chains that
//! `library::look`, `library::look_read`, `picked_discard`, or `hand_discard`
//! lower, and any `Observed(r)` this lane does not mark, keep their refusals.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::m1_thisway::{Swap, body_map_with, with};
use super::m1p_look::top_take_of;
use super::shown_set::whole_hand;
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::{filter, number, player_ref, set as lower_set};
use crate::lower::results;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::ability::Ability;
use gx_ir::effect::{Destination, Effect};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::library::Library;
use gx_ir::play::PlayCards;
use gx_ir::value::Cmp;

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    set: Some(set),
    ..Hooks::NONE
};

/// The member a marked `Observed` carries: the reveal/look's effect index.
const REVEALED: &str = "revealed";
/// The member a marked `Matching`'s `Observed` carries when the test is "still the top card".
const TOP: &str = "top";
/// The operation kind a top-card `Reveal` is renamed to in the copy.
pub(super) const OP: &str = "RevealTop";
/// The operation kind an optional `PayCost(Reveal top 1)` is renamed to in the copy (also read by `fold_credit`).
pub(super) const PAY_OP: &str = "RevealTopPay";
/// The operation kind a top-N `LookAt` is renamed to in the copy (also read by `fold_credit`).
pub(super) const LOOK_TOP: &str = "RevealTopLook";
const LOOK_HAND: &str = "RevealTopLookHand";
const BOTTOM: &str = "RevealTopBottom";
const UNUSED: i64 = 0xFFFF_FF00;

/// An ability with a reveal or look this lane takes: lowered from a marked copy.
fn ability(a: &Value) -> Answer<Ability> {
    match copy(a) {
        // A copy with a reader left over cannot lower: `shown_set` reads more of them.
        Ok(Some(c)) if left(&c) => None,
        Ok(Some(c)) => Some(super::fold_credit::lowered(a, &c, super::fold_credit::pick)),
        Ok(None) => None,
        Err(e) => Some(Err(e)),
    }
}

/// The marked copy of ability `a`, `None` when it has no reveal or look this lane takes.
fn copy(a: &Value) -> Swap<Value> {
    body_map_with(a, &rewrite)
}

/// Lane-private operations, marked reveals, and free casts of marked cards.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k == "Reveal" && a.get("objects").is_some_and(|o| o.get(REVEALED).is_some()) {
        return Some(lower_set(field(a, "objects")).map(Effect::Reveal));
    }
    if k == "PlayCards" && a.get("cards").is_some_and(|c| c.get(REVEALED).is_some()) {
        return Some(cast(a));
    }
    match k {
        OP | PAY_OP => Some(player_ref(field(a, "player")).map(|player| {
            Effect::Library(Box::new(Library::RevealTops {
                players: PlayerSet::One(player),
                n: gx_ir::value::Value::Fixed(1),
            }))
        })),
        LOOK_TOP => Some(player_ref(field(a, "whose")).and_then(|whose| {
            number(field(a, "count")).map(|n| Effect::LookAtTop {
                by: PlayerRef::You,
                whose,
                n,
            })
        })),
        LOOK_HAND => Some(player_ref(field(a, "player")).map(Effect::LookAtHand)),
        BOTTOM => Some(
            lower_set(field(a, "objects"))
                .map(|s| Effect::Move(s, Destination::LibraryBottomRandom)),
        ),
        _ => None,
    }
}

/// The cards of a marked reveal/look, with or without the test on them.
fn set(v: &Value) -> Answer<ObjSet> {
    match kind(v) {
        Some("Observed") if v.get(REVEALED).is_some() => Some(index(v).map(ObjSet::Moved)),
        Some("Matching") => {
            let o = args(v)
                .get("objects")
                .filter(|o| o.get(REVEALED).is_some())?;
            let f = args(v).get("filter").unwrap_or(&Value::Null);
            Some(index(o).and_then(|i| {
                // Wrong lowering (scenario mutant, CR 701.20b): "still on top" read as "the
                // library has a card", whatever became of the one revealed.
                if o.get(TOP).is_some() && crate::toggle::on("reveal-top-still-on-top-always") {
                    return Ok(ObjSet::Zone {
                        zone: Zone::Library,
                        players: Some(PlayerSet::One(PlayerRef::You)),
                        filter: Filter::Any,
                    });
                }
                let f = if crate::toggle::on("reveal-top-test-ignored") {
                    // Wrong lowering (scenario mutant, CR 608.2c): the card's type test is dropped.
                    Filter::Any
                } else if o.get(TOP).is_some() {
                    still_on_top()
                } else {
                    filter(f)?
                };
                Ok(ObjSet::MovedWhere(i, Box::new(f)))
            }))
        }
        _ => None,
    }
}

/// "It is still on top of the library" (CR 701.20b): the revealed card is still in
/// the library (the lane admits nothing between that could bury it).
fn still_on_top() -> Filter {
    // Wrong lowering (scenario mutant, CR 701.20b): never on top.
    if crate::toggle::on("reveal-top-still-on-top-never") {
        return Filter::Not(Box::new(Filter::Zone(Zone::Library)));
    }
    Filter::Zone(Zone::Library)
}

/// `PlayCards` of the revealed/looked-at card: free, with a cap on the spell's
/// mana value when "up to one" (CR 118.9, 202.3, 608.2g). Any other terms refuse.
fn cast(a: &Value) -> Result<Effect, Refusal> {
    let terms = a.get("terms").unwrap_or(&Value::Null);
    let cap = terms.get("cast_filter").filter(|f| !f.is_null());
    let plain = with(a, "terms", with(terms, "cast_filter", Value::Null));
    let since = crate::fields::mark();
    let plain_ok = crate::lower::play::plain_terms(&plain)
        .is_some_and(|(cost, exile)| cost.str() == Some("Free") && exile == &Value::Bool(false));
    let count = a.get("count").unwrap_or(&Value::Null);
    let up_to_one = is_const_one(count.get("UpTo").unwrap_or(&Value::Null));
    let ok_count = if cap.is_some() {
        up_to_one
    } else {
        up_to_one || is_const_one(count.get("Exactly").unwrap_or(&Value::Null))
    };
    let actor = a.get("actor").unwrap_or(&Value::Null);
    let by_you = kind(actor) == Some("One") && is_you(args(actor));
    if !(plain_ok
        && by_you
        && a.get("action").and_then(Value::str) == Some("CastSpell")
        && ok_count)
    {
        return Err(shape("reveal top cast"));
    }
    let i = index(a.get("cards").unwrap_or(&Value::Null))?;
    let set = match cap {
        None => ObjSet::Moved(i),
        Some(f) => match filter(f)? {
            f @ Filter::Compare(Prop::ManaValue, Cmp::Le, _) => {
                ObjSet::MovedWhere(i, Box::new(wrong_names(f)))
            }
            _ => return Err(shape("reveal top cast cap")),
        },
    };
    // #3536: the terms judged in the copy without the cap are the release's, read.
    crate::lower::play::read_terms(&plain);
    crate::fields::read_rewritten(since, a, &plain);
    let eff = Effect::PlayCards(Box::new(PlayCards {
        set,
        copies: crate::lower::play::times(a)?,
        by: PlayerRef::You,
        free: true,
        instead: None,
        count: 1,
        into_exile: None,
        plays: false,
        any_mana_type: false,
        spell_filter: None,
    }));
    Ok(if cap.is_none() && up_to_one {
        Effect::May(vec![eff])
    } else {
        eff
    })
}

/// The cap, or with the scenario mutant the number of lands, not of their names.
fn wrong_names(f: Filter) -> Filter {
    use gx_ir::arith::{DistinctProp, Expr};
    use gx_ir::value::Value as Num;
    if !crate::toggle::on("reveal-top-land-names-counted-as-lands") {
        return f;
    }
    match f {
        Filter::Compare(p, c, Num::Expr(e)) => match *e {
            // Wrong lowering (CR 201.2): each land counts, not each name.
            Expr::Distinct(set, DistinctProp::Names) => Filter::Compare(
                p,
                c,
                Num::Expr(Box::new(Expr::Add(
                    Num::Count(Box::new(set)),
                    Num::Fixed(0),
                ))),
            ),
            e => Filter::Compare(p, c, Num::Expr(Box::new(e))),
        },
        f => f,
    }
}

/// Whether `c` still holds an unmarked reader or an unfinished `top_card` reveal.
fn left(c: &Value) -> bool {
    holds(c, "Observed")
        || (holds(c, OP) && (holds(c, "Take") || holds(c, "InSet") || holds(c, "Reveal")))
}

fn holds(v: &Value, k: &str) -> bool {
    match v {
        Value::Obj(m) => {
            let hit = match kind(v) {
                Some("Observed") if k == "Observed" => v.get(REVEALED).is_none(),
                Some("Reveal") if k == "Reveal" => {
                    let o = field(args(v), "objects");
                    o.get(REVEALED).is_none() && !whole_hand(o)
                }
                Some(x) => x == k,
                None => false,
            };
            hit || m.iter().any(|(_, x)| holds(x, k))
        }
        Value::Arr(xs) => xs.iter().any(|x| holds(x, k)),
        _ => false,
    }
}

fn mentions_obs(v: &Value, id: i64) -> bool {
    match v {
        Value::Obj(m) => {
            (is_observed(v, id) && v.get(REVEALED).is_none())
                || m.iter().any(|(_, x)| mentions_obs(x, id))
        }
        Value::Arr(xs) => xs.iter().any(|x| mentions_obs(x, id)),
        _ => false,
    }
}

/// The effect index a marked node carries.
fn index(v: &Value) -> Result<u8, Refusal> {
    v.get(REVEALED)
        .and_then(Value::int)
        .and_then(|i| u8::try_from(i).ok())
        .ok_or_else(|| shape("reveal top source"))
}

/// Matched source instruction in a body before rewriting.
struct Found<'a> {
    j: usize,
    r: i64,
    take: Option<&'a Value>,
    zone: &'static str,
    hand_owner: Option<&'a Value>,
    bottom_ok: bool,
    single: bool,
    fold_pick: bool,
    consume_why: Option<&'static str>,
    op: Option<Value>,
}

fn find_source<'a>(ins: &'a [Value]) -> Option<Found<'a>> {
    let any_revealed = |slice: &[Value]| slice.iter().any(has_earlier_revealed);
    if let Some(j) = ins
        .iter()
        .enumerate()
        .position(|(j, x)| top_card(x, any_revealed(&ins[j + 1..])).is_some())
        && let Some((who, take, r)) = top_card(&ins[j], any_revealed(&ins[j + 1..]))
    {
        let reveals = |x: &Value| kind(field(args(x), "operation")) == Some("Reveal");
        if !ins.iter().enumerate().any(|(i, x)| i != j && reveals(x))
            && !crate::lower::library::look::lower_at(ins, j, &[]).is_some_and(|(_, e)| e.is_ok())
        {
            return Some(Found {
                j,
                r,
                take: Some(take),
                zone: "Library",
                hand_owner: None,
                bottom_ok: false,
                single: true,
                fold_pick: true,
                consume_why: Some("CR 701.20a: top reveal"),
                op: Some(of(OP, obj(&[("player", who.clone())]))),
            });
        }
    }
    if let Some(j) = (0..ins.len()).find(|&j| {
        hand_source(&ins[j]).is_some_and(|(_, _, r)| {
            ins[j + 1..].iter().any(|y| mentions_obs(y, r))
                && !ins[j + 1..].iter().any(|y| holds(y, "DiscardObjects"))
                && super::picked_discard::run(ins, j).is_none()
                && super::hand_discard::triple(ins, j, 0).is_none()
        })
    }) && let Some((is_look, who, r)) = hand_source(&ins[j])
    {
        let (consume_why, op) = if is_look {
            (
                Some("CR 701.20e: hand look"),
                Some(of(LOOK_HAND, obj(&[("player", who.clone())]))),
            )
        } else {
            // Whole-hand `Reveal` is lowered by `shown_set`.
            (None, None)
        };
        return Some(Found {
            j,
            r,
            take: None,
            zone: "Hand",
            hand_owner: Some(who),
            bottom_ok: false,
            single: false,
            fold_pick: false,
            consume_why,
            op,
        });
    }
    let j = (0..ins.len()).find(|&j| {
        look_top_source(&ins[j]).is_some_and(|(_, _, _, r)| {
            ins[j + 1..].iter().any(|y| mentions_obs(y, r))
                && crate::lower::library::look::lower_at(ins, j, &[]).is_none()
                && crate::lower::library::look_read::read(ins, j).is_none()
        })
    })?;
    let (who, count, take, r) = look_top_source(&ins[j])?;
    Some(Found {
        j,
        r,
        take: Some(take),
        zone: "Library",
        hand_owner: None,
        bottom_ok: is_you(who),
        single: is_const_one(count),
        fold_pick: false,
        consume_why: Some("CR 701.20e: top look"),
        op: Some(of(
            LOOK_TOP,
            obj(&[("whose", who.clone()), ("count", count.clone())]),
        )),
    })
}

/// The body's instructions with its one reveal or look renamed and its readers marked;
/// `lead` effects come before the body's own.
fn rewrite(ins: &[Value], lead: usize) -> Swap<Vec<Value>> {
    if let Some(done) = rewrite_pay_action(ins, lead)? {
        return Ok(Some(done));
    }
    let since = crate::fields::mark();
    let Some(src) = find_source(ins) else {
        // An optional reveal wraps the reveal and its follow-up in one `Optional` body (CR 701.20a).
        for (i, inst) in ins.iter().enumerate() {
            if kind(inst) == Some("Optional")
                && let Some(sub) = field(field(args(inst), "body"), "instructions").arr()
                && find_source(sub).is_some()
                && let Ok(before) = results::start(&ins[..i])
                && let Some(new_sub) = rewrite(sub, before + lead)?
            {
                let mut out = ins.to_vec();
                let body = with(field(args(inst), "body"), "instructions", Value::Arr(new_sub));
                out[i] = with(inst, "args", with(args(inst), "body", body));
                return Ok(Some(out));
            }
        }
        return Ok(None);
    };
    let at = i64::try_from(results::start(&ins[..src.j])? + lead)
        .map_err(|_| shape("reveal top source"))?;
    let (mut out, mut k) = (ins[..=src.j].to_vec(), src.j + 1);
    while k < ins.len() {
        let ctx = Ctx {
            r: src.r,
            at,
            take: src.take,
            again: (src.fold_pick
                && !ins[src.j + 1..k].iter().any(|x| holds(x, "Move")))
            .then_some(src.take)
            .flatten(),
            zone: src.zone,
            hand_owner: src.hand_owner,
            bottom_ok: src.bottom_ok,
            single: src.single,
            since,
        };
        if src.fold_pick
            && let Some(pair) = pick(ins, k, src.r)
        {
            let Ok(Some(new)) = mark(&pair, &ctx) else {
                return Ok(None);
            };
            out.push(new);
            k += 2;
            continue;
        }
        match mark(&ins[k], &ctx) {
            Ok(Some(new)) => out.push(new),
            Ok(None) => out.push(ins[k].clone()),
            Err(()) => return Ok(None),
        }
        k += 1;
    }
    if let Some(why) = src.consume_why {
        crate::fields::consume(field(args(&ins[src.j]), "operation"), why);
    }
    if let Some(op) = src.op {
        out[src.j] = rename_op(&ins[src.j], op);
    }
    Ok(Some(out))
}

/// The context of a marking.
struct Ctx<'a> {
    r: i64,
    at: i64,
    take: Option<&'a Value>,
    again: Option<&'a Value>,
    zone: &'static str,
    hand_owner: Option<&'a Value>,
    bottom_ok: bool,
    single: bool,
    since: crate::fields::Mark,
}

/// `Effect` instruction `x`'s `(result, operation)`, when the operation is of kind `op`.
fn op_of<'a>(x: &'a Value, op: &str) -> Option<(i64, &'a Value)> {
    let a = (kind(x) == Some("Effect")).then(|| args(x))?;
    let o = a.get("operation").filter(|o| kind(o) == Some(op))?;
    Some((a.get("result").and_then(Value::int)?, args(o)))
}

/// "Choose up to one revealed card of a kind, then move it": `ins[k]` and `ins[k + 1]` as
/// the one instruction that tests the card and then offers its move (CR 608.2d, 400.7).
/// With at most one card revealed, picking up to one of the cards that pass is a "you may".
fn pick(ins: &[Value], k: usize, r: i64) -> Option<Value> {
    let (res, c) = op_of(ins.get(k)?, "ChooseObjects")?;
    let (_, m) = op_of(ins.get(k + 1)?, "Move")?;
    let dest = m.get("destination")?;
    let [one] = c.get("constraints")?.arr()? else {
        return None;
    };
    let sel = m
        .get("objects")
        .filter(|o| kind(o) == Some("Selected") && args(o).int() == Some(res))?;
    let upto = is_const_one(c.get("count")?.get("UpTo")?);
    let from = c.get("objects").filter(|o| kind(o) == Some("Matching"))?;
    let lib = args(from)
        .get("objects")
        .filter(|o| kind(o) == Some("InZone"))?;
    let seen = args(lib).get("objects").filter(|o| is_observed(o, r))?;
    let ok = upto
        && is_you(field(c, "player"))
        && args(lib).get("zone").and_then(Value::str) == Some("Library")
        && one.get("CanMoveTo")?.get("destination")? == dest
        && m.get("qualifiers")
            .and_then(Value::arr)
            .is_some_and(<[Value]>::is_empty);
    if !ok {
        return None;
    }
    crate::fields::consume(
        c.get("constraints")?,
        "CR 608.2d: the pick of up to one of one card is its \"you may\"",
    );
    crate::fields::consume(sel, "CR 608.2d: the move is of the card picked");
    crate::fields::consume(lib, "CR 701.20b: the card is revealed, in the library");
    let mv = of(
        "Move",
        obj(&[
            ("destination", dest.clone()),
            ("objects", seen.clone()),
            ("qualifiers", Value::Arr(vec![])),
        ]),
    );
    let inner = of(
        "Effect",
        obj(&[("operation", mv), ("result", Value::Int(4_294_967_295))]),
    );
    let maybe = of(
        "Optional",
        obj(&[
            ("body", instrs(vec![inner])),
            ("decider", bare("AbilityController")),
        ]),
    );
    let cond = match_ge_one(field(args(from), "filter").clone(), seen.clone());
    Some(of(
        "If",
        obj(&[
            ("condition", cond),
            ("otherwise", instrs(vec![])),
            ("then", instrs(vec![maybe])),
        ]),
    ))
}

fn retarget(v: &Value, c: &Ctx<'_>) -> Option<Value> {
    let key = if kind(v) == Some("PlayCards") {
        "cards"
    } else {
        "objects"
    };
    if !matches!(
        kind(v),
        Some("Matching" | "Query" | "Move" | "PlayCards" | "ChooseObjects")
    ) {
        return None;
    }
    let o = args(v).get(key)?;
    let zoned = kind(o) == Some("InZone")
        && args(o).get("zone").and_then(Value::str) == Some(c.zone)
        && args(o).get("objects").is_some_and(|x| is_observed(x, c.r));
    let top = kind(v) == Some("Matching")
        && c.take.is_some_and(|t| {
            args(v)
                .get("filter")
                .is_some_and(|f| kind(f) == Some("InSet") && args(f) == t)
        });
    let again = c.again == Some(o) && matches!(kind(v), Some("Move" | "PlayCards"));
    let allow_zoned =
        zoned && (c.zone == "Hand" || matches!(kind(v), Some("PlayCards" | "Matching")));
    if !(is_observed(o, c.r) || again || allow_zoned) {
        return None;
    }
    crate::fields::read(o);
    if again && let Some(take) = c.take {
        // CR 701.20b: the top card again is the `take` the reveal read, so
        // what [`top_card`] read of it is this one's, read (#3536).
        crate::fields::read_rewritten(c.since, o, take);
    }
    let mut marked = marked_obs(c.r, c.at);
    let mut node = v.clone();
    if top {
        crate::fields::consume(
            field(args(v), "filter"),
            "CR 701.20b: the test of the top card again is the mark's",
        );
        marked = with(&marked, TOP, Value::Bool(true));
        node = with(&node, "args", with(args(&node), "filter", bare("Any")));
    } else if kind(v) == Some("Matching")
        && let Some(owner) = c.hand_owner
        && let Some(flt) = args(v)
            .get("filter")
            .and_then(|f| strip_hand_owner(f, owner))
    {
        node = with(&node, "args", with(args(&node), "filter", flt));
    }
    Some(with(&node, "args", with(args(&node), key, marked)))
}

/// `Expr::Earlier { what: Revealed, measure: Of(p) }`, "that card's power", after a reveal of one
/// card: the property `p` of it, read as `ObjectProperty` is.
fn earlier_number(v: &Value, c: &Ctx<'_>) -> Option<Value> {
    let a = args(v);
    let empty = |k: &str| matches!(field(a, k), Value::Null);
    if kind(v) != Some("Earlier") || !c.single || !["by", "filter", "result"].into_iter().all(empty)
    {
        return None;
    }
    let p = field(a, "measure").get("Of")?;
    if field(a, "what").str() != Some("Revealed") {
        return None;
    }
    let card = obj(&[("index", Value::Int(0)), ("objects", marked_obs(c.r, c.at))]);
    Some(of(
        "ObjectProperty",
        obj(&[
            ("information", s("CurrentOrLastKnown")),
            ("object", of("Query", card)),
            ("property", p.clone()),
        ]),
    ))
}

/// `CopyOf { object: Earlier { what: Revealed } }` after a single-card reveal (CR 707.2, 701.20a):
/// copies the revealed card (`KeptOne(at)`).
fn copy_revealed(v: &Value, c: &Ctx<'_>) -> Option<Value> {
    if kind(v) != Some("CopyOf") || !c.single {
        return None;
    }
    let o = field(args(v), "object");
    let a = args(o);
    if kind(o) != Some("Earlier")
        || field(a, "what").str() != Some("Revealed")
        || !matches!(field(a, "by"), Value::Null)
    {
        return None;
    }
    crate::fields::read(o);
    // Wrong lowering (scenario mutant, CR 707.2, 701.20a): copies the source instead of the revealed card.
    let one = if crate::toggle::on("revealed-copy-keeps-self") {
        bare("Source")
    } else {
        of(crate::lower::result_set::kept::KEPT_ONE, Value::Int(c.at))
    };
    Some(with(v, "args", with(args(v), "object", one)))
}

fn mark(v: &Value, c: &Ctx<'_>) -> Result<Option<Value>, ()> {
    match v {
        Value::Obj(m) => {
            if is_observed(v, c.r) {
                return Err(());
            }
            if let Some(node) = copy_revealed(v, c)
                .or_else(|| earlier_number(v, c))
                .or_else(|| reorder_bottom(v, c))
                .or_else(|| matches_observed(v, c))
                .or_else(|| retarget(v, c))
            {
                return Ok(Some(node));
            }
            let mut out: Option<Vec<(String, Value)>> = None;
            for (i, (_, x)) in m.iter().enumerate() {
                if let Some(new) = mark(x, c)? {
                    out.get_or_insert_with(|| m.clone())[i].1 = new;
                }
            }
            Ok(out.map(Value::Obj))
        }
        Value::Arr(xs) => {
            let mut out: Option<Vec<Value>> = None;
            for (i, x) in xs.iter().enumerate() {
                if let Some(new) = mark(x, c)? {
                    out.get_or_insert_with(|| xs.clone())[i] = new;
                }
            }
            Ok(out.map(Value::Arr))
        }
        _ => Ok(None),
    }
}

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}
fn s(v: &str) -> Value {
    Value::Str(v.into())
}
fn bare(k: &str) -> Value {
    obj(&[("kind", s(k))])
}
fn of(k: &str, a: Value) -> Value {
    obj(&[("kind", s(k)), ("args", a)])
}
fn instrs(ins: Vec<Value>) -> Value {
    obj(&[("instructions", Value::Arr(ins))])
}
fn obj(members: &[(&str, Value)]) -> Value {
    Value::Obj(
        members
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect(),
    )
}
fn is_observed(v: &Value, r: i64) -> bool {
    kind(v) == Some("Observed") && args(v).int() == Some(r)
}
fn is_const_one(v: &Value) -> bool {
    kind(v) == Some("Constant") && args(v).int() == Some(1)
}
fn is_you(v: &Value) -> bool {
    kind(v) == Some("AbilityController")
}
fn marked_obs(r: i64, at: i64) -> Value {
    with(&of("Observed", Value::Int(r)), REVEALED, Value::Int(at))
}
fn rename_op(inst: &Value, op: Value) -> Value {
    with(inst, "args", with(args(inst), "operation", op))
}
fn ge_one(left: Value) -> Value {
    let cmp = of(
        "Compare",
        obj(&[
            ("comparison", s("GreaterOrEqual")),
            ("value", of("Constant", Value::Int(1))),
        ]),
    );
    of("Compare", obj(&[("left", left), ("test", cmp)]))
}
fn match_ge_one(filter: Value, obs: Value) -> Value {
    ge_one(of(
        "CountObjects",
        of("Matching", obj(&[("filter", filter), ("objects", obs)])),
    ))
}
fn opt_wrap(op: Value, mut rest: Vec<Value>) -> Value {
    let mut body = vec![of(
        "Effect",
        obj(&[("operation", op), ("result", Value::Int(4_294_967_295))]),
    )];
    body.append(&mut rest);
    of(
        "Optional",
        obj(&[
            ("body", instrs(body)),
            ("decider", bare("AbilityController")),
        ]),
    )
}

fn has_earlier_revealed(v: &Value) -> bool {
    match v {
        Value::Obj(m) => {
            (kind(v) == Some("Earlier") && field(args(v), "what").str() == Some("Revealed"))
                || m.iter().any(|(_, x)| has_earlier_revealed(x))
        }
        Value::Arr(xs) => xs.iter().any(has_earlier_revealed),
        _ => false,
    }
}

fn top_card(inst: &Value, allow_unused: bool) -> Option<(&Value, &Value, i64)> {
    let (r, a) = op_of(inst, "Reveal")
        .filter(|(r, _)| (0..UNUSED).contains(r) || (allow_unused && *r >= UNUSED))?;
    let take = a.get("objects")?;
    let (count, who) = top_take_of(take)?;
    is_const_one(count).then_some((who, take, r))
}

fn hand_source(inst: &Value) -> Option<(bool, &Value, i64)> {
    let (r, is_look, objs) = if let Some((r, a)) = op_of(inst, "Reveal") {
        (r, false, a.get("objects")?)
    } else if let Some((r, a)) = op_of(inst, "LookAt")
        && is_you(field(a, "player"))
    {
        (r, true, a.get("objects")?)
    } else {
        return None;
    };
    if !whole_hand(objs) || !(0..UNUSED).contains(&r) {
        return None;
    }
    let players = field(field(args(objs), "scope"), "Players").get("players")?;
    Some((is_look, args(players), r))
}

fn look_top_source(inst: &Value) -> Option<(&Value, &Value, &Value, i64)> {
    let (r, a) = op_of(inst, "LookAt")
        .filter(|(r, a)| (0..UNUSED).contains(r) && is_you(field(a, "player")))?;
    let take = a.get("objects")?;
    let (count, who) = top_take_of(take)?;
    Some((who, count, take, r))
}

fn is_your_library(v: &Value) -> bool {
    let scope = field(field(args(v), "scope"), "Players");
    let players = field(scope, "players");
    kind(v) == Some("Zone")
        && kind(field(args(v), "filter")) == Some("Any")
        && field(scope, "zone").str() == Some("Library")
        && kind(players) == Some("One")
        && is_you(args(players))
}

fn is_your_top_one(v: &Value) -> bool {
    top_take_of(v).is_some_and(|(count, who)| is_const_one(count) && is_you(who))
}

fn pay_top_action(inst: &Value) -> Option<(i64, bool)> {
    let (r, pa) = op_of(inst, "PayCost")?;
    if pa.get("optional") != Some(&Value::Bool(true)) || !is_you(field(pa, "player")) {
        return None;
    }
    let [part] = field(field(pa, "cost"), "parts").arr()? else {
        return None;
    };
    let act = part
        .get("PlayerAction")
        .filter(|a| is_you(field(a, "player")))?;
    let [only] = field(field(act, "body"), "instructions").arr()? else {
        return None;
    };
    if op_of(only, "LookAt")
        .is_some_and(|(_, la)| is_you(field(la, "player")) && is_your_top_one(field(la, "objects")))
    {
        return Some((r, true));
    }
    op_of(only, "Reveal")
        .filter(|(_, ra)| is_your_top_one(field(ra, "objects")))
        .map(|_| (r, false))
}

fn if_paid(inst: &Value, r: i64) -> Option<&[Value]> {
    let a = (kind(inst) == Some("If")).then(|| args(inst))?;
    let cond = field(a, "condition");
    (kind(cond) == Some("PaymentChosen")
        && args(cond).int() == Some(r)
        && field(field(a, "otherwise"), "instructions")
            .arr()?
            .is_empty())
    .then(|| field(field(a, "then"), "instructions").arr())?
}

fn rewrite_pay_then(ins: &[Value], is_look: bool, at: i64) -> Vec<Value> {
    let (mut out, mut moved, mut i) = (Vec::with_capacity(ins.len()), Vec::new(), 0);
    while i < ins.len() {
        if is_look
            && let Some((r1, false)) = pay_top_action(&ins[i])
            && let Some(next) = ins.get(i + 1)
            && let Some(inner) = if_paid(next, r1)
        {
            crate::fields::consume(&ins[i], "CR 701.20a: optional reveal of looked-at top card");
            crate::fields::consume(field(args(next), "condition"), "CR 701.20a: reveal chosen");
            let rev = of("Reveal", obj(&[("objects", marked_obs(r1, at))]));
            out.push(opt_wrap(rev, rewrite_pay_then(inner, false, at)));
            i += 2;
            continue;
        }
        out.push(rewrite_pay_node(&ins[i], is_look, at, &moved));
        if !is_look
            && let Some((m, ma)) = op_of(&ins[i], "Move")
            && (0..UNUSED).contains(&m)
            && is_your_top_one(field(ma, "objects"))
        {
            moved.push(m);
        }
        i += 1;
    }
    out
}

fn rewrite_pay_leaf(v: &Value, is_look: bool, at: i64, moved: &[i64]) -> Option<Value> {
    if is_look && kind(v) == Some("ObjectMatches") {
        let q = field(args(v), "object");
        if kind(q) == Some("Query")
            && field(args(q), "index").int() == Some(0)
            && is_your_library(field(args(q), "objects"))
        {
            crate::fields::consume(q, "CR 701.20e: top card is the looked-at card");
            return Some(match_ge_one(
                field(args(v), "filter").clone(),
                marked_obs(0, at),
            ));
        }
    }
    if (!is_look && matches!(kind(v), Some("Matching" | "Query" | "Move" | "PlayCards")))
        || (is_look && kind(v) == Some("Matching"))
    {
        let key = if kind(v) == Some("PlayCards") {
            "cards"
        } else {
            "objects"
        };
        let o = field(args(v), key);
        let query_ok = kind(v) != Some("Query") || field(args(v), "index").int() == Some(0);
        let trans = kind(v) == Some("Query")
            && kind(o) == Some("Transition")
            && field(args(o), "phase").str() == Some("Before")
            && field(args(o), "result")
                .int()
                .is_some_and(|r| moved.contains(&r));
        if query_ok
            && ((moved.is_empty()
                && (is_your_top_one(o) || (kind(v) == Some("Query") && is_your_library(o))))
                || trans)
        {
            crate::fields::consume(o, "CR 701.20b: top card is the revealed card");
            return Some(with(v, "args", with(args(v), key, marked_obs(0, at))));
        }
    }
    None
}

fn rewrite_pay_node(v: &Value, is_look: bool, at: i64, moved: &[i64]) -> Value {
    match v {
        Value::Obj(m) => {
            if let Some(done) = rewrite_pay_leaf(v, is_look, at, moved) {
                return done;
            }
            Value::Obj(
                m.iter()
                    .map(|(k, x)| {
                        let nx = if k == "instructions"
                            && let Some(sub) = x.arr()
                        {
                            Value::Arr(rewrite_pay_then(sub, is_look, at))
                        } else {
                            rewrite_pay_node(x, is_look, at, moved)
                        };
                        (k.clone(), nx)
                    })
                    .collect(),
            )
        }
        Value::Arr(xs) => Value::Arr(
            xs.iter()
                .map(|x| rewrite_pay_node(x, is_look, at, moved))
                .collect(),
        ),
        _ => v.clone(),
    }
}

fn rewrite_pay_action(ins: &[Value], lead: usize) -> Swap<Vec<Value>> {
    let Some((j, is_look, then_ins)) = (0..ins.len().saturating_sub(1)).find_map(|j| {
        let (r, is_look) = pay_top_action(&ins[j])?;
        Some((j, is_look, if_paid(&ins[j + 1], r)?))
    }) else {
        return Ok(None);
    };
    let at =
        i64::try_from(results::start(&ins[..j])? + lead).map_err(|_| shape("reveal top source"))?;
    crate::fields::consume(
        &ins[j],
        "CR 701.20a/e: optional top-card look/reveal action",
    );
    crate::fields::consume(
        field(args(&ins[j + 1]), "condition"),
        "CR 701.20a/e: action chosen",
    );
    let head = if is_look {
        of(
            LOOK_TOP,
            obj(&[
                ("whose", bare("AbilityController")),
                ("count", of("Constant", Value::Int(1))),
            ]),
        )
    } else {
        of(PAY_OP, obj(&[("player", bare("AbilityController"))]))
    };
    let opt = opt_wrap(head, rewrite_pay_then(then_ins, is_look, at));
    let lib = of(
        "Zone",
        obj(&[
            ("filter", bare("Any")),
            ("kind", s("Card")),
            (
                "scope",
                obj(&[(
                    "Players",
                    obj(&[
                        ("players", of("One", bare("AbilityController"))),
                        ("zone", s("Library")),
                    ]),
                )]),
            ),
        ]),
    );
    let guarded = of(
        "If",
        obj(&[
            ("condition", ge_one(of("CountObjects", lib))),
            ("otherwise", instrs(vec![])),
            ("then", instrs(vec![opt])),
        ]),
    );
    let mut out = ins[..j].to_vec();
    out.push(guarded);
    out.extend_from_slice(&ins[j + 2..]);
    Ok(Some(out))
}

fn strip_hand_owner(f: &Value, owner: &Value) -> Option<Value> {
    let own = |x: &Value| {
        kind(x) == Some("OwnedBy") && kind(args(x)) == Some("One") && args(args(x)) == owner
    };
    let why = "CR 400.3, 108.3: cards in a player's hand are owned by them";
    if own(f) {
        crate::fields::consume(f, why);
        return Some(bare("Any"));
    }
    let parts = (kind(f) == Some("AllOf"))
        .then(|| args(f).arr())
        .flatten()?;
    if !parts.iter().any(own) {
        return None;
    }
    let mut kept = Vec::new();
    for p in parts {
        if own(p) {
            crate::fields::consume(p, why);
        } else {
            kept.push(p.clone());
        }
    }
    Some(match kept.len() {
        0 => bare("Any"),
        1 => kept.remove(0),
        _ => of("AllOf", Value::Arr(kept)),
    })
}

fn reorder_bottom(v: &Value, c: &Ctx<'_>) -> Option<Value> {
    let a = (c.bottom_ok && kind(v) == Some("ReorderLibrary")).then(|| args(v))?;
    let o = field(a, "objects");
    let ok = is_you(field(a, "chooser"))
        && is_you(field(a, "library_owner"))
        && field(a, "end").str() == Some("Bottom")
        && field(a, "order").str() == Some("Random")
        && kind(o) == Some("InZone")
        && field(args(o), "zone").str() == Some("Library")
        && is_observed(field(args(o), "objects"), c.r);
    if !ok {
        return None;
    }
    crate::fields::consume(
        v,
        "CR 401.4: remaining looked-at cards to bottom in random order",
    );
    let set = of(
        "Matching",
        obj(&[
            ("filter", bare("Any")),
            (
                "objects",
                with(&marked_obs(c.r, c.at), TOP, Value::Bool(true)),
            ),
        ]),
    );
    Some(of(BOTTOM, obj(&[("objects", set)])))
}

fn matches_observed(v: &Value, c: &Ctx<'_>) -> Option<Value> {
    if !c.single {
        return None;
    }
    let a = (kind(v) == Some("ObjectMatches")).then(|| args(v))?;
    let q = a.get("object").filter(|q| kind(q) == Some("Query"))?;
    if field(args(q), "index").int() != Some(0) {
        return None;
    }
    let objs = field(args(q), "objects");
    let same_lib = c
        .take
        .is_some_and(|t| field(args(t), "objects") == objs);
    if !(is_observed(objs, c.r) || same_lib) {
        return None;
    }
    crate::fields::consume(q, "CR 701.20e: testing the looked-at card");
    Some(match_ge_one(
        field(a, "filter").clone(),
        marked_obs(c.r, c.at),
    ))
}
