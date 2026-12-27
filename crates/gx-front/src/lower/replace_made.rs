//! `gx-front::lower::replace_made`: the one reader of a replacement or prevention
//! effect that a resolving spell or ability makes (CR 611.2, 614.1, 615.1), from the
//! arguments of `Operation::CreateReplacement` to a [`MadeReplacement`].
//!
//! Every part is read by the reader the printed effects use ([`super::replace`]): the
//! recipients, the sources, the change. A part it cannot read answers `None`, so the
//! operation keeps its refusal by name.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::replace::{
    change, damage_change, damage_class, damage_recipients, damage_sources, prevents_all,
    redirect_to,
};
use super::{Refusal, args, filter, kind, shape};
use crate::json::Value;
use gx_ir::continuous::Duration;
use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::shield::{
    DamageClass, MadeChange, MadeEvent, MadeReplacement, MadeTo, RedirectTo, RiderThen,
};
use gx_ir::value::Value as Num;

/// A result id from here up is one no instruction reads.
const UNUSED: u64 = 0x8000_0000;

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The operation `k` of arguments `a`, a `CreateReplacement` no older lane lowers.
pub(super) fn effect(k: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    if k != "CreateReplacement" {
        return None;
    }
    match super::lanes::effect(k, a) {
        Some(Ok(e)) => Some(Ok(e)),
        other => (each_kind(a).is_none())
            .then(|| made(a, field(a, "event")))
            .flatten()
            .map(|x| Ok(effect_of(x)))
            .or(other)
            .or_else(|| read(a)),
    }
}

/// The recipients of arguments `a` that are "each creature and each player" (CR 615.11).
fn each_kind(a: &Value) -> Option<&Value> {
    field(a, "limit").get("DamageToEach")?;
    field(field(a, "event").get("Damage")?, "recipients").get("ObjectsAndPlayers")
}

/// The effects of arguments `a` that are one for each part of what they name, asked before
/// [`effect`]: "to and by it" (CR 615.1a), and "each creature and each player" (CR 615.11).
pub(super) fn effects(a: &Value) -> Option<Vec<Effect>> {
    let event = field(a, "event");
    if let Some(alts) = event.get("Either").and_then(Value::arr) {
        let one = |e: &Value| {
            // Damage both name would meet two effects, which only leaves the same when each
            // prevents all of it (CR 616.1f).
            made(a, e).filter(|x| x.change == MadeChange::Prevent(None) && x.amount.is_none())
        };
        return alts.iter().map(|e| one(e).map(effect_of)).collect();
    }
    let both = each_kind(a)?;
    let x = made(a, event)?;
    let players = match field(both, "players") {
        // A union of one set is that set.
        p if kind(p) == Some("Union") => match args(p).arr() {
            Some([one]) => one,
            _ => return None,
        },
        p => p,
    };
    let players = Recipient::Players(filter::player_set(players).ok()?);
    let objects = each_of(field(both, "objects"))?;
    // Wrong lowering (scenario mutant `PreventEachForgetsPlayers`): the creatures alone are
    // shielded (CR 615.11).
    let to = if crate::toggle::on("prevent-each-forgets-players") {
        vec![objects]
    } else {
        vec![players, objects]
    };
    let of = |to| {
        let mut x = x.clone();
        let MadeEvent::Damage { to: t, .. } = &mut x.event;
        *t = MadeTo::Named(to);
        effect_of(x)
    };
    Some(to.into_iter().map(of).collect())
}

/// `x` as the effect the compiler has: a shield of one amount or a redirect of damage of any
/// kind from any source to what the effect names is a plain row with no definition.
fn effect_of(x: MadeReplacement) -> Effect {
    plain(&x).unwrap_or_else(|| Effect::MakeReplacement(Box::new(x)))
}

fn plain(x: &MadeReplacement) -> Option<Effect> {
    let MadeEvent::Damage {
        kind: DamageClass::Any,
        sources: Filter::Any,
        to,
    } = &x.event
    else {
        return None;
    };
    let you = PlayerSet::One(PlayerRef::You);
    let to = match to {
        MadeTo::Named(to) => to.clone(),
        MadeTo::Described {
            objects: None,
            players: Some(p),
        } if *p == you => Recipient::Players(you),
        MadeTo::Described { .. } => return None,
    };
    let dest = match x.change {
        MadeChange::Prevent(None) => None,
        MadeChange::Redirect(
            to @ (RedirectTo::Source | RedirectTo::Controller | RedirectTo::Target(_)),
        ) => Some(to),
        _ => return None,
    };
    let amount = match (&x.amount, dest) {
        (Some(n), _) => n.clone(),
        // A redirect of all the damage this turn has no amount (CR 614.9).
        (None, Some(_)) => Num::Fixed(i32::from(u16::MAX)),
        (None, None) => return None,
    };
    (!x.once && x.until == Duration::EndOfTurn)
        .then(|| redirected(Effect::PreventNext { to, amount }, dest))
}

