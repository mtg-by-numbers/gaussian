//! `gx-front::lower::replace`: a permanent's own replacement and prevention
//! effects that are not how it enters (CR 614.1, 614.1a, 615.1).
//!
//! Lowered, all battlefield replacements that name the whole event:
//!
//! - Gaining N more life (or N times as much) in place of the event's amount (`GainLifeTimes`, sb-run16, for the product): the event is
//!   `Player` `GainLife` of you, and the body is `ModifyEvent` `Cancel` then
//!   `GainLife` of `EventAmount + N` (`N * EventAmount`) to the same player
//!   (CR 614.1a). It lowers to
//!   [`Repl::GainLifePlus`](gx_ir::ability::Repl::GainLifePlus)
//!   ([`Repl::GainLifeTimes`](gx_ir::ability::Repl::GainLifeTimes)).
//!
//! - Another number of what a player would do (getting energy, CR 107.14; milling, CR 701.17a), or none
//!   of it (beginning an extra turn, CR 614.10): the event is that `Player` event, and the body is
//!   `ModifyEvent` `Cancel` then, unless there is none, the same deed of the same player
//!   ([`Repl::Deed`](gx_ir::ability::Repl::Deed)).
//! - An opponent's nontoken creature that would die is exiled and a token is
//!   created instead: the event is `ZoneChange` battlefield to
//!   graveyard of exactly `Creature`, `ControlledBy(OpponentsOf You)`,
//!   `Not(Token)`; the body is `ModifyEvent` `SetDestination` `Exile` then one
//!   `CreateTokens` for you (CR 614.1a, 614.6, 111.1). It lowers to
//!   [`Repl::DiesExileInstead`](gx_ir::ability::Repl::DiesExileInstead). A
//!   destination other than exile, a body without the token or a `from` other
//!   than the battlefield keeps the refusal.
//!
//! Any other shape returns `None`, so the `Replacement` arm keeps its
//! `Ability::Replacement` refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::dmgtrig::by_hit;
use super::replace_then::{Much, much};
use super::{Refusal, args, field, filter, kind, presented};
use crate::json::Value;
use gx_ir::ability::{Ability, Another, CounterRider, DamageClass, Deed, Repl};
use gx_ir::change::Change;
use gx_ir::enter::{Came, Changed, Entering};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet, Zone};
use gx_ir::rule::Rule;
use gx_ir::shield::{DamageEdit, DamageHow, RedirectTo};
use gx_ir::statics::{Scope as IrScope, StaticAbility};
use gx_ir::value::Value as Num;

/// Whether the `EventChange` `change` prevents all of the damage (CR 615.1):
/// `PreventDamage` of `All`. Schema 239 gave the change its amount; a
/// prevention of some of it is [`prevents_up_to`], "all but N" is
/// [`prevents_all_but`].
pub(crate) fn prevents_all(change: &Value) -> bool {
    field(change, "PreventDamage").str() == Some("All")
}

/// The amount the `EventChange` `change` leaves, when it prevents all but a number from 1
/// on (CR 615.1): `PreventDamage` of `AllBut`.
pub(crate) fn prevents_all_but(change: &Value) -> Option<u8> {
    let n = change.get("PreventDamage")?.get("AllBut")?;
    let n = (kind(n) == Some("Constant")).then(|| args(n).int())??;
    u8::try_from(n).ok().filter(|n| *n > 0)
}

/// The amount the `EventChange` `change` prevents, when it is "prevent the
/// next N of that damage" (CR 615.7): `PreventDamage` of `UpTo` (until schema
/// 238, `PreventSomeDamage`).
pub(crate) fn prevents_up_to(change: &Value) -> Option<&Value> {
    change.get("PreventDamage")?.get("UpTo")
}

/// The ability a `Replacement` ability's arguments `x` lower to, or `None`
/// for today's `Ability::Replacement` refusal (`super::ability::ability`).
pub fn ability(x: &Value) -> Option<Result<Ability, Refusal>> {
    if let Some(r) = super::replace_dies::instead(x) {
        return Some(Ok(Ability::Replacement(r)));
    }
    if field(x, "active").str() != Some("Battlefield") {
        return None;
    }
    let event = x.get("event")?;
    if let Some(player) = event.get("Player")
        && let Some(r) = search_top(player, x)
    {
        return Some(r);
    }
    let r = if let Some(damage) = event.get("Damage") {
        let then = super::replace_then::prevent_then(damage, x);
        if let Some(Err(e)) = then {
            return Some(Err(e));
        }
        prevent_counters(damage, x)
            .or_else(|| then?.ok())
            .or_else(|| super::replace_from::prevent_from(damage, x))
            .or_else(|| redirect_damage(damage, x))
            .or_else(|| super::replace_body::repl(event, x))?
    } else if let Some(enter) = event.get("Enter") {
        entering(enter, x)?
    } else if event.get("Measured").is_some() || event.get("EachPoint").is_some() {
        super::replace_body::repl(event, x).or_else(|| super::replace_draw::whole(event, x))?
    } else if let Some(object) = event.get("Object") {
        super::replace_dies::leaves_exiled(object, x)
            .or_else(|| super::replace_draw::of_object(object, x))?
    } else if let Some(tokens) = event.get("Tokens") {
        // Every token the engine makes is made by a spell's or an ability's
        // effect (CR 111.1), so tokens "an effect would create" are every
        // token created: `effect_only` either way names the same events.
        if !matches!(field(tokens, "effect_only"), Value::Bool(_)) {
            return None;
        }
        tokens_times(tokens, x).or_else(|| super::token_may::repl(tokens, x))?
    } else if let Some(counters) = event.get("Counters") {
        return Some(
            super::replace_put_counters::repl(counters, x)
                .map(|p| Ability::Replacement(Repl::PutCounters(Box::new(p)))),
        );
    } else {
        of_player(event, x)?
    };
    Some(Ok(Ability::Replacement(r)))
}

