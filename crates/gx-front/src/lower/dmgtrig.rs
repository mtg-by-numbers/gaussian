//! `gx-front::lower::dmgtrig`: the dmgtrig lowering family: damage as a trigger event (CR 603.2, 120.1, 510.2).
//!
//! "Whenever this deals combat damage to a player" and its relatives lower to
//! [`DamageEvent`]. Lowered: damage from permanents (or from any source with no
//! test on it), combat damage, damage that is not, or damage of any kind, to players, to objects or to
//! either, one occurrence for each source and recipient, one for each
//! recipient (CR 510.2: several sources at once), or one for each source
//! (CR 603.2c, 510.2: several recipients at once), or one for the whole batch. In such a trigger's body,
//! `EventAmount` ("that much") lowers to `Expr::EventAmount` (CR 603.2, 120.3),
//! also in the body of a trigger on life gained or lost (CR 119.3);
//! anywhere else it refuses by its kind as before. Refused by name: other
//! groupings, kinds and source kinds, and a recipient that names a target or
//! another event object (`shape:damage refers to event`).
//!
//! A body that names the damaged object ([`recipient`]) lowers about the recipient.
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md#algorithms); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{filter, player_set};
use super::flow::condition;
use super::{Refusal, args, field, kind, replace_nodes, shape};
use crate::json::Value;
use core::cell::Cell;
use gx_ir::ability::{PlayerDeed, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::dmgtrig::{DamageEvent, DamageKind, Per, Recipients, Subject};
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation};
use gx_ir::flow::Cond;
use gx_ir::value::Value as Num;
use std::borrow::Cow;

pub(super) mod recipient;
pub use recipient::lowered as recipient_lowered;

/// [`IN_BODY`]: not a damage trigger's body.
const NONE: u8 = 0;
/// [`IN_BODY`]: a damage trigger's body.
const DAMAGE: u8 = 1;
/// [`IN_BODY`]: the body of damage of one source, about its recipient ([`dealer`]).
const BY_ONE: u8 = 11;
/// [`IN_BODY`]: a damage trigger's body, of damage the ability's source alone deals ([`dealer`]).
const BY_SOURCE: u8 = 12;
/// [`IN_BODY`]: the body of damage grouped by recipient about the source, whose
/// "those creatures" is the batch's sources that hit the recipient ([`members`]).
const MEMBERS: u8 = 2;
/// [`IN_BODY`]: the body of a trigger on life gained or lost, whose "that
/// much" is the event's points, on counters put or removed in one batch, on energy or on a scry.
const AMOUNT: u8 = 3;
/// [`IN_BODY`]: the body of a trigger on the cards one event moves, whose "that
/// many" counts them (CR 603.2c, 608.2h).
const MOVED: u8 = 4;
/// [`IN_BODY`]: the condition of a damage event, which reads the damage before
/// the ability triggers (CR 603.2).
const EVENT: u8 = 5;
/// [`IN_BODY`]: a damage trigger's body, of damage from a source to "you" alone ([`to_you`]).
const TO_YOU: u8 = 6;
/// [`IN_BODY`]: [`MEMBERS`] and [`TO_YOU`] at once.
const MEMBERS_TO_YOU: u8 = 7;
/// [`IN_BODY`]: the body of a trigger on a batch of damage to players, which may count those
/// players and reads no amount of damage (CR 603.2c, 608.2h, [`dealt_to`]).
const DEALT_TO: u8 = 8;
/// [`IN_BODY`]: the body of a trigger on dice rolled, whose number is the highest result ([`rolled`]).
const ROLLED: u8 = 9;
/// [`IN_BODY`]: the "if" of a trigger on a loyalty ability activated, whose number is the loyalty counters removed
/// to pay for it ([`loyalty_removed`]).
const LOYALTY_PAID: u8 = 10;

std::thread_local! {
    /// What kind of damage trigger's body is being lowered ([`NONE`], [`DAMAGE`], [`MEMBERS`]).
    static IN_BODY: Cell<u8> = const { Cell::new(NONE) };
}

/// Restores the previous [`IN_BODY`] flag on drop so a panic inside a trigger
/// body or announcement cannot leave `EventAmount` enabled on this thread.
struct InBodyGuard(u8);

impl Drop for InBodyGuard {
    fn drop(&mut self) {
        IN_BODY.with(|c| c.set(self.0));
    }
}

