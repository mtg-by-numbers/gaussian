//! `gx-front::lower::lanes::m1p_dmgrepl`: the M1P-8a lane's lowering of the
//! static damage replacements and preventions (CR 614.1a, 615.1a, 616.1).
//! A `Replacement` ability, active on the battlefield, over a `Damage` event
//! (grouping `SourceRecipient`, subject `Recipient`) whose body is one
//! `ModifyEvent`:
//!
//! - `SetAmount` of `Multiply(Constant n, EventAmount)` over recipients
//!   `ObjectsAndPlayers`, lowered to [`Repl::DamageMultiply`]: a source you
//!   control dealing double damage to an opponent or their permanents, or a
//!   creature you control dealing double damage. Kind `Any`; `source_kind`
//!   `Any`, or `Permanent` when the sources name `Creature` (a creature that
//!   is not a permanent deals no damage as a source here).
//! - `PreventDamage` of combat or noncombat damage to `Objects` (kind
//!   `Combat` or `Noncombat`), lowered to [`Repl::PreventDamage`]; and of
//!   all damage to the source itself (kind `Any`), from any source or by
//!   creatures only ("prevent all damage that would be dealt to this by
//!   creatures", a source clause read on the damage source, CR 609.7c).
//! - `PreventDamage` under `Either` of "combat damage to the source" and
//!   "combat damage from the source" ("to and by this"): one shared-lowering
//!   ability holds one rule, so the pair is one [`Repl::PreventDamage`] whose
//!   `sources` and `objects` are both `SameObject(Source)`, which the compile
//!   (`gx-compile::routine::m1p_dmgrepl`) reads as the two rows. Damage dealt
//!   by an object to itself needs no separate reading: both rows prevent it.
//! - `PreventDamage` `UpTo` a constant `n`, any damage to you or (rules
//!   chunk r13) to the object the source is attached to, from any source, a
//!   source of one colour, a source an opponent controls, a creature or an
//!   artifact, lowered to [`Repl::PreventDamageAmount`] (CR 615.10).
//!
//! After the fixed shapes, `lower::replace::damage_any` lowers prevention, "plus
//! N" and a multiple over any source filter and recipients.
//!
//! Every other shape (another kind, a body with more than one instruction,
//! a field the lowering does not read) answers `None` and keeps today's
//! refusal by name.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::replace::{
    DamageChange, add_constant, damage_any, is_half_up, prevents_all, prevents_up_to,
};
use crate::lower::{args, filter, kind, replace_less};
use gx_ir::ability::{Ability, DamageClass, RedirectTo, Repl};
use gx_ir::filter::{CardType, Colour, Filter, ObjRef, PlayerRef, PlayerSet, Relation};

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[
    "ReplacementEvent::Either",
    "DamageKind::Any",
    "DamageKind::Noncombat",
    "DamageRecipients::Any",
    "DamageRecipients::ObjectsAndPlayers",
    "EventChange::SetAmount",
    "DamagePrevention::UpTo",
    "EventChange::RedirectDamage",
    "DamageRedirectAmount::All",
    "DamageRecipients::Players",
];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    exempt: Some(exempt),
    ..Hooks::NONE
};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether object `v` has exactly the members `keys`.
fn keys(v: &Value, keys: &[&str]) -> bool {
    v.obj().is_some_and(|m| {
        m.len() == keys.len() && keys.iter().all(|k| m.iter().any(|(n, _)| n == k))
    })
}

/// The ability under any presentation wrapper (CR 207.2c).
fn presented(mut a: &Value) -> &Value {
    while kind(a) == Some("WithPresentation") {
        a = field(args(a), "ability");
    }
    a
}

/// Whether this lane lowers ability `a` (the shared judge exempts the
/// battlefield activity of exactly these).
fn exempt(a: &Value, k: &str) -> bool {
    k == "ReplacementActive::Battlefield" && matches!(ability(a), Some(Ok(_)))
}

/// One `Replacement` ability of the shapes above, else `None`.
fn ability(a: &Value) -> Answer<Ability> {
    let a = presented(a);
    if kind(a) != Some("Replacement") {
        return None;
    }
    let x = args(a);
    if !keys(x, &["active", "body", "event"]) || field(x, "active").str() != Some("Battlefield") {
        return None;
    }
    let change = only_change(x)?;
    let event = field(x, "event");
    let r = if let Some(d) = event.get("Damage") {
        single(d, change)?
    } else {
        to_and_by(event.get("Either")?, change)?
    };
    Some(Ok(Ability::Replacement(r)))
}