/// What a player would do or lose is changed: a `Player` event, or the first tokens they create in a turn.
fn of_player(event: &Value, x: &Value) -> Option<Repl> {
    if let Some(first) = event.get("FirstEachTurn") {
        return super::token_may::first(first.get("Tokens")?, x);
    }
    let player = event.get("Player")?;
    gain_life_plus(player, x)
        .or_else(|| super::replace_less::gain_instead(player, x))
        .or_else(|| super::replace_less::lose_times(player, x))
        .or_else(|| super::replace_draw::repl(player, x))
        .or_else(|| super::replace_draw::loss(player, x))
        .or_else(|| super::replace_draw::scry(player, x))
        .or_else(|| super::replace_draw::whole(event, x))
        .or_else(|| roll_extra_die(player, x))
        .or_else(|| deed(player, x))
}

/// The replacement of its controller's roll by one with an added die whose lowest result is ignored
/// (CR 706.2b, 706.6).
fn roll_extra_die(player: &Value, x: &Value) -> Option<Repl> {
    if field(player, "event").str() != Some("RollDice") {
        return None;
    }
    if filter::player_set(field(player, "players")).ok()? != PlayerSet::One(PlayerRef::You) {
        return None;
    }
    let [one] = field(field(x, "body"), "instructions").arr()? else {
        return None;
    };
    let chg = change(one)?;
    (chg.get("RollExtraDie").and_then(Value::str) == Some("Lowest"))
        .then_some(Repl::RollExtraDieLowest)
}

/// What enters is changed, for as long as the effect is there (CR 614.1c, 614.1d, 614.12): an `Enter` of
/// objects, where they come from apart, whose body is one change.
fn entering(e: &Value, x: &Value) -> Option<Repl> {
    if e.obj()?.len() != 1 {
        return None;
    }
    let (of, came) = came(e.get("objects")?);
    let objects = filter::filter(&of).ok()?;
    // The source is not on the battlefield as it enters itself.
    if matches!(objects, Filter::SameObject(_)) {
        return None;
    }
    let body = field(field(x, "body"), "instructions").arr()?;
    let [one] = body else {
        return attacking(body).then(|| {
            let to = Entering::Attacking;
            Repl::Entering(Box::new(Changed { objects, came, to }))
        });
    };
    let [(k, v)] = change(one)?.obj()? else {
        return None;
    };
    let to = match (k.as_str(), v) {
        ("SetTapped", Value::Bool(true)) => Entering::Tapped,
        ("SetTapped", Value::Bool(false)) => Entering::Untapped,
        ("SetController", v) if kind(v) == Some("AbilityController") => Entering::UnderYou,
        ("SetDestination", v) if v.str() == Some("Exile") => Entering::Exiled,
        ("SetDestination", v) if v.str() == Some("OwnersLibraryShuffled") => Entering::Shuffled,
        ("AddCounters", v) => match filter::number(field(v, "amount")).ok()? {
            Num::Fixed(n) => Entering::With(
                super::counter::object_kind(field(v, "kind")).ok()?,
                u8::try_from(n).ok()?,
            ),
            _ => return None,
        },
        _ => return None,
    };
    Some(Repl::Entering(Box::new(Changed { objects, came, to })))
}

/// Whether the changes of `body` are "tapped and attacking", whom or what being its controller's choice (CR
/// 508.4).
fn attacking(body: &[Value]) -> bool {
    let [tapped, joins] = body else { return false };
    let at = |c: &Value| {
        let x = field(field(c, "Entry"), "Attacking");
        x.obj().is_some_and(|m| m.len() == 2)
            && field(x, "or_planeswalker") == &Value::Bool(false)
            && field(x, "player").is_null()
    };
    change(tapped).and_then(|c| c.get("SetTapped")) == Some(&Value::Bool(true))
        && change(joins).is_some_and(at)
}