/// The body of the damage event `d` about its source ([`IN_BODY`]).
fn about_source(d: &DamageEvent) -> u8 {
    // CR 510.2, 603.2c: one trigger for each damaged recipient, about the sources.
    let members = d.per == Per::Recipient
        && !matches!(&d.recipients, Recipients::Objects(f) if *f != Filter::Any);
    let you = d.recipients == Recipients::Players(PlayerSet::One(PlayerRef::You));
    match (members, you) {
        (true, true) => MEMBERS_TO_YOU,
        (true, false) => MEMBERS,
        (false, true) => TO_YOU,
        (false, false) if super::evsubj::is_self_source(&d.sources) => BY_SOURCE,
        (false, false) => DAMAGE,
    }
}

/// The source of the damage, in the body of damage about its recipient: the event's other object
/// (CR 603.2, 608.2h), or the ability's own source, which dealt it. `None` where the damage may have
/// several sources.
pub(super) fn dealer(side: &Value) -> Option<ObjRef> {
    match IN_BODY.with(Cell::get) {
        _ if side.str() != Some("Source") => None,
        BY_ONE => Some(ObjRef::EventOther),
        BY_SOURCE => Some(ObjRef::Source),
        _ => None,
    }
}

/// Whether `ev` is damage dealt to players.
fn damaged_players(ev: &TriggerEvent) -> bool {
    matches!(ev, TriggerEvent::Damage(d) if matches!(d.recipients, Recipients::Players(_)))
}

/// Runs `f`, the lowering of the body of a trigger on `event`, with
/// `EventAmount` lowered when `event` is damage ([`amount`]).
pub fn body<T>(event: &TriggerEvent, f: impl FnOnce() -> T) -> T {
    let on = match event {
        TriggerEvent::Damage(d) if d.subject == Subject::Source => about_source(d),
        TriggerEvent::Damage(d) if d.per == Per::SourceRecipient => BY_ONE,
        TriggerEvent::Damage(_) => DAMAGE,
        TriggerEvent::PairOther(x, _) if matches!(**x, TriggerEvent::Damage(_)) => {
            return body(x, f);
        }
        // CR 119.3: the engine keeps the points of a gain or loss on the trigger.
        TriggerEvent::GainsLife(_) | TriggerEvent::LosesLife(_) => AMOUNT,
        // CR 701.22d, 107.14: the cards looked at while scrying, and the energy one event gives.
        TriggerEvent::Scries(_) | TriggerEvent::GetsEnergy(_) => AMOUNT,
        // CR 706.2: the highest result of the instruction that rolled.
        TriggerEvent::Does(PlayerDeed::RollsDice, _) => ROLLED,
        TriggerEvent::Does(PlayerDeed::RollsADie | PlayerDeed::RollsToVisit, _) => AMOUNT,
        // CR 701.57b, 608.2h: the number they discovered for.
        TriggerEvent::Does(PlayerDeed::Discovers, _) => AMOUNT,
        // CR 701.37c, 107.3, 702.37e: the X of the ability that made it monstrous, or the morph cost paid.
        TriggerEvent::BecomesMonstrous(_)
        | TriggerEvent::TurnsFaceUp { .. }
        | TriggerEvent::TurnedFaceUp(_) => AMOUNT,
        // CR 603.2c, 122.6: the counters one event puts on, or takes from, one object.
        TriggerEvent::CountersPut { .. } | TriggerEvent::CountersRemoved { each: false, .. } => {
            AMOUNT
        }
        TriggerEvent::Batch(x)
            if matches!(
                **x,
                TriggerEvent::ZoneChange { .. }
                    | TriggerEvent::Discarded { .. }
                    | TriggerEvent::Mills { .. }
                    | TriggerEvent::BecomesUntapped(_)
            ) =>
        {
            MOVED
        }
        TriggerEvent::Batch(x) if damaged_players(x) => DEALT_TO,
        TriggerEvent::OnceEachTurn(x)
        | TriggerEvent::OnceEver(x)
        | TriggerEvent::NthEachTurn(x, _) => return body(x, f),
        _ => NONE,
    };
    let _guard = InBodyGuard(IN_BODY.with(|c| c.replace(on)));
    f()
}

/// Runs `f`, the lowering of a text that follows damage as a trigger's body does, with `EventAmount`
/// lowered in all of it: also where its instructions are counted before the trigger is read.
pub(super) fn after_damage<T>(f: impl FnOnce() -> T) -> T {
    let _guard = InBodyGuard(IN_BODY.with(|c| c.replace(DAMAGE)));
    f()
}