/// The `EventChange` of a body that is exactly one `Effect` `ModifyEvent`.
fn only_change(x: &Value) -> Option<&Value> {
    let [one] = field(field(x, "body"), "instructions").arr()? else {
        return None;
    };
    if kind(one) != Some("Effect") {
        return None;
    }
    let op = field(args(one), "operation");
    (kind(op) == Some("ModifyEvent")).then(|| field(args(op), "change"))
}

/// The members every damage event of these shapes has.
const DAMAGE: &[&str] = &[
    "grouping",
    "kind",
    "recipients",
    "source_kind",
    "sources",
    "subject",
];

/// Whether damage event `d` has the fixed members of every shape here.
fn plain(d: &Value) -> bool {
    keys(d, DAMAGE)
        && field(d, "grouping").str() == Some("SourceRecipient")
        && field(d, "subject").str() == Some("Recipient")
}

/// `EventAmount * n` as `n` (CR 107.1, 614.1a), `n` from 2 on.
fn factor(change: &Value) -> Option<u8> {
    let m = change.get("SetAmount")?;
    if kind(m) != Some("Multiply") {
        return None;
    }
    let [n, e] = args(m).arr()? else { return None };
    if kind(n) != Some("Constant") || kind(e) != Some("EventAmount") {
        return None;
    }
    u8::try_from(args(n).int()?).ok().filter(|n| *n >= 2)
}

/// The sources of damage event `d`: `Permanent` sources must name creature.
fn sources(d: &Value) -> Option<Filter> {
    let f = filter::filter(field(d, "sources")).ok()?;
    match field(d, "source_kind").str()? {
        "Any" => Some(f),
        "Permanent" => match &f {
            Filter::AllOf(p) if p.contains(&Filter::Type(CardType::Creature)) => Some(f),
            _ => None,
        },
        _ => None,
    }
}

/// One damage event with its change: the fixed shapes first, then the general
/// arm for any filter the compile can name (CR 614.1a, 615.1).
fn single(d: &Value, change: &Value) -> Option<Repl> {
    if !plain(d) {
        return None;
    }
    if let Some(r) = change.get("RedirectDamage") {
        return redirect(d, r);
    }
    fixed(d, change).or_else(|| general(d, change))
}

/// The general arm: the change of the body, then any filter ([`damage_any`]).
fn general(d: &Value, change: &Value) -> Option<Repl> {
    let c = if prevents_all(change) {
        DamageChange::PreventAll
    } else if let Some(n) = prevents_up_to(change) {
        if is_half_up(n) {
            DamageChange::HalfUp
        } else if kind(n) == Some("Constant") {
            DamageChange::PreventUpTo(u8::try_from(args(n).int()?).ok().filter(|n| *n >= 1)?)
        } else {
            return None;
        }
    } else if let Some(amount) = change.get("SetAmount").and_then(add_constant) {
        DamageChange::Plus(amount)
    } else if let Some(less) = change.get("SetAmount").and_then(replace_less::damage) {
        less
    } else {
        DamageChange::Times(factor(change)?)
    };
    damage_any(d, c)
}

/// Damage a source would deal to you is dealt to this permanent instead (CR 614.9): any source, any kind, the whole amount.
/// Another recipient or destination has no compile row yet and keeps its
/// refusal.
fn redirect(d: &Value, r: &Value) -> Option<Repl> {
    let to = field(r, "recipients");
    let dest = args(to);
    if !keys(r, &["amount", "recipients"])
        || field(r, "amount").str() != Some("All")
        || kind(to) != Some("Objects")
        || kind(dest) != Some("One")
        || field(d, "source_kind").str() != Some("Any")
        || field(d, "kind").str() != Some("Any")
        || filter::filter(field(d, "sources")).ok()? != Filter::Any
    {
        return None;
    }
    let to = match (kind(args(dest)), kind(args(args(dest)))) {
        (Some("Source"), _) => RedirectTo::Source,
        (Some("AttachedTo"), Some("Source")) => RedirectTo::AttachedHost,
        _ => return None,
    };
    let players = filter::player_set(field(field(d, "recipients"), "Players")).ok()?;
    (players == PlayerSet::One(PlayerRef::You)).then(|| Repl::RedirectDamage {
        sources: Filter::Any,
        objects: Filter::Not(Box::new(Filter::Any)),
        players: Some(players),
        kind: DamageClass::Any,
        to,
    })
}