/// The filter `of` without its part that says where the object comes from, and what that part says: "that
/// wasn't cast" (CR 601.2), or "from exile or after being cast from exile" (CR 601.2a).
fn came(of: &Value) -> (Value, Came) {
    let uncast = |p: &Value| {
        kind(p) == Some("Not")
            && kind(args(p)) == Some("Cast")
            && (args(args(p)).obj()).is_some_and(|m| m.iter().all(|(_, v)| v.is_null()))
    };
    let exile = Filter::EnteredFrom(Zone::Exile);
    let cast = Filter::CastFrom(Zone::Exile);
    let either = |p: &Value| {
        kind(p) == Some("AnyOf")
            && matches!(filter::filter(p), Ok(Filter::AnyOf(v)) if v == [exile.clone(), cast.clone()])
    };
    let Some(parts) = args(of).arr().filter(|_| kind(of) == Some("AllOf")) else {
        return (of.clone(), Came::Anywhere);
    };
    let said = |p: &Value| match p {
        p if uncast(p) => Came::Uncast,
        p if either(p) => Came::FromExile,
        _ => Came::Anywhere,
    };
    let mut says = parts.iter().map(said).filter(|&c| c != Came::Anywhere);
    let (Some(one), None) = (says.next(), says.next()) else {
        return (of.clone(), Came::Anywhere);
    };
    let plain = |p: &&Value| said(p) == Came::Anywhere;
    let rest: Vec<Value> = parts.iter().filter(plain).cloned().collect();
    let all = vec![
        ("kind".into(), Value::Str("AllOf".into())),
        ("args".into(), Value::Arr(rest)),
    ];
    (Value::Obj(all), one)
}

/// Splits a `Replacement` ability whose event is `ReplacementEvent::Either`
/// into one `Ability::Replacement` per alternative, each lowered with the
/// shared active zone and body (CR 614.1, 614.6).
///
/// Returns `None` when `a` is not an `Either` replacement, when an M1 lane
/// already lowers `a` as a single registration, or when any alternative refuses
/// (keeping today's `Ability::Replacement` refusal).
///
/// One that waits for an event of a Planechase game ([`super::keyword_act::planechase`]) is no ability here.
pub fn abilities(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let inner = presented(a);
    if kind(inner) != Some("Replacement") || super::lanes::ability(a).is_some() {
        return None;
    }
    let Value::Obj(members) = args(inner) else {
        return None;
    };
    let event = args(inner).get("event")?;
    let word = event.get("Player").and_then(|p| p.get("event"));
    if word.is_some_and(super::keyword_act::planechase) {
        crate::fields::consume(
            args(inner),
            "CR 614.6: an event that never happens is never replaced",
        );
        return Some(Ok(Vec::new()));
    }
    let alts = event.get("Either").and_then(Value::arr)?;
    if alts.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(alts.len());
    collect_either(members, alts, &mut out).then_some(Ok(out))
}

fn collect_either(members: &[(String, Value)], alts: &[Value], out: &mut Vec<Ability>) -> bool {
    for ev in alts {
        if let Some(nested) = ev.get("Either").and_then(Value::arr) {
            if nested.is_empty() || !collect_either(members, nested, out) {
                return false;
            }
            continue;
        }
        let single_args = Value::Obj(
            members
                .iter()
                .map(|(k, v)| match k.as_str() {
                    "event" => (k.clone(), ev.clone()),
                    _ => (k.clone(), v.clone()),
                })
                .collect(),
        );
        let single = Value::Obj(vec![
            ("args".into(), single_args),
            ("kind".into(), Value::Str("Replacement".into())),
        ]);
        match super::ability::ability(&single) {
            Ok(ab @ Ability::Replacement(_)) => out.push(ab),
            _ => return false,
        }
    }
    true
}

/// Prevention of damage to this (the object it is attached to, other
/// creatures you control), then removing a +1/+1 counter from it or putting
/// one on it for each 1 damage prevented (CR 615.1, 615.5, 122.1): from any source.
/// The two instructions are one replacement, so it lowers to
/// [`Repl::PreventDamageCounters`]; the counters go on the damaged object (named as the event's
/// subject, or as this permanent when that is the recipient).
fn prevent_counters(damage: &Value, x: &Value) -> Option<Repl> {
    let [first, second] = x.get("body")?.get("instructions")?.arr()? else {
        return None;
    };
    if !prevents_all(change(first)?)
        || !by_hit(damage, true)
        || field(damage, "subject").str() != Some("Recipient")
        || field(damage, "source_kind").str() != Some("Any")
        || filter::filter(field(damage, "sources")).ok()? != Filter::Any
        || kind(second) != Some("Effect")
    {
        return None;
    }
    let dk = match field(damage, "kind").str()? {
        "Any" => DamageClass::Any,
        "Combat" => DamageClass::Combat,
        "Noncombat" => DamageClass::Noncombat,
        _ => return None,
    };
    let objects = filter::filter(field(damage, "recipients").get("Objects")?).ok()?;
    let op = field(args(second), "operation");
    let rider = match kind(op)? {
        "RemoveCounters" => remove_rider(op, &objects)?,
        "PutCounters" => {
            let [p] = field(args(op), "placements").arr()? else {
                return None;
            };
            let result = field(args(first), "result").int();
            let rider = match much(field(p, "amount"), result)? {
                Much::There => CounterRider::PutThatMany,
                Much::Prevented => CounterRider::PutPerPrevented,
            };
            let ok = is_plus_one(field(p, "kind"))
                && matches!(field(p, "selection"), Value::Null)
                && (objects_are(field(p, "recipients"), "EventSubject")
                    || (objects_are(field(p, "recipients"), "Source")
                        && objects == Filter::SameObject(ObjRef::Source)));
            ok.then_some(rider)?
        }
        _ => return None,
    };
    Some(Repl::PreventDamageCounters {
        objects,
        kind: dk,
        rider,
    })
}