/// Whether `ev` is one die rolled, or a roll to visit: its amount is the result (CR 706.2, 701.52a).
fn is_roll(ev: &Value) -> bool {
    let event = ev.get("Player").and_then(|p| p.get("event"));
    matches!(
        event.and_then(Value::str),
        Some("RollsADie" | "RollsToVisit")
    )
}

/// Runs `f`, the lowering of the "if" of a trigger on `ev` (CR 603.4), with `EventAmount` lowered when `ev` is a roll:
/// a trigger on a roll to visit that asks for its result; and [`loyalty_removed`] when it is a loyalty ability
/// activated.
pub(super) fn roll_condition<T>(ev: &Value, f: impl FnOnce() -> T) -> T {
    if is_roll(ev) {
        return event_condition(ev, f);
    }
    let heard = ev.get("Activated").map(|a| field(a, "abilities"));
    if heard.is_some_and(|a| kind(a) == Some("OnStack") && args(a).str() == Some("Loyalty")) {
        let _guard = InBodyGuard(IN_BODY.with(|c| c.replace(LOYALTY_PAID)));
        return f();
    }
    f()
}

/// `EventActivationCountersRemoved` of `a`: the loyalty counters removed to activate the loyalty ability whose
/// trigger's "if" is being lowered (CR 606.4, 603.4). `None` for any other counter or place.
pub(super) fn loyalty_removed(a: &Value) -> Option<Num> {
    let named = field(a, "kind").get("Named").and_then(Value::str) == Some("LoyaltyCounter");
    (named && IN_BODY.with(Cell::get) == LOYALTY_PAID)
        .then(|| Num::Expr(Box::new(Expr::EventAmount)))
}

/// [`after_damage`] of a text that is followed for each source of the damage apart ([`dealer`]).
pub(super) fn after_damage_by_one<T>(f: impl FnOnce() -> T) -> T {
    let _guard = InBodyGuard(IN_BODY.with(|c| c.replace(BY_ONE)));
    f()
}

/// Runs `f`, the lowering of the condition of the trigger event `ev`, with
/// `EventAmount` lowered when `ev` is damage: "is dealt 3 or more damage" (CR 603.2, 120.3).
pub(super) fn event_condition<T>(ev: &Value, f: impl FnOnce() -> T) -> T {
    // A batch's damage has no one amount to compare.
    let one = |d: &Value| !batched(d);
    let on = if ev.get("Damage").is_some_and(one) || is_roll(ev) {
        EVENT
    } else {
        NONE
    };
    let _guard = InBodyGuard(IN_BODY.with(|c| c.replace(on)));
    f()
}

/// Whether the body being lowered is of damage from a source to "you" alone: "that player" is then
/// not the damaged one (CR 109.5).
pub(super) fn to_you() -> bool {
    matches!(IN_BODY.with(Cell::get), TO_YOU | MEMBERS_TO_YOU)
}

/// Runs `f` outside any trigger body: a mode's target filter, or any other
/// part of an announcement, is lowered while `EventAmount` is refused
/// (CR 603.2, 700.2c). Exact mirror of [`body`].
pub(super) fn outside<T>(f: impl FnOnce() -> T) -> T {
    let _guard = InBodyGuard(IN_BODY.with(|c| c.replace(NONE)));
    f()
}

/// `EventAmount`: the damage the triggering event dealt (summed over a
/// recipient's group, CR 603.2, 120.3) inside a damage trigger's body, or
/// `None` for today's `Expr::EventAmount` refusal anywhere else.
pub fn amount() -> Option<Num> {
    let on = IN_BODY.with(Cell::get);
    // Wrong lowering (CR 119.3, 603.2): "that much" of a life event reads one.
    if on == AMOUNT && crate::toggle::on("life-trigger-amount-one") {
        return Some(Num::Fixed(1));
    }
    if on == MOVED {
        return Some(Num::Count(Box::new(ObjSet::EventGroup)));
    }
    // The engine counts a batch's players, not its damage.
    (!matches!(on, NONE | DEALT_TO | ROLLED | LOYALTY_PAID))
        .then(|| Num::Expr(Box::new(Expr::EventAmount)))
}