/// The shapes of the closed lists (each one has a fixed code in the compile).
fn fixed(d: &Value, change: &Value) -> Option<Repl> {
    let recipients = field(d, "recipients");
    if let Some(n) = prevents_up_to(change) {
        return prevent_some(d, recipients, n);
    }
    if prevents_all(change) {
        return prevent_all(d, recipients);
    }
    if let Some(amount) = change.get("SetAmount").and_then(add_constant) {
        return damage_plus(d, recipients, amount);
    }
    let sources = sources(d)?;
    if let Some(n) = factor(change) {
        if field(d, "kind").str() != Some("Any") {
            return None;
        }
        let r = recipients.get("ObjectsAndPlayers")?;
        if !keys(r, &["objects", "players"]) {
            return None;
        }
        return Some(Repl::DamageMultiply {
            sources,
            objects: filter::filter(field(r, "objects")).ok()?,
            players: filter::player_set(field(r, "players")).ok()?,
            factor: n,
        });
    }
    None
}

/// A red instant or sorcery spell you control (or a red planeswalker you
/// control) dealing `amount` more damage to a permanent or player (CR 614.1a,
/// 616.1): only the shapes the
/// compile builds lower.
fn damage_plus(d: &Value, recipients: &Value, amount: u8) -> Option<Repl> {
    if field(d, "kind").str() != Some("Any") {
        return None;
    }
    let r = recipients.get("ObjectsAndPlayers")?;
    if !keys(r, &["objects", "players"]) {
        return None;
    }
    let objects = filter::filter(field(r, "objects")).ok()?;
    let players = filter::player_set(field(r, "players")).ok()?;
    if objects != Filter::Any || players != PlayerSet::All {
        return None;
    }
    let sources = filter::filter(field(d, "sources")).ok()?;
    let red_spell_you = Filter::AllOf(vec![
        Filter::Colour(Colour::R),
        Filter::AnyOf(vec![
            Filter::Type(CardType::Instant),
            Filter::Type(CardType::Sorcery),
        ]),
        Filter::Controller(Relation::You),
    ]);
    let red_pw_you = Filter::AllOf(vec![
        Filter::Type(CardType::Planeswalker),
        Filter::Colour(Colour::R),
        Filter::Controller(Relation::You),
    ]);
    let ok = match field(d, "source_kind").str()? {
        "Spell" => sources == red_spell_you,
        "Permanent" => sources == red_pw_you,
        _ => false,
    };
    ok.then_some(Repl::DamagePlus {
        sources,
        objects,
        players,
        kind: DamageClass::Any,
        amount,
    })
}

/// "Prevent all [combat|noncombat] damage ..." shapes the compile builds
/// (CR 615.1a, 609.7c): dealt by this/host to anything, dealt to you, dealt
/// to this/host, or noncombat damage dealt to other creatures you control.
/// Combat damage from any source to this stays `lower::replace`'s M1 shape.
fn prevent_all(d: &Value, recipients: &Value) -> Option<Repl> {
    let dk = match field(d, "kind").str()? {
        "Any" => DamageClass::Any,
        "Combat" => DamageClass::Combat,
        "Noncombat" => DamageClass::Noncombat,
        _ => return None,
    };
    let me = Filter::SameObject(ObjRef::Source);
    let host = Filter::SameObject(ObjRef::AttachedToSource);
    let creature_you = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    ]);
    if recipients.str() == Some("Any") {
        let src = filter::filter(field(d, "sources")).ok()?;
        let src_kind = field(d, "source_kind").str();
        let ok = (matches!(src_kind, Some("Permanent" | "Any")) && (src == me || src == host))
            || (src_kind == Some("Permanent") && src == creature_you);
        return ok.then_some(Repl::PreventDamage {
            sources: src,
            objects: Filter::Any,
            players: Some(PlayerSet::All),
            kind: dk,
        });
    }
    let sources = prevent_sources(d)?;
    if let Some(p) = recipients.get("Players") {
        let players = filter::player_set(p).ok()?;
        let you = PlayerSet::One(gx_ir::filter::PlayerRef::You);
        return (players == you).then_some(Repl::PreventDamage {
            sources,
            objects: Filter::Not(Box::new(Filter::Any)),
            players: Some(players),
            kind: dk,
        });
    }
    let objects = filter::filter(recipients.get("Objects")?).ok()?;
    let others = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
        Filter::Not(Box::new(me.clone())),
    ]);
    // Leave "prevent all combat damage dealt to this" to `lower::replace`.
    if objects == me && dk == DamageClass::Combat && sources == Filter::Any {
        return None;
    }
    let ok = objects == me
        || objects == host
        || (sources == Filter::Any && objects == creature_you)
        || (dk == DamageClass::Noncombat && sources == Filter::Any && objects == others);
    ok.then_some(Repl::PreventDamage {
        sources,
        objects,
        players: None,
        kind: dk,
    })
}