/// `shield`, or the shield that deals its damage to `dest` instead (CR 614.9).
pub(super) fn redirected(shield: Effect, dest: Option<RedirectTo>) -> Effect {
    match dest {
        Some(dest) => Effect::RedirectNext {
            shield: Box::new(shield),
            dest,
        },
        None => shield,
    }
}

/// The refusal of a prevention alone whose result another instruction reads: a shield row
/// has no place for it (CR 615.5).
fn read(a: &Value) -> Option<Result<Effect, Refusal>> {
    let [one] = field(field(a, "body"), "instructions").arr()? else {
        return None;
    };
    let live = field(args(one), "result").uint()? < UNUSED;
    (live && prevents_all(change(one)?)).then(|| Err(shape("prevention result")))
}

/// The record of the `CreateReplacement` arguments `a` with `event` as its event, `None`
/// for a part no reader has.
fn made(a: &Value, event: &Value) -> Option<MadeReplacement> {
    let (once, amount) = limit(field(a, "limit"))?;
    let each = field(a, "limit").get("DamageToEach").is_some();
    let mut event = event.get("Damage").and_then(|d| damage(d, each))?;
    let change = body(field(a, "body"), &event)?;
    if let MadeChange::Redirect(RedirectTo::Target(i)) = change {
        // Damage already dealt to where it goes is not replaced, so "other than it" is said.
        let MadeEvent::Damage { to, .. } = &mut event;
        drop_other(to, &Filter::SameObject(ObjRef::Target(i)));
    }
    let made = MadeReplacement {
        change,
        event,
        until: until(field(a, "duration"))?,
        once,
        amount,
    };
    // "The next time" serves one source (CR 615.8), so the effect must name it: several that
    // pass a filter may deal damage at once.
    let MadeEvent::Damage { sources, .. } = &made.event;
    (!made.once || matches!(sources, Filter::SameObject(_))).then_some(made)
}

/// Takes "other than `it`" out of the objects `to` describes.
fn drop_other(to: &mut MadeTo, it: &Filter) {
    if let MadeTo::Described {
        objects: Some(Filter::AllOf(parts)),
        ..
    } = to
    {
        parts.retain(|p| !matches!(p, Filter::Not(x) if **x == *it));
    }
}

fn until(d: &Value) -> Option<Duration> {
    match d.str() {
        Some("EndOfTurn") => Some(Duration::EndOfTurn),
        Some("EndOfCombat") => Some(Duration::EndOfCombat),
        Some(_) => None,
        None => (filter::player_ref(d.get("UntilNextTurn")?).ok()? == PlayerRef::You)
            .then_some(Duration::UntilYourNextTurn),
    }
}

/// Whether the first use ends it, and the damage it is limited to (CR 615.7, 615.8).
fn limit(l: &Value) -> Option<(bool, Option<Num>)> {
    match l.str() {
        Some("UntilExpired") => Some((false, None)),
        Some("NextOccurrence") => Some((true, None)),
        Some(_) => None,
        None => {
            let n = l.get("TotalDamage").or_else(|| l.get("DamageToEach"))?;
            Some((false, Some(total(filter::number(n).ok()?)?)))
        }
    }
}

/// The damage total `n`, from 1 on when it is a constant (CR 615.7).
fn total(n: Num) -> Option<Num> {
    let Num::Fixed(k) = n else { return Some(n) };
    (k > 0 && k < i32::from(u16::MAX)).then(|| {
        // Wrong lowering (scenario mutant `PreventNextClampedToOne`): clamps a
        // multi-point prevention total to 1 (CR 615.7).
        Num::Fixed(if crate::toggle::on("prevent-next-clamped-to-one") {
            1
        } else {
            k
        })
    })
}

/// "Damage [these sources] would deal to [these]" (CR 120.1, 614.1a), to `each` of them
/// for a limit that counts for each.
fn damage(d: &Value, each: bool) -> Option<MadeEvent> {
    if field(d, "grouping").str() != Some("SourceRecipient")
        || field(d, "subject").str() != Some("Recipient")
    {
        return None;
    }
    let to = field(d, "recipients");
    let mut sources = damage_sources(d)?;
    if field(d, "source_kind").str() == Some("Spell") && matches!(sources, Filter::SameObject(_)) {
        // "Damage target spell would deal": the compile reads the target's own filter
        // (CR 400.7b).
        sources = Filter::AllOf(vec![sources, Filter::Zone(Zone::Stack)]);
    }
    Some(MadeEvent::Damage {
        kind: damage_class(d)?,
        sources,
        to: if each {
            each_recipient(to)?
        } else {
            recipients(to)?
        },
    })
}

/// The recipients of a limit that counts for each: a target with its share, or every
/// permanent of a set as the effect is made (CR 601.2d, 615.11).
fn each_recipient(r: &Value) -> Option<MadeTo> {
    if let Some(i) = r.get("Targets") {
        return Some(MadeTo::Named(Recipient::Target(
            u8::try_from(i.int()?).ok()?,
        )));
    }
    // "Each creature and each player" is one effect for each kind ([`effects`]).
    let objects = r.get("Objects");
    let both = || r.get("ObjectsAndPlayers")?.get("objects");
    Some(MadeTo::Named(each_of(objects.or_else(both)?)?))
}