/// The number of players a batch of damage was dealt to (`CountPlayers` of `DamageRecipients`), in
/// that trigger's body: the event's own number there (CR 603.2c, 608.2h). `None` anywhere else.
pub(super) fn dealt_to() -> Option<Num> {
    (IN_BODY.with(Cell::get) == DEALT_TO).then(|| Num::Expr(Box::new(Expr::EventAmount)))
}

/// The highest result of the dice whose roll the trigger heard, in that trigger's body (CR 706.2): the
/// event's own number there. `None` anywhere else.
pub(super) fn rolled() -> Option<Num> {
    (IN_BODY.with(Cell::get) == ROLLED).then(|| Num::Expr(Box::new(Expr::EventAmount)))
}

/// `ObjectSet::Damage` of the sources ("those creatures", CR 510.2, 603.2c, 608.2c):
/// the event group of a damage trigger grouped by recipient about the source, else
/// `None` for the refusal by its kind (the recipients, or anywhere else).
pub fn members(args: &Value) -> Option<ObjSet> {
    let on = IN_BODY.with(Cell::get);
    (matches!(on, MEMBERS | MEMBERS_TO_YOU) && args.str() == Some("Source"))
        .then_some(ObjSet::EventGroup)
}

/// The event an `EventSpec` `ev` of damage lowers to, or `None` for today's `<kind>Event::<event>` refusal (`super::ability::trigger_event`).
pub fn event(ev: &Value) -> Option<Result<TriggerEvent, Refusal>> {
    let a = ev.get("Damage")?;
    let batch = batched(a);
    Some(damage(a).map(sides).map(|ev| {
        if batch {
            // CR 603.2c, 510.2: "one or more creatures deal damage to one or more players".
            TriggerEvent::Batch(Box::new(ev))
        } else {
            ev
        }
    }))
}

/// The event of `d`: the plain damage event, or, for damage about a tested
/// recipient whose source is tested too, the pair of the two (CR 603.2, 120.3).
/// The row reads its own source and what that is attached to by itself.
fn sides(mut d: DamageEvent) -> TriggerEvent {
    let row_reads = matches!(
        d.sources,
        Filter::Any | Filter::SameObject(ObjRef::Source | ObjRef::AttachedToSource)
    );
    let pair = d.subject == Subject::Recipient
        && d.per == Per::SourceRecipient
        && !row_reads
        && matches!(&d.recipients, Recipients::Objects(f) if *f != Filter::Any);
    if !pair {
        return TriggerEvent::Damage(Box::new(d));
    }
    let sources = core::mem::replace(&mut d.sources, Filter::Any);
    TriggerEvent::PairOther(Box::new(TriggerEvent::Damage(Box::new(d))), sources)
}

/// "The monarch" (CR 726.1) as the players who are it, of which there is at most one: `Matching` of that
/// state; any other set as it is.
fn holders(set: &Value) -> Cow<'_, Value> {
    let who = args(set);
    if kind(set) != Some("One") || kind(who) != Some("Holder") {
        return Cow::Borrowed(set);
    }
    let obj =
        |m: Vec<(&str, Value)>| Value::Obj(m.into_iter().map(|(k, v)| (k.into(), v)).collect());
    let node = |k: &str, a| obj(vec![("kind", Value::Str(k.into())), ("args", a)]);
    let state = obj(vec![
        ("player", node("Bound", Value::Int(0))),
        ("state", args(who).clone()),
    ]);
    let who = obj(vec![
        ("binding", Value::Int(0)),
        ("condition", node("PlayerState", state)),
    ]);
    Cow::Owned(node("Matching", who))
}

/// A damage event `ev` whose recipients, an attack whose defenders, or a step whose player, are "a player who
/// <condition>" (`Matching`, CR 603.2, 510.2, 508.3a, 603.2b), "the monarch" among them: the same event to any player, as
/// JSON, and the leading effect that tests that player at the event and never
/// again (it is no intervening "if", CR 603.4). The player the loop names by its
/// binding is the event's player; or `None` for any other event.
pub fn matching(ev: &Value) -> Option<Result<(Value, Effect), Refusal>> {
    let (event, who) = [
        ("Damage", "recipients"),
        ("Attack", "defenders"),
        ("Turn", "players"),
    ]
    .into_iter()
    .find(|(event, _)| ev.get(event).is_some())?;
    let d = ev.get(event)?;
    let set = if event == "Turn" {
        d.get(who)?
    } else {
        d.get(who)?.get("Players")?
    };
    if event == "Damage"
        && let Some(cond) = its_defender(d, set)
    {
        return Some(cond.and_then(|c| to_any_player((event, d), who, c)));
    }
    let m = holders(set);
    if kind(&m) != Some("Matching") || super::atkdef::defender_cond(ev).is_some() {
        return None;
    }
    let since = crate::fields::mark();
    let done = matching_of((event, d), who, args(&m));
    if let (Ok(_), Cow::Owned(copy)) = (&done, &m) {
        crate::fields::read_rewritten(since, set, copy);
    }
    Some(done)
}

