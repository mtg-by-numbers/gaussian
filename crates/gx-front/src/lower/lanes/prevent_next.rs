//! `gx-front::lower::lanes::prevent_next`: one-shot prevention shields limited
//! to a total amount of damage (`ReplacementLimit::TotalDamage`; CR 615.1,
//! 615.7).
//!
//! A `CreateReplacement` with `duration` `EndOfTurn`, `limit` `TotalDamage` of
//! a positive constant `N` (`1..u16::MAX`), X or a count read as the effect
//! resolves (CR 608.2h), a `Damage` event (`grouping`
//! `SourceRecipient`, `kind` `Any`, `source_kind` `Any`, `sources` `Any`,
//! `subject` `Recipient`), and a body of one `ModifyEvent` `PreventDamage`
//! `All` lowers to [`Effect::PreventNext`] for three recipient shapes:
//!
//! - `DamageRecipients::Target` (`Recipient::Target`);
//! - `DamageRecipients::Objects` of `SameObject` (`Recipient::Objects`);
//! - `DamageRecipients::Players` of `One(You | Target(_))` (`Recipient::Players`).
//!
//! A `DamageToEach` limit of a positive constant over `DamageRecipients::Objects`
//! of a set of permanents (an untargeted "each creature you control") lowers to
//! the same effect with `Recipient::Objects` of a battlefield set: one shield row
//! for each member when the effect resolves (CR 615.11). "Each creature and each
//! player" is the same for the players and for the set ([`multi`]).
//!
//! Lowered across spells, activated abilities and triggered abilities alike: a
//! plain prevention shield row needs no created definition. Every other shape
//! (combat-only, `RedirectDamage`, extra body instructions, another
//! amount or a zero limit) answers `None` and keeps today's refusal.
//! A body instruction whose own `result` another instruction reads (an id
//! below `0x8000_0000`) has no place in the shield row and refuses with
//! `shape:prevention result` (CR 615.5).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{Refusal, args, filter, kind, shape};
use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::shield::RedirectTo;
use gx_ir::value::Value as Num;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[
    "Operation::CreateReplacement",
    "ReplacementLimit::TotalDamage",
    "ReplacementLimit::DamageToEach",
    "DamageRecipients::Objects",
    "Operation::ModifyEvent",
    "ReplacementEvent::Damage",
    "DamageRecipients::Target",
    "EventChange::PreventDamage",
    "EventChange::RedirectDamage",
    "DamageRedirectAmount::All",
    "ReplacementLimit::UntilExpired",
];

/// This lane's hooks: asked before the shared lowering, `None` leaves today's
/// lowering and refusal unchanged.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    ..Hooks::NONE
};

const CREATE_KEYS: &[&str] = &["body", "duration", "event", "limit"];
const DAMAGE_KEYS: &[&str] = &[
    "grouping",
    "kind",
    "recipients",
    "source_kind",
    "sources",
    "subject",
];

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn keys(v: &Value, want: &[&str]) -> bool {
    v.obj().is_some_and(|m| {
        m.len() == want.len() && want.iter().all(|k| m.iter().any(|(n, _)| n == k))
    })
}

/// One `Operation` by its kind: a plain `TotalDamage` prevention shield, else
/// `None`.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k != "CreateReplacement"
        || !keys(a, CREATE_KEYS)
        || field(a, "duration").str() != Some("EndOfTurn")
    {
        return None;
    }
    let dest = redirect_dest(field(a, "body"));
    // A redirect of all the damage this turn has no amount (CR 614.9).
    let amount = match field(a, "limit").str() {
        Some("UntilExpired") if dest.is_some() => Num::Fixed(i32::from(u16::MAX)),
        _ => match limit_amount(field(a, "limit"))? {
            Ok(n) => n,
            Err(e) => return Some(Err(e)),
        },
    };
    let each = keys(field(a, "limit"), &["DamageToEach"]);
    let event = field(a, "event");
    if !keys(event, &["Damage"]) {
        return None;
    }
    let damage = event.get("Damage")?;
    if !plain_damage(damage) || (dest.is_none() && !prevents_all_only(field(a, "body"))) {
        return None;
    }
    // CR 615.5: an instruction that reads what the shield prevented has no
    // register in the shield row; a result id under `0x8000_0000` is one read.
    if live_result(field(a, "body")) {
        return Some(Err(shape("prevention result")));
    }
    let to = if each {
        each_recipient(field(damage, "recipients").get("Objects")?)?
    } else {
        recipient(field(damage, "recipients"))?
    };
    Some(to.map(|to| redirected(Effect::PreventNext { to, amount }, dest)))
}