/// The rider of a `RemoveCounters` `op`: one +1/+1 counter from this
/// permanent, or "that many" (the damage prevented, CR 615.5).
fn remove_rider(op: &Value, objects: &Filter) -> Option<CounterRider> {
    let [r] = field(args(op), "removals").arr()? else {
        return None;
    };
    let one = field(field(field(r, "amount"), "Count"), "Exactly");
    let many = kind(one) == Some("EventAmount");
    let ok = (many || (kind(one) == Some("Constant") && args(one).int() == Some(1)))
        && kind(field(r, "player")) == Some("AbilityController")
        && is_plus_one(field(r, "kind"))
        && matches!(field(r, "selection"), Value::Null)
        && objects_are(field(r, "recipients"), "Source")
        && *objects == Filter::SameObject(ObjRef::Source);
    ok.then_some(if many {
        CounterRider::RemoveThatMany
    } else {
        CounterRider::RemoveOne
    })
}

/// Whether counter kind `k` is the +1/+1 counter.
fn is_plus_one(k: &Value) -> bool {
    k.get("PowerToughness")
        .and_then(Value::arr)
        .is_some_and(|a| a.len() == 2 && a.iter().all(|n| n.int() == Some(1)))
}

/// Whether `v` names exactly the one object `what` (an `ObjectSet::One`).
fn objects_are(v: &Value, what: &str) -> bool {
    kind(v) == Some("Objects") && kind(args(v)) == Some("One") && kind(args(args(v))) == Some(what)
}

/// Gaining N more life than the event says (CR 614.1a):
/// the whole event is cancelled and replaced by gaining the event's amount
/// plus a constant to the same player.
fn gain_life_plus(player: &Value, x: &Value) -> Option<Repl> {
    if field(player, "event").str() != Some("GainLife")
        || filter::player_set(field(player, "players")).ok()? != PlayerSet::One(PlayerRef::You)
    {
        return None;
    }
    let ins = x.get("body")?.get("instructions")?.arr()?;
    let [cancel, gain] = ins else {
        return None;
    };
    if change(cancel)?.str() != Some("Cancel") {
        return None;
    }
    let op = args(gain).get("operation").unwrap_or(&Value::Null);
    if kind(gain) != Some("Effect") || kind(op) != Some("GainLife") {
        return None;
    }
    let a = args(op);
    if filter::player_set(field(a, "players")).ok()? != PlayerSet::One(PlayerRef::You) {
        return None;
    }
    let amount = field(a, "amount");
    // sb-run16: "you gain twice that much life instead" (CR 614.1a).
    if let Some(n) = times_constant(amount) {
        // Test-only wrong compile: "twice that much" read as "that much plus 2".
        if crate::toggle::on("gain-life-times-adds") {
            return Some(Repl::GainLifePlus(n));
        }
        return Some(Repl::GainLifeTimes(n));
    }
    add_constant(amount).map(Repl::GainLifePlus)
}

/// Whether the `Tokens` event `event` is one at a time (`each` false) and
/// limited to the tokens its controller creates. The player who creates a
/// token owns it and it enters under their control (CR 111.2): "tokens you
/// create" and "tokens under your control" name the same row.
pub(super) fn you_create(event: &Value) -> bool {
    let who = match (field(event, "controllers"), field(event, "creators")) {
        (c, Value::Null) if !c.is_null() => c,
        (Value::Null, c) if !c.is_null() => c,
        _ => return false,
    };
    filter::player_set(who).ok() == Some(PlayerSet::One(PlayerRef::You))
        && matches!(field(event, "each"), Value::Bool(false))
}

/// A replacement that changes the tokens a player creates (CR 614.1a,
/// 111.1): the event is `Tokens` of every kind of token, made under you by any
/// creator, one event at a time (`each` false), and the body is one
/// `ModifyEvent` `ReplaceTokens`: `N` copies of each and no other token
/// ([`Repl::TokensTimes`]), one copy of each and one more token of a fixed
/// face ("plus an additional ...", [`Repl::TokensChange`]), or no copy and a
/// token of a face for as many as the event made ("that many ... instead").
/// A kind of token the event is limited to, or a creator, wraps the change in
/// [`Repl::TokensOf`]; "that many ..." extras add one token for each the event
/// makes. Another count keeps the refusal.
fn tokens_times(event: &Value, x: &Value) -> Option<Repl> {
    if let Some(each) = tokens_each(event, x) {
        return Some(each);
    }
    if !you_create(event) {
        return tokens_under_you(event, x).or_else(|| any_tokens_times(event, x));
    }
    let limit = field(event, "tokens");
    let kind_filter = if kind(limit) == Some("Any") {
        Filter::Any
    } else {
        filter::filter(limit).ok()?
    };
    let replace = only_change(x)?.get("ReplaceTokens")?;
    let copies = field(replace, "copies").int()?;
    let list = field(replace, "tokens").arr()?;
    let (change, that_many) = match list {
        [] => {
            let n = u8::try_from(copies).ok()?;
            (Repl::TokensTimes(n), false)
        }
        [made] => {
            let amount = field(made, "amount");
            let (instead, that_many) = match (copies, kind(amount), args(amount).int()) {
                (1, Some("Constant"), Some(1)) => (false, false),
                (1, Some("EventAmount"), _) => (false, true),
                (0, Some("EventAmount"), _) => (true, false),
                _ => return None,
            };
            let token = change_token(made, PlayerRef::You).ok()?;
            (Repl::TokensChange { token, instead }, that_many)
        }
        _ => return None,
    };
    if matches!(change, Repl::TokensTimes(n) if n < 2) {
        return None;
    }
    if kind_filter == Filter::Any && !that_many {
        return Some(change);
    }
    Some(Repl::TokensOf {
        kind: Box::new(kind_filter),
        that_many,
        change: Box::new(change),
    })
}