/// "Deals combat damage to defending player" (CR 506.2, 508.5, 510.1c): the test that the source `d` names is attacking
/// the event's player, or a permanent of theirs. Redirected damage may go to somebody else. `None` for other recipients.
fn its_defender(d: &Value, set: &Value) -> Option<Result<Cond, Refusal>> {
    let who = (kind(set) == Some("One")).then(|| args(set))?;
    if kind(who) != Some("DefendingPlayerOf") {
        return None;
    }
    let source = field(d, "sources");
    if kind(source) != Some("SameObject") || args(source) != args(who) {
        return Some(Err(shape("defending player of another object")));
    }
    Some(match super::filter::filter(source) {
        Ok(Filter::SameObject(o)) => Ok(Cond::Is(
            o,
            Filter::AttackingPlayerOrWalker(Relation::EventSubject),
        )),
        Ok(_) => Err(shape("defending player of another object")),
        Err(e) => Err(e),
    })
}

fn matching_of(
    (event, d): (&str, &Value),
    who: &str,
    m: &Value,
) -> Result<(Value, Effect), Refusal> {
    let n = m
        .get("binding")
        .and_then(Value::int)
        .ok_or_else(|| shape("damage recipients"))?;
    let (release, copy) = (field(m, "condition"), rebound(field(m, "condition"), n));
    let since = crate::fields::mark();
    let cond = condition(&copy)?;
    // #3536: the loop's player read as the event's (CR 603.2): what the test read
    // in that copy is the release's condition, read.
    crate::fields::read_rewritten(since, release, &copy);
    to_any_player((event, d), who, cond)
}

/// The event `d` to any player in its member `who`, and the leading effect that tests `cond` at the event.
fn to_any_player(
    (event, d): (&str, &Value),
    who: &str,
    cond: Cond,
) -> Result<(Value, Effect), Refusal> {
    let Value::Obj(members) = d else {
        return Err(shape("damage recipients"));
    };
    let any = Value::Obj(vec![("kind".into(), Value::Str("All".into()))]);
    let members = members
        .iter()
        .map(|(k, v)| match k.as_str() {
            k if k == who && event == "Turn" => (k.into(), any.clone()),
            k if k == who => (k.into(), Value::Obj(vec![("Players".into(), any.clone())])),
            _ => (k.clone(), v.clone()),
        })
        .collect();
    let ev = Value::Obj(vec![(event.into(), Value::Obj(members))]);
    Ok((ev, Effect::Intervening(Cond::OnEvent(Box::new(cond)))))
}

/// `v` with the loop player numbered `n` read as the event's player.
fn rebound(v: &Value, n: i64) -> Value {
    replace_nodes(v, &mut |v| {
        (kind(v) == Some("Bound") && v.get("args").and_then(Value::int) == Some(n)).then(|| {
            // Wrong reading (scenario mutant): what the event's player is, is asked of you.
            let who = match crate::toggle::on("matched-player-is-you") {
                true => "AbilityController",
                false => "EventSubject",
            };
            Value::Obj(vec![("kind".into(), Value::Str(who.into()))])
        })
    })
}

/// What one event of the damage `d` is when several sources deal damage, or several
/// recipients are dealt it, at the same time (CR 510.2, 603.2c). `None`: a grouping not read,
/// or all of it at once ([`batched`]). These two are the readers of `grouping`.
fn per(d: &Value) -> Option<Per> {
    match field(d, "grouping").str()? {
        "SourceRecipient" => Some(Per::SourceRecipient),
        "Recipient" => Some(Per::Recipient),
        "Source" => Some(Per::Source),
        _ => None,
    }
}

/// Whether all the damage `d` dealt at the same time is one event (CR 603.2c).
fn batched(d: &Value) -> bool {
    field(d, "grouping").str() == Some("Batch")
}