/// Source clauses for static all-damage prevention (`gx-core::replace::source`):
/// any source, a colour, an opponent's source, a creature or an artifact.
fn prevent_sources(d: &Value) -> Option<Filter> {
    let f = filter::filter(field(d, "sources")).ok()?;
    let ok = match field(d, "source_kind").str()? {
        "Any" => matches!(
            f,
            Filter::Any
                | Filter::Colour(_)
                | Filter::Controller(Relation::Opponent)
                | Filter::Type(CardType::Creature)
                | Filter::Type(CardType::Artifact)
        ),
        "Permanent" => matches!(
            f,
            Filter::Type(CardType::Creature) | Filter::Type(CardType::Artifact)
        ),
        _ => false,
    };
    ok.then_some(f)
}

/// Prevention of `n` of the damage a source would deal to you (CR
/// 615.10): any damage to the ability's controller, or (rules chunk r13) to
/// the object the source is attached to ("equipped creature"), `n` a
/// constant from 1, from any source or from the sources [`amount_sources`]
/// reads. Only the shapes the compile builds lower.
fn prevent_some(d: &Value, recipients: &Value, n: &Value) -> Option<Repl> {
    let sources = amount_sources(d)?;
    let you = PlayerSet::One(gx_ir::filter::PlayerRef::You);
    let host = Filter::SameObject(ObjRef::AttachedToSource);
    let (objects, players) = if let Some(p) = recipients.get("Players") {
        let players = filter::player_set(p).ok()?;
        (players == you).then_some((None, Some(players)))?
    } else {
        let objects = filter::filter(recipients.get("Objects")?).ok()?;
        (objects == host).then_some((Some(objects), None))?
    };
    if field(d, "kind").str() != Some("Any") || kind(n) != Some("Constant") {
        return None;
    }
    let amount = u8::try_from(args(n).int()?).ok().filter(|n| *n >= 1)?;
    Some(Repl::PreventDamageAmount {
        sources,
        objects,
        players,
        kind: DamageClass::Any,
        amount,
    })
}

/// The source clause of a fixed-amount prevention: any source, a source of
/// one colour, a source an opponent controls (kind `Any`), or a creature or
/// an artifact (kind `Permanent`, "if a creature would deal damage").
fn amount_sources(d: &Value) -> Option<Filter> {
    let f = filter::filter(field(d, "sources")).ok()?;
    let ok = match field(d, "source_kind").str()? {
        "Any" => matches!(
            f,
            Filter::Any | Filter::Colour(_) | Filter::Controller(Relation::Opponent)
        ),
        "Permanent" => matches!(
            f,
            Filter::Type(CardType::Creature) | Filter::Type(CardType::Artifact)
        ),
        _ => false,
    };
    ok.then_some(f)
}

/// "Prevent all (combat) damage that would be dealt to and by this" or "by
/// enchanted creature": the object as recipient, then the same object as the
/// source dealing to any recipient (CR 615.1a, 510.2). The object is the
/// source itself or the one it is attached to (CR 303.4); `Either` is two
/// registrations that share the one body, so the two rows of the compile.
fn to_and_by(either: &Value, change: &Value) -> Option<Repl> {
    let [to, by] = either.arr()? else { return None };
    if !prevents_all(change) {
        return None;
    }
    let (to, by) = (to.get("Damage")?, by.get("Damage")?);
    if !plain(to) || !plain(by) || field(to, "kind") != field(by, "kind") {
        return None;
    }
    let kind = match field(to, "kind").str()? {
        "Any" => DamageClass::Any,
        "Combat" => DamageClass::Combat,
        _ => return None,
    };
    let me = filter::filter(field(to, "recipients").get("Objects")?).ok()?;
    if me != Filter::SameObject(ObjRef::Source) && me != Filter::SameObject(ObjRef::AttachedToSource)
    {
        return None;
    }
    let ok = |d: &Value, src: &str, rec: bool| -> Option<()> {
        let s = filter::filter(field(d, "sources")).ok()?;
        let r = field(d, "recipients");
        let r = if rec {
            filter::filter(r.get("Objects")?).ok()?
        } else if r.str() == Some("Any") {
            Filter::Any
        } else {
            return None;
        };
        let want_s = if src == "Any" {
            Filter::Any
        } else {
            me.clone()
        };
        let want_r = if rec { me.clone() } else { Filter::Any };
        (field(d, "source_kind").str() == Some(src) && s == want_s && r == want_r).then_some(())
    };
    ok(to, "Any", true)?;
    ok(by, "Permanent", false)?;
    Some(Repl::PreventDamage {
        sources: me.clone(),
        objects: me,
        players: Some(PlayerSet::All),
        kind,
    })
}