/// Tokens an opponent would create are created under the replacement's controller instead
/// (CR 614.1a, 111.2, 616.1b).
fn tokens_under_you(event: &Value, x: &Value) -> Option<Repl> {
    let who = field(event, "controllers");
    if !field(event, "creators").is_null()
        || !matches!(field(event, "each"), Value::Bool(false))
        || kind(field(event, "tokens")) != Some("Any")
        || filter::player_set(who).ok() != Some(PlayerSet::Opponents(PlayerRef::You))
    {
        return None;
    }
    let set_ctl = only_change(x)?.get("SetController")?;
    (kind(set_ctl) == Some("AbilityController")).then_some(Repl::TokensUnderYou)
}

/// Every creation of tokens makes several times as many: whoever creates
/// them, and no other token in their place (CR 111.1, 614.1a).
fn any_tokens_times(event: &Value, x: &Value) -> Option<Repl> {
    let replace = only_change(x)?.get("ReplaceTokens")?;
    let n = u8::try_from(field(replace, "copies").int()?).ok()?;
    let whole = field(event, "controllers").is_null()
        && field(event, "creators").is_null()
        && matches!(field(event, "each"), Value::Bool(false))
        && kind(field(event, "tokens")) == Some("Any")
        && field(replace, "tokens").arr()?.is_empty();
    (whole && n > 1).then_some(Repl::AnyTokensTimes(n))
}

/// A replacement that makes one of each of several tokens for each token of a
/// kind its controller creates (CR 614.1a, 111.1, 111.2): the event is `Tokens`
/// of one kind made by you, each token its own event (`each` true), and the body
/// is one `ModifyEvent` `ReplaceTokens` of no copy and two or more tokens of
/// count one ([`Repl::TokensEach`]).
fn tokens_each(event: &Value, x: &Value) -> Option<Repl> {
    if !matches!(field(event, "each"), Value::Bool(true))
        || !field(event, "controllers").is_null()
        || filter::player_set(field(event, "creators")).ok()? != PlayerSet::One(PlayerRef::You)
        || !matches!(field(event, "effect_only"), Value::Bool(false))
    {
        return None;
    }
    let kind_filter = filter::filter(field(event, "tokens")).ok()?;
    let replace = only_change(x)?.get("ReplaceTokens")?;
    let list = field(replace, "tokens").arr()?;
    if field(replace, "copies").int()? != 0 || list.len() < 2 {
        return None;
    }
    let mut tokens = Vec::with_capacity(list.len());
    for made in list {
        let amount = field(made, "amount");
        if kind(amount) != Some("Constant") || args(amount).int() != Some(1) {
            return None;
        }
        tokens.push(change_token(made, PlayerRef::You).ok()?);
    }
    Some(Repl::TokensEach {
        kind: Box::new(kind_filter),
        tokens,
    })
}

/// One recipe of a `ReplaceTokens` change as a token the player `who`
/// creates, one of it (CR 614.1a, 111.1); the count is the caller's.
pub(super) fn change_token(
    t: &Value,
    who: PlayerRef,
) -> Result<Box<gx_ir::tokens::CreateTokens>, Refusal> {
    let Some(d) = field(t, "recipe").get("Defined") else {
        return Err("engine:token recipe".into());
    };
    let mut made_face = super::tokens::face(d)?;
    super::predefined::complete(&mut made_face, t)?;
    Ok(Box::new(gx_ir::tokens::CreateTokens {
        count: gx_ir::value::Value::Fixed(1),
        who,
        face: made_face,
    }))
}