/// The arguments of the triggered ability `x` and its event with "if any of that damage was dealt by" a
/// permanent of a kind said by the event alone (CR 603.2c, 603.4): combat damage to players, all of it one
/// event, so the ability hears the damage those permanents deal. Who dealt it does not change, and the
/// second look of the "if" finds nothing new. `None` for any other trigger.
pub(super) fn dealt_by(x: &Value, ev: &Value) -> Option<(Value, Value)> {
    let d = ev.get("Damage").filter(|d| batched(d))?;
    let is = |k: &str, w: &str| field(d, k).str() == Some(w);
    let any = kind(field(d, "sources")) == Some("Any");
    let to_players = field(d, "recipients").get("Players").is_some();
    // CR 510.1: only creatures deal combat damage.
    let combat = is("kind", "Combat") && is("source_kind", "Any");
    if !(combat && is("subject", "Recipient") && any && to_players) {
        return None;
    }
    let cond = x.get("intervening_if")?;
    if kind(cond) != Some("Compare") {
        return None;
    }
    let c = args(cond);
    let set = args(field(c, "left"));
    let test_node = field(c, "test");
    let test = args(test_node);
    let val = field(test, "value");
    let least = kind(test_node) == Some("Compare")
        && field(test, "comparison").str() == Some("GreaterOrEqual")
        && kind(val) == Some("Constant")
        && args(val).int() == Some(1);
    let of_it = kind(field(c, "left")) == Some("CountObjects")
        && kind(set) == Some("Matching")
        && kind(field(args(set), "objects")) == Some("Damage")
        && args(field(args(set), "objects")).str() == Some("Source");
    if !least || !of_it {
        return None;
    }
    let by = field(args(set), "filter");
    // Wrong lowering a scenario turns on: the damage of any source is heard.
    let unread = crate::toggle::on("damage-dealt-by-unread");
    let said = |(k, v): &(String, Value)| {
        let v = match k.as_str() {
            "sources" if !unread => by.clone(),
            "subject" => Value::Str("Source".into()),
            "source_kind" => Value::Str("Permanent".into()),
            _ => v.clone(),
        };
        (k.clone(), v)
    };
    let d = Value::Obj(d.obj()?.iter().map(said).collect());
    let x = super::anyof::with(x, "intervening_if", &Value::Null);
    Some((x, Value::Obj(vec![("Damage".into(), d)])))
}

/// The arguments of the triggered ability `x` on the damage `ev`, one event for each source and recipient, whose "if"
/// compares the damage with the toughness of the creature it was dealt to, and its event with that comparison as a
/// condition of its own: it is part of what the ability hears, and nothing asks it again (CR 603.2, 603.4). The two
/// are read about the recipient already ([`recipient`]). `None` for any other trigger.
pub(super) fn dealt_its_toughness(x: &Value, ev: &Value) -> Option<(Value, Value)> {
    let d = ev.get("Damage")?;
    let hit = per(d) == Some(Per::SourceRecipient);
    let c = x.get("intervening_if")?;
    let said = |k: &str, v: Value| (k.to_owned(), v);
    let own = field(d, "subject").str() == Some("Recipient") && hit && compares_toughness(c);
    own.then(|| {
        let inner = vec![said("condition", c.clone()), said("event", ev.clone())];
        let event = Value::Obj(vec![said("Filtered", Value::Obj(inner))]);
        (super::anyof::with(x, "intervening_if", &Value::Null), event)
    })
}

/// Whether the condition `c` compares the amount of its event with the toughness of the object of that event.
fn compares_toughness(c: &Value) -> bool {
    let test = args(field(args(c), "test"));
    let n = field(test, "value");
    kind(c) == Some("Compare")
        && kind(field(args(c), "left")) == Some("EventAmount")
        && kind(n) == Some("ObjectProperty")
        && field(args(n), "property").str() == Some("Toughness")
        && kind(field(args(n), "object")) == Some("EventSubject")
}

/// Whether the damage `d` can be read hit by hit, a hit being one source's damage to one
/// recipient. One event for each recipient can when `whole`: its effect takes all of that
/// damage away, or elsewhere, so hit by hit is the same (CR 615.1, 614.9), and what follows a
/// prevention is done once by the engine for damage dealt at the same time (CR 615.5, 615.13).
pub(super) fn by_hit(d: &Value, whole: bool) -> bool {
    match per(d) {
        Some(Per::SourceRecipient) => true,
        Some(Per::Recipient) => whole,
        _ => false,
    }
}