/// `shield`, or the shield that deals its damage to `dest` instead (CR 614.9).
pub(crate) fn redirected(shield: Effect, dest: Option<RedirectTo>) -> Effect {
    match dest {
        Some(dest) => Effect::RedirectNext {
            shield: Box::new(shield),
            dest,
        },
        None => shield,
    }
}

/// Where a replacement body that is exactly one redirect of the whole amount
/// sends the damage: this permanent, the effect's controller, or a single
/// target (CR 614.9).
pub(crate) fn redirect_dest(body: &Value) -> Option<RedirectTo> {
    let [one] = field(body, "instructions").arr()? else {
        return None;
    };
    let op = field(args(one), "operation");
    let r = field(args(op), "change").get("RedirectDamage")?;
    let to = field(r, "recipients");
    if !keys(r, &["amount", "recipients"])
        || field(r, "amount").str() != Some("All")
        || kind(one) != Some("Effect")
        || kind(op) != Some("ModifyEvent")
    {
        return None;
    }
    match kind(to) {
        Some("Targets") => args(to)
            .int()
            .and_then(|s| u8::try_from(s).ok())
            .map(RedirectTo::Target),
        Some("Target") => filter::target_index(args(to)).ok().map(RedirectTo::Target),
        Some("Objects") if kind(args(to)) == Some("One") => match kind(args(args(to))) {
            Some("Source") => Some(RedirectTo::Source),
            Some("Target") => filter::target_index(args(args(args(to))))
                .ok()
                .map(RedirectTo::Target),
            _ => None,
        },
        Some("Players") if kind(args(to)) == Some("One") => match kind(args(args(to))) {
            Some("AbilityController") => Some(RedirectTo::Controller),
            Some("Target") => filter::target_index(args(args(args(to))))
                .ok()
                .map(RedirectTo::Target),
            _ => None,
        },
        _ => None,
    }
}

/// The recipients of a `DamageToEach` shield: every permanent of an untargeted
/// set, read when the effect resolves (CR 615.11). A single named object or a
/// target is not such a set.
fn each_recipient(o: &Value) -> Option<Result<Recipient, Refusal>> {
    if kind(o) == Some("SameObject") {
        return None;
    }
    let set = filter::filter(o).map(|f| {
        // Wrong lowering (scenario mutant `PreventEachDropsFilter`): shields every
        // permanent, not the set the card names (CR 615.11).
        let f = if crate::toggle::on("prevent-each-drops-filter") {
            Filter::Any
        } else {
            f
        };
        Recipient::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: filter::and(Filter::Permanent, f),
        })
    });
    Some(set)
}

/// "Prevent the next `N` damage that would be dealt to each creature and each
/// player this turn" (CR 615.11): a `DamageToEach` prevention over
/// `ObjectsAndPlayers`, one shield for each player and each object of the set as
/// the effect resolves. `None` for any other operation.
pub(crate) fn multi(a: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    let limit = field(a, "limit");
    let damage = field(a, "event").get("Damage")?;
    let both = field(damage, "recipients").get("ObjectsAndPlayers")?;
    if !keys(a, CREATE_KEYS)
        || field(a, "duration").str() != Some("EndOfTurn")
        || !keys(limit, &["DamageToEach"])
        || !plain_damage(damage)
        || !prevents_all_only(field(a, "body"))
        || live_result(field(a, "body"))
    {
        return None;
    }
    let amount = limit_amount(limit)?;
    let objects = each_recipient(field(both, "objects"))?;
    let seats = filter::player_set(match field(both, "players") {
        // A union of one set is that set.
        p if kind(p) == Some("Union") => match args(p).arr() {
            Some([one]) => one,
            _ => return None,
        },
        p => p,
    });
    Some(amount.and_then(|amount| {
        let players = Effect::PreventNext {
            to: Recipient::Players(seats?),
            amount: amount.clone(),
        };
        let objects = Effect::PreventNext {
            to: objects?,
            amount,
        };
        // Wrong lowering (scenario mutant `PreventEachForgetsPlayers`): the
        // creatures alone are shielded (CR 615.11).
        if crate::toggle::on("prevent-each-forgets-players") {
            return Ok(vec![objects]);
        }
        Ok(vec![players, objects])
    }))
}