/// A replacement of what a player would do with another number of it, or with nothing (CR 614.1a, 614.10):
/// the event is cancelled, and at most the same deed of the same player, in another number, takes its place.
fn deed(player: &Value, x: &Value) -> Option<Repl> {
    let players = filter::player_set(field(player, "players")).ok()?;
    let (cancel, rest) = x.get("body")?.get("instructions")?.arr()?.split_first()?;
    if change(cancel)?.str() != Some("Cancel") {
        return None;
    }
    let deed = match field(player, "event").str()? {
        "GetEnergy" => Deed::GetEnergy,
        "Mill" => Deed::Mill,
        "BeginExtraTurn" => Deed::ExtraTurn,
        _ => return None,
    };
    let to = match rest {
        [] if deed == Deed::ExtraTurn => Another::None,
        [one] if kind(one) == Some("Effect") => {
            let op = field(args(one), "operation");
            let (who, amount) = match (deed, kind(op)?) {
                (Deed::GetEnergy, "Keyword") => (
                    field(args(op), "actor"),
                    field(args(op).get("action")?.get("GainEnergy")?, "amount"),
                ),
                (Deed::Mill, "Mill") => (field(args(op), "players"), field(args(op), "amount")),
                _ => return None,
            };
            if !same_player(who, &players) {
                return None;
            }
            times_constant(amount)
                .map(Another::Times)
                .or_else(|| add_constant(amount).map(Another::Plus))?
        }
        _ => return None,
    };
    Some(Repl::Deed { players, deed, to })
}

/// Whether `who` is the player that the replaced event of one of `players` happens to: "that player", or
/// "you" when it is yours.
fn same_player(who: &Value, players: &PlayerSet) -> bool {
    if kind(who) == Some("One") {
        let one = args(who);
        if kind(one) == Some("EventSubject")
            || kind(one) == Some("Prior") && args(one).str() == Some("That")
        {
            return true;
        }
    }
    let you = PlayerSet::One(PlayerRef::You);
    *players == you && filter::player_set(who).is_ok_and(|w| w == you)
}

/// `Multiply(Constant n, EventAmount)` (either order) as `n`, from 2 on:
/// "`n` times that much" (CR 107.1, 614.1a).
pub(super) fn times_constant(v: &Value) -> Option<u8> {
    if kind(v) != Some("Multiply") {
        return None;
    }
    let [left, right] = args(v).arr()? else {
        return None;
    };
    let constant = if is_event_amount(right) {
        left
    } else if is_event_amount(left) {
        right
    } else {
        return None;
    };
    if kind(constant) != Some("Constant") {
        return None;
    }
    let n = args(constant).int().and_then(|n| u8::try_from(n).ok())?;
    (n >= 2).then_some(n)
}

/// The `EventChange` of a body that is exactly one `Effect` `ModifyEvent`.
fn only_change(x: &Value) -> Option<&Value> {
    let [one] = x.get("body")?.get("instructions")?.arr()? else {
        return None;
    };
    change(one)
}

/// The `EventChange` of one `Effect` `ModifyEvent` instruction `i`.
/// An opponent's search looks only at the top `n` cards of that library instead (CR 701.23, 614.1a):
/// a rule of the searching players, for the search to read. Any other event, body or player set is no
/// such replacement and keeps the refusal.
fn search_top(player: &Value, x: &Value) -> Option<Result<Ability, Refusal>> {
    if field(player, "event").str() != Some("SearchLibrary") {
        return None;
    }
    let players = filter::player_set(field(player, "players")).ok()?;
    let [cancel, top] = x.get("body")?.get("instructions")?.arr()? else {
        return None;
    };
    if change(cancel)?.str() != Some("Cancel") {
        return None;
    }
    let node = change(top)?.get("SearchTop")?;
    if kind(node) != Some("Constant") {
        return None;
    }
    let n = u8::try_from(args(node).int()?).ok().filter(|&n| n > 0)?;
    let rule = StaticAbility {
        scope: IrScope::Players(players),
        changes: vec![Change::Rule(Box::new(Rule::SearchTop(n)))],
        cond: None,
    };
    Some(Ok(Ability::Static(rule)))
}

pub(crate) fn change(i: &Value) -> Option<&Value> {
    if kind(i) != Some("Effect") {
        return None;
    }
    let op = args(i).get("operation").unwrap_or(&Value::Null);
    (kind(op) == Some("ModifyEvent")).then(|| field(args(op), "change"))
}

/// `EventAmount + N` (either operand order) as `N` (CR 107.1, 614.1a).
pub(crate) fn add_constant(v: &Value) -> Option<u8> {
    if kind(v) != Some("Add") {
        return None;
    }
    let [left, right] = args(v).arr()? else {
        return None;
    };
    let constant = if is_event_amount(left) {
        right
    } else if is_event_amount(right) {
        left
    } else {
        return None;
    };
    if kind(constant) != Some("Constant") {
        return None;
    }
    args(constant)
        .int()
        .and_then(|n| u8::try_from(n).ok())
        .filter(|&n| n > 0)
}

/// Whether `v` is the event's amount ("that much", CR 603.2).
pub(super) fn is_event_amount(v: &Value) -> bool {
    kind(v) == Some("EventAmount")
}

/// What a static's body does to a damage event (CR 614.1a, 615.1): the change
/// the M1P-8a lane has read from its `EventChange`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DamageChange {
    /// Prevent all of it (CR 615.1).
    PreventAll,
    /// Prevent `n` of it (CR 615.10).
    PreventUpTo(u8),
    /// Add `n` to it.
    Plus(u8),
    /// Multiply it by `n` (`n` from 2).
    Times(u8),
    /// Prevent all but `n` of it (CR 615.1).
    PreventAllBut(u8),
    /// Prevent half of it, rounded up (CR 615.1).
    HalfUp,
    /// Prevent half of it, rounded down (CR 615.1).
    PreventHalfDown,
    /// Take `n` off it, which prevents nothing (CR 614.1a).
    Minus(u8),
    /// Halve it, rounded down, which prevents nothing (CR 614.1a).
    HalfDown,
}