/// Every permanent `f` passes as the effect is made; an object it names is no such set.
fn each_of(f: &Value) -> Option<Recipient> {
    if kind(f) == Some("SameObject") {
        return None;
    }
    // Wrong lowering (scenario mutant `PreventEachDropsFilter`): shields every
    // permanent, not the set the card names (CR 615.11).
    let f = if crate::toggle::on("prevent-each-drops-filter") {
        Filter::Any
    } else {
        filter::filter(f).ok()?
    };
    Some(Recipient::Objects(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: filter::and(Filter::Permanent, f),
    }))
}

/// One object or player the effect names, or whatever passes as the damage would be dealt.
fn recipients(r: &Value) -> Option<MadeTo> {
    if let Some(t) = r.get("Target") {
        return Some(MadeTo::Named(Recipient::Target(
            filter::target_index(t).ok()?,
        )));
    }
    let (objects, players) = damage_recipients(r)?;
    Some(match (objects, players) {
        (Some(Filter::SameObject(o)), None) => MadeTo::Named(Recipient::Objects(ObjSet::One(o))),
        (None, Some(PlayerSet::One(p))) if p != PlayerRef::You => {
            MadeTo::Named(Recipient::Players(PlayerSet::One(p)))
        }
        (objects, players) => MadeTo::Described { objects, players },
    })
}

/// What the body does with the damage, and what follows it (CR 614.1a, 615.5).
fn body(b: &Value, event: &MadeEvent) -> Option<MadeChange> {
    let ins = field(b, "instructions").arr()?;
    let (first, rest) = ins.split_first()?;
    let result = |i: &Value| field(args(i), "result").uint();
    let change = change(first)?;
    if !prevents_all(change) {
        let how = match change.get("RedirectDamage") {
            Some(r) => MadeChange::Redirect(redirect(r)?),
            None => MadeChange::Edit(damage_change(change)?.how()?),
        };
        return (rest.is_empty() && result(first)? >= UNUSED).then_some(how);
    }
    let then = match rest {
        [] => None,
        [last] => Some(follow(
            field(args(last), "operation"),
            result(first)?,
            event,
        )?),
        _ => return None,
    };
    // A result something else reads has no place in the row.
    (result(ins.last()?)? >= UNUSED).then_some(MadeChange::Prevent(then))
}

/// Where all of the damage goes instead (CR 614.9): the words printed redirects have, or
/// one object or player the effect names.
pub(super) fn redirect(r: &Value) -> Option<RedirectTo> {
    if field(r, "amount").str() != Some("All") {
        return None;
    }
    let to = field(r, "recipients");
    if let Some(to) = redirect_to(to).filter(|to| *to != RedirectTo::AttachedHost) {
        return Some(to);
    }
    match kind(to)? {
        "Targets" => u8::try_from(args(to).int()?).ok().map(RedirectTo::Target),
        "Target" => filter::target_index(args(to)).ok().map(RedirectTo::Target),
        "Objects" if kind(args(to)) == Some("One") => {
            Some(match filter::obj_ref(args(args(to))).ok()? {
                ObjRef::Target(i) => RedirectTo::Target(i),
                o => RedirectTo::Object(o),
            })
        }
        "Players" => match filter::player_set(args(to)).ok()? {
            PlayerSet::One(PlayerRef::Target(i)) => Some(RedirectTo::Target(i)),
            _ => None,
        },
        _ => None,
    }
}

/// "You gain that much life", "put that many +1/+1 counters on it": the operation `op`
/// after a prevention of result `prevented` (CR 615.5).
fn follow(op: &Value, prevented: u64, event: &MadeEvent) -> Option<RiderThen> {
    let much = |n: &Value| kind(n) == Some("Performed") && args(n).uint() == Some(prevented);
    let a = args(op);
    match kind(op)? {
        "GainLife" => {
            let you =
                filter::player_set(field(a, "players")).ok()? == PlayerSet::One(PlayerRef::You);
            (you && much(field(a, "amount"))).then_some(RiderThen::GainLife)
        }
        "PutCounters" => {
            let [p] = field(a, "placements").arr()? else {
                return None;
            };
            let on = field(p, "recipients")
                .get("args")
                .filter(|s| kind(s) == Some("One"))?;
            let on = Recipient::Objects(ObjSet::One(filter::obj_ref(args(on)).ok()?));
            // The count is of all the damage dealt to it at one time (CR 615.5), so a shield
            // against some sources or one kind only has no reading here.
            let MadeEvent::Damage {
                kind: DamageClass::Any,
                sources: Filter::Any,
                to,
            } = event
            else {
                return None;
            };
            let [x, y] = field(field(p, "kind"), "PowerToughness").arr()? else {
                return None;
            };
            (*to == MadeTo::Named(on)
                && much(field(p, "amount"))
                && (x.int(), y.int()) == (Some(1), Some(1))
                && matches!(field(p, "selection"), Value::Null))
            .then_some(RiderThen::PutCounters)
        }
        _ => None,
    }
}