/// The damage total of `ReplacementLimit::TotalDamage` or `DamageToEach` (CR
/// 615.7, 615.11): a positive constant, or X or a count, which is read as the
/// effect resolves (CR 608.2h). `None` for any other limit or expression.
fn limit_amount(limit: &Value) -> Option<Result<Num, Refusal>> {
    let expr = limit.get("TotalDamage").or_else(|| limit.get("DamageToEach"))?;
    if !keys(limit, &["TotalDamage"]) && !keys(limit, &["DamageToEach"]) {
        return None;
    }
    if matches!(
        kind(expr),
        Some("AnnouncedX" | "CountObjects" | "CountDistinct")
    ) {
        return Some(filter::number(expr));
    }
    if kind(expr) != Some("Constant") {
        return None;
    }
    let n = args(expr).int().and_then(|v| i32::try_from(v).ok())?;
    if n <= 0 || n >= i32::from(u16::MAX) {
        return None;
    }
    // Wrong lowering (scenario mutant `PreventNextClampedToOne`): clamps a
    // multi-point prevention total to 1 (CR 615.7).
    let n = if crate::toggle::on("prevent-next-clamped-to-one") {
        1
    } else {
        n
    };
    Some(Ok(Num::Fixed(n)))
}

/// Whether `d` is an unrestricted `Damage` event (`Any` kind, `Any` source,
/// `SourceRecipient` grouping, `Recipient` subject).
fn plain_damage(d: &Value) -> bool {
    keys(d, DAMAGE_KEYS)
        && field(d, "grouping").str() == Some("SourceRecipient")
        && field(d, "kind").str() == Some("Any")
        && field(d, "source_kind").str() == Some("Any")
        && kind(field(d, "sources")) == Some("Any")
        && field(d, "subject").str() == Some("Recipient")
}

/// Whether the body's one instruction has a result some instruction reads.
fn live_result(body: &Value) -> bool {
    let Some([one]) = field(body, "instructions").arr() else {
        return false;
    };
    field(args(one), "result").uint().is_some_and(|r| r < 0x8000_0000)
}

/// Whether the replacement's body is exactly one `ModifyEvent` `PreventDamage`
/// `All` instruction (CR 615.1).
fn prevents_all_only(body: &Value) -> bool {
    let Some([one]) = field(body, "instructions").arr() else {
        return false;
    };
    if kind(one) != Some("Effect") {
        return false;
    }
    let op = field(args(one), "operation");
    kind(op) == Some("ModifyEvent")
        && crate::lower::replace::prevents_all(field(args(op), "change"))
}

/// The damage recipient of a plain prevention shield: `Target`, `Objects`
/// `SameObject`, or `Players` `One(You | Target(_))`; `None` for any other
/// recipient shape.
fn recipient(r: &Value) -> Option<Result<Recipient, Refusal>> {
    if let Some(t) = r.get("Target") {
        return Some(filter::target_index(t).map(Recipient::Target));
    }
    if let Some(o) = r.get("Objects") {
        return (kind(o) == Some("SameObject"))
            .then(|| filter::obj_ref(args(o)).map(|x| Recipient::Objects(ObjSet::One(x))));
    }
    if let Some(p) = r.get("Players") {
        let ps = filter::player_set(p).ok()?;
        return matches!(ps, PlayerSet::One(PlayerRef::You | PlayerRef::Target(_)))
            .then_some(Ok(Recipient::Players(ps)));
    }
    None
}