impl DamageChange {
    /// The change as a [`DamageHow`], `None` for a prevention of all or of a fixed amount.
    pub(crate) fn how(self) -> Option<DamageHow> {
        Some(match self {
            Self::Times(n) => DamageHow::Times(n),
            Self::Plus(n) => DamageHow::Plus(n),
            Self::Minus(n) => DamageHow::Minus(n),
            Self::HalfDown => DamageHow::HalfDown,
            Self::PreventAllBut(n) => DamageHow::PreventAllBut(n),
            Self::HalfUp => DamageHow::PreventHalfUp,
            Self::PreventHalfDown => DamageHow::PreventHalfDown,
            Self::PreventAll | Self::PreventUpTo(_) => return None,
        })
    }
}

/// What the `EventChange` `change` does to the damage, for a printed replacement and
/// for one an effect makes (CR 614.1a, 615.1).
pub(crate) fn damage_change(change: &Value) -> Option<DamageChange> {
    if prevents_all(change) {
        return Some(DamageChange::PreventAll);
    }
    if let Some(n) = prevents_all_but(change) {
        return Some(DamageChange::PreventAllBut(n));
    }
    if let Some(n) = prevents_up_to(change) {
        if let Some(change) = half(n) {
            return Some(change);
        }
        let n = (kind(n) == Some("Constant")).then(|| args(n).int())??;
        return u8::try_from(n)
            .ok()
            .filter(|n| *n >= 1)
            .map(DamageChange::PreventUpTo);
    }
    let set = change.get("SetAmount")?;
    add_constant(set)
        .map(DamageChange::Plus)
        .or_else(|| super::replace_less::damage(set))
        .or_else(|| times_constant(set).map(DamageChange::Times))
}

/// The prevention of `n`, where that is half the event's amount (CR 107.1a).
fn half(n: &Value) -> Option<DamageChange> {
    let a = args(n);
    let of_two = kind(n) == Some("Divide")
        && is_event_amount(field(a, "numerator"))
        && kind(field(a, "denominator")) == Some("Constant")
        && args(field(a, "denominator")).int() == Some(2);
    match field(a, "rounding").str().filter(|_| of_two)? {
        "Up" => Some(DamageChange::HalfUp),
        "Down" => Some(DamageChange::PreventHalfDown),
        _ => None,
    }
}

/// The object filter and the player set a damage event's recipients name.
pub(super) fn damage_recipients(recipients: &Value) -> Option<(Option<Filter>, Option<PlayerSet>)> {
    if recipients.str() == Some("Any") {
        return Some((Some(Filter::Any), Some(PlayerSet::All)));
    }
    if let Some(o) = recipients.get("Objects") {
        return Some((Some(filter::filter(o).ok()?), None));
    }
    if let Some(p) = recipients.get("Players") {
        return Some((None, Some(filter::player_set(p).ok()?)));
    }
    let r = recipients.get("ObjectsAndPlayers")?;
    let both = r.obj().is_some_and(|m| m.len() == 2)
        && r.get("objects").is_some()
        && r.get("players").is_some();
    both.then_some(())?;
    Some((
        Some(filter::filter(field(r, "objects")).ok()?),
        Some(filter::player_set(field(r, "players")).ok()?),
    ))
}

/// A static damage replacement (`lanes::m1p_dmgrepl`): any source filter
/// ([`damage_sources`]) and any recipients (CR 614.1a, 615.1); the compile decides which
/// filters it can name. `d` is a plain damage event.
pub(crate) fn damage_any(d: &Value, change: DamageChange) -> Option<Repl> {
    let dk = damage_class(d)?;
    let (objects, players) = damage_recipients(field(d, "recipients"))?;
    let sources = damage_sources(d)?;
    let none = || Filter::Not(Box::new(Filter::Any));
    match change {
        DamageChange::PreventAll => Some(Repl::PreventDamage {
            sources,
            objects: objects.unwrap_or_else(none),
            players,
            kind: dk,
        }),
        DamageChange::PreventUpTo(amount) => Some(Repl::PreventDamageAmount {
            sources,
            objects,
            players,
            kind: dk,
            amount,
        }),
        // These two name both recipient sets; a change for objects alone is a
        // `DamageEdit`.
        DamageChange::Plus(amount) if players.is_some() => Some(Repl::DamagePlus {
            sources,
            objects: objects.unwrap_or_else(none),
            players: players?,
            kind: dk,
            amount,
        }),
        DamageChange::Times(factor) if dk == DamageClass::Any && players.is_some() => {
            Some(Repl::DamageMultiply {
                sources,
                objects: objects.unwrap_or_else(none),
                players: players?,
                factor,
            })
        }
        // The other multipliers, additions and halvings (#2726, #7307).
        _ => Some(Repl::DamageEdit(Box::new(DamageEdit {
            sources,
            objects,
            players,
            kind: dk,
            how: change.how()?,
        }))),
    }
}