/// The test `f` of a source of damage that the text names without "source", "card" or "spell", so a
/// permanent (CR 109.2), as it is or last was: a creature card cycled from a hand is none. Combat damage
/// comes from permanents alone (CR 510.1), and "this" is the one object whatever it is.
fn permanent(f: Filter, kind: DamageKind) -> Filter {
    // Wrong lowering a scenario turns on: a card in any zone is heard.
    let unread = crate::toggle::on("damage-source-any-zone");
    if unread || kind == DamageKind::Combat || matches!(f, Filter::SameObject(_)) {
        return f;
    }
    super::filter::and(Filter::Permanent, f)
}

fn damage(a: &Value) -> Result<DamageEvent, Refusal> {
    let kind = match field(a, "kind").str() {
        Some("Combat") => DamageKind::Combat,
        Some("Noncombat") => DamageKind::Noncombat,
        Some("Any") => DamageKind::Any,
        // CR 120.10: the excess is of all the damage a permanent is dealt at once.
        Some("Excess") => DamageKind::Excess,
        // Wrong lowering (scenario mutant): the excess of combat damage is heard too.
        Some("ExcessNoncombat") if crate::toggle::on("excess-of-combat-too") => DamageKind::Excess,
        Some("ExcessNoncombat") => DamageKind::ExcessNoncombat,
        other => return Err(format!("DamageKind::{}", other.unwrap_or("?"))),
    };
    let per = match per(a) {
        Some(Per::Source) if crate::toggle::on("dmgtrig-source-as-source-recipient") => {
            Per::SourceRecipient
        }
        Some(per) => per,
        // A batch is every occurrence of the event at once ([`event`]).
        None if batched(a) => Per::SourceRecipient,
        None => return Err(shape("damage grouping")),
    };
    let subject = match field(a, "subject").str() {
        Some("Source") => Subject::Source,
        Some("Recipient") => Subject::Recipient,
        _ => return Err(shape("damage subject")),
    };
    let sources = super::filter::only(filter(field(a, "sources"))?);
    let sources = match field(a, "source_kind").str() {
        // CR 113.7, 120.1, 609.7: a source is a permanent, a spell, a card elsewhere or an emblem, and
        // the engine reads whichever dealt the damage; the tests on it say what else it is.
        Some("Any") => sources,
        Some("Permanent") => permanent(sources, kind),
        // CR 112.1, 608.2: a spell deals damage while it resolves.
        Some("Spell") => super::filter::and(Filter::Spell, sources),
        _ => return Err(shape("damage source kind")),
    };
    let recipients = recipients(field(a, "recipients"))?;
    // CR 120.10: only a permanent is dealt excess damage.
    let excess = matches!(kind, DamageKind::Excess | DamageKind::ExcessNoncombat);
    if excess && !matches!(recipients, Recipients::Objects(_)) {
        return Err("DamageKind::Excess".into());
    }
    Ok(DamageEvent {
        sources,
        recipients,
        kind,
        subject,
        per,
    })
}

fn recipients(r: &Value) -> Result<Recipients, Refusal> {
    if r.str() == Some("Any") {
        return Ok(Recipients::Either);
    }
    if let Some(p) = r.get("Players") {
        return player_set(p).map(Recipients::Players);
    }
    if let Some(o) = r.get("Objects") {
        // CR 115.9c: "to that creature", the only target of the spell that deals the damage.
        let of = args(args(o));
        if kind(o) == Some("SameObject")
            && kind(args(o)) == Some("SoleTargetOf")
            && recipient::is_side(of, "Source")
        {
            let sole = ObjRef::EventSpellSoleTarget;
            return Ok(Recipients::Objects(Filter::SameObject(sole)));
        }
        return Ok(Recipients::Objects(filter(o)?));
    }
    if let Some(b) = r.get("ObjectsAndPlayers") {
        let o = filter(field(b, "objects"))?;
        let p = player_set(field(b, "players"))?;
        return if o == Filter::Any && p == PlayerSet::All {
            Ok(Recipients::Either)
        } else {
            Err(shape("damage recipients"))
        };
    }
    // A chosen target or the like names an object of the effect, not of the event.
    Err(shape("damage refers to event"))
}
