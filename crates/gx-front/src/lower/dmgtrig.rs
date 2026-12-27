//! `gx-front::lower::dmgtrig`: the dmgtrig lowering family: damage as a trigger event (CR 603.2, 120.1, 510.2).
//!
//! "Whenever this deals combat damage to a player" and its relatives lower to
//! [`DamageEvent`]. Lowered: damage from permanents (or from any source with no
//! test on it), combat damage or damage of any kind, to players, to objects or to
//! either, one occurrence for each source and recipient, one for each
//! recipient (CR 510.2: several sources at once), or one for each source
//! (CR 603.2c, 510.2: several recipients at once). In such a trigger's body,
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
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use core::cell::Cell;
use gx_ir::ability::TriggerEvent;
use gx_ir::arith::Expr;
use gx_ir::dmgtrig::{DamageEvent, Per, Recipients, Subject};
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::value::Value as Num;

mod recipient;
pub use recipient::lowered as recipient_lowered;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "EventSpec::Damage",
    "DamageGrouping::SourceRecipient",
    "DamageGrouping::Recipient",
    "DamageGrouping::Source",
    "DamageRecipients::Players",
    "DamageRecipients::Objects",
    "DamageRecipients::ObjectsAndPlayers",
    "DamageRecipients::Any",
    "DamageSourceKind::Permanent",
    "DamageSourceKind::Any",
    "DamageSourceKind::Spell",
    "DamageKind::Combat",
    "DamageKind::Any",
    "DamageSubject::Source",
    "DamageSubject::Recipient",
    "Expr::EventAmount",
    "ObjectSet::Damage",
    "ObjectRef::Damage",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "dmgtrig/10";

/// [`IN_BODY`]: not a damage trigger's body.
const NONE: u8 = 0;
/// [`IN_BODY`]: a damage trigger's body.
const DAMAGE: u8 = 1;
/// [`IN_BODY`]: the body of damage grouped by recipient about the source, whose
/// "those creatures" is the batch's sources that hit the recipient ([`members`]).
const MEMBERS: u8 = 2;
/// [`IN_BODY`]: the body of a trigger on life gained or lost, whose "that
/// much" is the event's points, or on counters put or removed in one batch.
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
        (false, false) => DAMAGE,
    }
}

/// Runs `f`, the lowering of the body of a trigger on `event`, with
/// `EventAmount` lowered when `event` is damage ([`amount`]).
pub fn body<T>(event: &TriggerEvent, f: impl FnOnce() -> T) -> T {
    let on = match event {
        TriggerEvent::Damage(d) if d.subject == Subject::Source => about_source(d),
        TriggerEvent::Damage(_) => DAMAGE,
        // CR 119.3: the engine keeps the points of a gain or loss on the trigger.
        TriggerEvent::GainsLife(_) | TriggerEvent::LosesLife(_) => AMOUNT,
        // CR 603.2c, 122.6: the counters one event puts on, or takes from, one object.
        TriggerEvent::CountersPut { .. } | TriggerEvent::CountersRemoved { each: false, .. } => {
            AMOUNT
        }
        TriggerEvent::Batch(x)
            if matches!(
                **x,
                TriggerEvent::ZoneChange { .. } | TriggerEvent::Discarded { .. }
            ) =>
        {
            MOVED
        }
        TriggerEvent::OnceEachTurn(x) => return body(x, f),
        _ => NONE,
    };
    let _guard = InBodyGuard(IN_BODY.with(|c| c.replace(on)));
    f()
}

/// Runs `f`, the lowering of the condition of the trigger event `ev`, with
/// `EventAmount` lowered when `ev` is damage: "is dealt 3 or more damage" (CR 603.2, 120.3).
pub(super) fn event_condition<T>(ev: &Value, f: impl FnOnce() -> T) -> T {
    let on = if ev.get("Damage").is_some() {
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
    (on != NONE).then(|| Num::Expr(Box::new(Expr::EventAmount)))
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
    Some(damage(a).map(sides))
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

/// A damage event `ev` whose recipients are "a player who <condition>"
/// (`Players(Matching)`, CR 603.2, 510.2): the same event to any player, as
/// JSON, and the leading effect that tests that player at the event and never
/// again (it is no intervening "if", CR 603.4). The player the loop names by its
/// binding is the event's player; or `None` for any other event.
pub fn matching(ev: &Value) -> Option<Result<(Value, Effect), Refusal>> {
    let d = ev.get("Damage")?;
    let m = d.get("recipients")?.get("Players")?;
    if kind(m) != Some("Matching") {
        return None;
    }
    Some(matching_of(d, args(m)))
}

fn matching_of(d: &Value, m: &Value) -> Result<(Value, Effect), Refusal> {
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
    let Value::Obj(members) = d else {
        return Err(shape("damage recipients"));
    };
    let any = Value::Obj(vec![("kind".into(), Value::Str("All".into()))]);
    let members = members
        .iter()
        .map(|(k, v)| match k.as_str() {
            "recipients" => (k.clone(), Value::Obj(vec![("Players".into(), any.clone())])),
            _ => (k.clone(), v.clone()),
        })
        .collect();
    let ev = Value::Obj(vec![("Damage".into(), Value::Obj(members))]);
    Ok((ev, Effect::Intervening(Cond::OnEvent(Box::new(cond)))))
}

/// `v` with the loop player numbered `n` read as the event's player.
fn rebound(v: &Value, n: i64) -> Value {
    match v {
        Value::Obj(_)
            if kind(v) == Some("Bound") && v.get("args").and_then(Value::int) == Some(n) =>
        {
            Value::Obj(vec![("kind".into(), Value::Str("EventSubject".into()))])
        }
        Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), rebound(x, n))).collect()),
        Value::Arr(a) => Value::Arr(a.iter().map(|x| rebound(x, n)).collect()),
        _ => v.clone(),
    }
}

/// What one event of the damage `d` is when several sources deal damage, or several
/// recipients are dealt it, at the same time (CR 510.2, 603.2c). The one reader of `grouping`.
fn per(d: &Value) -> Option<Per> {
    match field(d, "grouping").str()? {
        "SourceRecipient" => Some(Per::SourceRecipient),
        "Recipient" => Some(Per::Recipient),
        "Source" => Some(Per::Source),
        _ => None,
    }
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

fn damage(a: &Value) -> Result<DamageEvent, Refusal> {
    let combat_only = match field(a, "kind").str() {
        Some("Combat") => true,
        Some("Any") => false,
        _ => return Err(shape("damage kind")),
    };
    let per = match per(a).ok_or_else(|| shape("damage grouping"))? {
        Per::Source if crate::toggle::on("dmgtrig-source-as-source-recipient") => {
            Per::SourceRecipient
        }
        per => per,
    };
    let subject = match field(a, "subject").str() {
        Some("Source") => Subject::Source,
        Some("Recipient") => Subject::Recipient,
        _ => return Err(shape("damage subject")),
    };
    let sources = filter(field(a, "sources"))?;
    let sources = match field(a, "source_kind").str() {
        // CR 113.7, 120.1, 609.7: a source is a permanent, a spell, a card elsewhere or an emblem, and
        // the engine reads whichever dealt the damage; the tests on it say what else it is.
        Some("Permanent" | "Any") => sources,
        // CR 112.1, 608.2: a spell deals damage while it resolves.
        Some("Spell") => super::filter::and(Filter::Spell, sources),
        _ => return Err(shape("damage source kind")),
    };
    Ok(DamageEvent {
        sources,
        recipients: recipients(field(a, "recipients"))?,
        combat_only,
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

/// The member `k` of `v`, or null.
fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}