/// General static damage redirection (CR 614.9): any source filter and recipients
/// sent to this permanent, its host, its controller, or the damage source's controller.
fn redirect_damage(d: &Value, x: &Value) -> Option<Repl> {
    let [one] = x.get("body")?.get("instructions")?.arr()? else {
        return None;
    };
    let r = change(one)?.get("RedirectDamage")?;
    if field(r, "amount").str() != Some("All")
        || !by_hit(d, true)
        || field(d, "subject").str() != Some("Recipient")
    {
        return None;
    }
    let to = redirect_to(field(r, "recipients"))?;
    let dk = damage_class(d)?;
    let sources = damage_sources(d)?;
    let (objects, players) = damage_recipients(field(d, "recipients"))?;
    Some(Repl::RedirectDamage {
        sources,
        objects: objects.unwrap_or_else(|| Filter::Not(Box::new(Filter::Any))),
        players,
        kind: dk,
        to,
    })
}

/// The one object or player the damage is dealt to instead, by the words both a printed
/// redirect and one an effect makes use (CR 614.9); `None` for what an effect names.
pub(super) fn redirect_to(to: &Value) -> Option<RedirectTo> {
    let one = (kind(args(to)) == Some("One")).then(|| args(args(to)))?;
    Some(match (kind(to), kind(one)) {
        (Some("Objects"), Some("Source")) => RedirectTo::Source,
        (Some("Objects"), Some("AttachedTo")) if kind(args(one)) == Some("Source") => {
            RedirectTo::AttachedHost
        }
        (Some("Players"), Some("AbilityController")) => RedirectTo::Controller,
        (Some("Players"), Some("ControllerOf"))
            if kind(args(one)) == Some("Damage") && args(args(one)).str() == Some("Source") =>
        {
            RedirectTo::SourceController
        }
        (Some("Players"), Some("ControllerOf"))
            if kind(args(one)) == Some("AttachedTo") && kind(args(args(one))) == Some("Source") =>
        {
            RedirectTo::HostController
        }
        _ => return None,
    })
}

/// Which damage a damage event `d` is about (CR 120.2).
pub(super) fn damage_class(d: &Value) -> Option<DamageClass> {
    match field(d, "kind").str()? {
        "Any" => Some(DamageClass::Any),
        "Combat" => Some(DamageClass::Combat),
        "Noncombat" => Some(DamageClass::Noncombat),
        _ => None,
    }
}

/// "[The] [combat] damage [that would be dealt by ...] can't be prevented", as a printed ability says it
/// (CR 615.12): by any source where `sources` names none.
pub(super) fn not_prevented(x: &Value) -> Result<Ability, Refusal> {
    super::statics::check_keys(x, &["combat_only", "sources"])?;
    let sources = match (field(x, "sources"), kind(field(x, "sources"))) {
        (Value::Null, _) => Filter::Any,
        // Wrong lowering (`UnpreventedFromEverySource`): the named sources are not read.
        _ if crate::toggle::on("unprevented-from-every-source") => Filter::Any,
        (s, Some("One")) => Filter::SameObject(filter::obj_ref(args(s))?),
        (s, Some("Zone"))
            if kind(args(s)) == Some("Permanent")
                && field(field(args(s), "scope"), "Shared").str() == Some("Battlefield") =>
        {
            on_zone(filter::filter(field(args(s), "filter"))?, Zone::Battlefield)
        }
        _ => return Err(super::shape("damage sources")),
    };
    // Wrong lowering (`UnpreventedCombatWordDropped`): all of their damage.
    let combat = field(x, "combat_only") == &Value::Bool(true)
        && !crate::toggle::on("unprevented-combat-word-dropped");
    let kind = [DamageClass::Any, DamageClass::Combat][usize::from(combat)];
    Ok(Ability::Replacement(Repl::DamageEdit(Box::new(
        DamageEdit {
            sources,
            objects: Some(Filter::Any),
            players: Some(PlayerSet::All),
            kind,
            how: DamageHow::CantBePrevented,
        },
    ))))
}

/// The source filter of a plain damage event `d`. Its `source_kind` keeps two texts apart:
/// one that names a type alone means a permanent on the battlefield (`Permanent`,
/// CR 109.2) or a spell on the stack (`Spell`, CR 109.2b); one that names a source means it in
/// any zone (`Any`, CR 109.2c, 609.7c). Any other kind answers `None`.
pub(super) fn damage_sources(d: &Value) -> Option<Filter> {
    let sources = filter::filter(field(d, "sources")).ok()?;
    Some(match field(d, "source_kind").str()? {
        "Any" => sources,
        "Permanent" => on_zone(sources, Zone::Battlefield),
        "Spell" => on_zone(sources, Zone::Stack),
        _ => return None,
    })
}

/// `f` and also in zone `z`.
fn on_zone(f: Filter, z: Zone) -> Filter {
    let z = Filter::Zone(z);
    if f == Filter::Any {
        z
    } else if matches!(f, Filter::SameObject(_)) {
        // The source itself, or what it is attached to, is already a permanent.
        f
    } else {
        Filter::AllOf(vec![f, z])
    }
}
