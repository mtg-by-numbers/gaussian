//! `gx-front::lower::cycling`: the cycling lowering family: abilities that work from a zone other than the battlefield, such as cycling (CR 702.29).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `Ability::Scoped` of the hand wrapping an `Activated` ability | `Ability::Scoped` (`Scoped { zone: Hand, .. }`) | 113.6b |
//! | `Ability::Scoped` of the graveyard, or of exile, wrapping an `Activated` ability | `Scoped { zone: Graveyard, .. }`, `Exile` | 113.6b, 602.2 |
//! | `Ability::Scoped` of the graveyard wrapping a `Static` over objects (a condition on the graveyard and on what its controller has) | `Scoped { zone: Graveyard, .. }` around that `Ability::Static`, its condition on the static | 113.6b, 604.2, 611.3a |
//! | `Ability::Scoped` of the graveyard wrapping a `Triggered` ability (one that returns its own card from the graveyard) | `Scoped { zone: Graveyard, .. }` around that `Ability::Triggered`, listed while the card is in its owner's graveyard | 113.6b |
//! | an `Activated` ability whose condition is its own source in its controller's graveyard ([`yard_only`]) | `Scoped { zone: Graveyard, .. }` around it, with no condition | 113.6b, 602.5b |
//! | `ActivationOrigin::Cycling` (a search included: typecycling) | `Scoped.cycling` | 702.29a, 702.29e |
//! | `DiscardKind::Cycling` | a kind this family owns; the event itself is the discard family's | 702.29c |
//! | `Ability::Scoped` of every zone wrapping a `Triggered` ability on its own card's discard ("when you cycle this card") | that `Ability::Triggered` (`super::discard::own_scope`) | 702.29c |
//! | `Ability::Scoped` of the stack wrapping a `Triggered` ability on its own source's cast ("when you cast this spell") | that `Ability::Triggered`, listed while the spell is on the stack | 113.6k |
//!
//! The wrapped ability lowers through `super::ability::ability` as any
//! activated one. Refused by name:
//!
//! | Refusal | Stops |
//! |---|---|
//! | `shape:scoped <zone>` | a zone where that kind of ability is not read, one name per zone (`library`, `command`); several zones: `shape:scoped zones` |
//! | `shape:scoped graveyard <kind>` | a graveyard ability that is not activated, triggered or a static over a set of objects (an unread static shape: `shape:scoped graveyard static`) |
//! | `shape:scoped condition` | a scope with a condition |
//! | `shape:scoped <kind>` | a wrapped ability that is not an activated one (`triggered`, `static`, ...) |
//! | `shape:scoped static` | a static of the command zone or the battlefield that is not a cost change |
//! | `shape:scoped mana` | a mana ability (CR 605.1a) |
//! | `shape:scoped tap` | a `{T}` cost (a card in a hand has no tapped state) |
//! | `shape:scoped cycling search` | a typecycling origin whose search filter no choice of the ability's search body carries |
//! | `ActivationOrigin::<kind>` | an origin other than ordinary or cycling |
//!
//! Typecycling's search body lowers through `super::library` once it takes
//! the search; until then the card refuses by that op's name.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, args, field, kind, null, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::cost::CostPart;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjRef};
use gx_ir::scoped::{ScopeZone, Scoped};

/// The ability a `Scoped` ability's arguments `x` lower to (`super::ability::ability`'s `Scoped` arm): always an answer, so each refusal names its shape.
pub fn ability(x: &Value) -> Option<Result<Ability, Refusal>> {
    Some(scoped(x))
}

/// The zone of the scope: a hand, its owner's graveyard, the command zone, or
/// exile for a trigger (CR 113.6b).
fn zone(x: &Value) -> Result<ScopeZone, Refusal> {
    match field(x, "zones").arr().unwrap_or(&[]) {
        [z] => match z.str() {
            Some("Hand") => Ok(ScopeZone::Hand),
            Some("Graveyard") => Ok(ScopeZone::Graveyard),
            // CR 113.6b, 903.6: a trigger or an activated ability of the command zone alone.
            Some("Command")
                if matches!(kind(field(x, "ability")), Some("Triggered" | "Activated")) =>
            {
                Ok(ScopeZone::Command)
            }
            // CR 113.6b, 702.62: a trigger or an activated ability that works while its card is exiled.
            Some("Exile")
                if matches!(kind(field(x, "ability")), Some("Triggered" | "Activated")) =>
            {
                Ok(ScopeZone::Exile)
            }
            Some(other) => Err(shape(&format!("scoped {}", other.to_ascii_lowercase()))),
            None => Err(shape("scoped zone")),
        },
        // CR 113.6b, 903.6: the command zone and the battlefield, in either order.
        [a, b]
            if both_zones(a, b)
                && matches!(kind(field(x, "ability")), Some("Triggered" | "Static")) =>
        {
            Ok(ScopeZone::CommandOrBattlefield)
        }
        _ => Err(shape("scoped zones")),
    }
}

/// Whether `a` and `b` name the command zone and the battlefield.
fn both_zones(a: &Value, b: &Value) -> bool {
    matches!(
        (a.str(), b.str()),
        (Some("Command"), Some("Battlefield")) | (Some("Battlefield"), Some("Command"))
    )
}

/// Whether the scope's zone is the stack alone (CR 113.6e).
fn stack_scope(x: &Value) -> bool {
    matches!(field(x, "zones").arr().unwrap_or(&[]), [z] if z.str() == Some("Stack"))
}

/// Whether `c` is a `Prohibit` of `action` (CR 101.2).
fn prohibits(c: &Value, action: &str) -> bool {
    if kind(c) != Some("Rule") {
        return false;
    }
    matches!(args(c).obj(), Some([(k, v)]) if k == "Prohibit" && v.str() == Some(action))
}

/// Whether `v` is the ability's own source as a spell on the stack:
/// `Objects(Zone { kind: Spell, scope: Shared(Stack), filter:
/// SameObject(Source) })`.
fn self_spell_on_stack(v: &Value) -> bool {
    let Some([(k, z)]) = v.obj() else {
        return false;
    };
    if k != "Objects" || kind(z) != Some("Zone") {
        return false;
    }
    let a = args(z);
    if kind(a) != Some("Spell")
        || a.get("scope")
            .and_then(|s| s.get("Shared"))
            .and_then(Value::str)
            != Some("Stack")
    {
        return false;
    }
    // `SameObject` of the source, written `"Source"` or `{"kind":"Source"}`.
    let f = field(a, "filter");
    let src = args(f);
    kind(f) == Some("SameObject") && (src.str() == Some("Source") || kind(src) == Some("Source"))
}

/// "When you cast this spell, ..." (CR 113.6c, 603.2): a `Scoped` triggered
/// ability of the stack whose event is its own source's cast. It lowers as a
/// plain triggered ability: the engine lists a spell's own cast row while it
/// is on the stack, and the event names the source, so the row can never
/// trigger from another zone. A wrapper with a condition or a key this
/// family does not read is not this shape (`None`).
fn own_cast(x: &Value) -> Option<Result<Ability, Refusal>> {
    let keys = x.obj()?;
    if !null(x.get("condition"))
        || keys
            .iter()
            .any(|(k, _)| !matches!(k.as_str(), "zones" | "condition" | "ability"))
    {
        return None;
    }
    let inner = field(x, "ability");
    if kind(inner) != Some("Triggered") {
        return None;
    }
    // "While you control a creature" is a condition on the event (CR 603.2), read with it.
    let event = field(args(inner), "event");
    let event = event.get("Filtered").map_or(event, |f| field(f, "event"));
    let spell = event.get("Spell")?;
    // "This spell", alone or with where it was cast from ("from anywhere other than exile").
    let spells = field(spell, "spells");
    let own = match kind(spells) {
        Some("AllOf") => (args(spells).arr()?.iter()).find(|f| kind(f) == Some("SameObject"))?,
        _ => spells,
    };
    if field(spell, "event").str() != Some("Cast") || kind(own) != Some("SameObject") {
        return None;
    }
    let src = args(own);
    if src.str() != Some("Source") && kind(src) != Some("Source") {
        return None;
    }
    Some(super::ability::ability(inner).map(asked_again))
}

/// The toggle `cast-while-asked-again` (a wrong compile, CR 603.2): the condition of the cast is an
/// intervening "if", tested on resolution too.
fn asked_again(mut a: Ability) -> Ability {
    if crate::toggle::on("cast-while-asked-again")
        && let Ability::Triggered { body, .. } = &mut a
        && let Some(Effect::Intervening(c)) = body.effects.first_mut()
        && let gx_ir::flow::Cond::OnEvent(k) = c
    {
        *c = (**k).clone();
    }
    a
}

/// A spell that taxes the spells that target it (CR 113.6b, 601.2f): a `Scoped` static of the stack whose one
/// change is a higher cost of spells that target its source. `None` for any other static, whose refusal is
/// [`cant_be_countered`]'s.
fn taxes_its_targeting(x: &Value) -> Option<Result<Ability, Refusal>> {
    let inner = field(x, "ability");
    if !null(x.get("condition")) || kind(inner) != Some("Static") {
        return None;
    }
    let this = Filter::SameObject(ObjRef::Source);
    let a = super::ability::ability(inner).ok()?;
    let own = matches!(&a, Ability::CostMod(m) if m.increase
        && m.cond.is_none()
        && matches!(&m.spells, Filter::HasTargetMatching(t) if **t == this));
    own.then(|| {
        Ok(Ability::Scoped(Box::new(Scoped {
            zone: ScopeZone::Stack,
            cycling: false,
            reinforce: false,
            ability: a,
        })))
    })
}

/// "This spell can't be countered" (CR 101.2): a `Scoped` static of the stack
/// that prohibits a counter of its own source spell, always or while a condition holds (CR 611.3a); or, with no
/// condition, one that prohibits a copy of it (CR 707.10). Any
/// other static or scope shape refuses `shape:cant be countered`.
fn cant_be_countered(x: &Value) -> Result<Ability, Refusal> {
    let refuse = || shape("cant be countered");
    let inner = field(x, "ability");
    if kind(inner) != Some("Static") {
        return Err(refuse());
    }
    let a = args(inner);
    if kind(a) != Some("Ordinary") || !self_spell_on_stack(field(a, "affected")) {
        return Err(refuse());
    }
    match field(a, "changes").arr().unwrap_or(&[]) {
        [one] if prohibits(one, "Copy") && null(x.get("condition")) => Ok(Ability::CantBeCopied),
        [one] if prohibits(one, "Counter") => Ok(match x.get("condition") {
            // Scoped wrong lowering (CR 611.3a): it never can be.
            Some(c)
                if !null(Some(c)) && !crate::toggle::on("uncounterable-whatever-the-condition") =>
            {
                Ability::CantBeCountered(Some(Box::new(super::flow::condition(c)?)))
            }
            _ => Ability::CantBeCountered(None),
        }),
        _ => Err(refuse()),
    }
}

/// `a` (an `Activated` ability) with its origin set to `Ordinary`, so the
/// shared lowering takes it; cycling's meaning is kept in `Scoped.cycling`.
fn ordinary(a: &Value) -> Value {
    let Some(members) = a.obj() else {
        return a.clone();
    };
    Value::Obj(
        members
            .iter()
            .map(|(k, v)| match (k.as_str(), v.obj()) {
                ("args", Some(inner)) => (
                    k.clone(),
                    Value::Obj(
                        inner
                            .iter()
                            .map(|(n, w)| match n.as_str() {
                                "origin" => (n.clone(), Value::Str("Ordinary".into())),
                                _ => (n.clone(), w.clone()),
                            })
                            .collect(),
                    ),
                ),
                _ => (k.clone(), v.clone()),
            })
            .collect(),
    )
}

/// CR 702.178a-b, 113.6b: lowers a graveyard-scoped "Max speed — ..." ability.
fn yard_max_speed(inner: &Value) -> Result<Ability, Refusal> {
    let lowered = super::statics::conditional(args(inner))?;
    match &lowered {
        Ability::Activated { cost, body, .. } => {
            if body.effects.iter().any(|e| matches!(e, Effect::AddMana(_))) {
                return Err(shape("scoped mana"));
            }
            if cost.parts.contains(&CostPart::Tap) {
                return Err(shape("scoped tap"));
            }
        }
        Ability::Static(s) if !matches!(s.scope, gx_ir::statics::Scope::Objects(_)) => {
            return Err(shape("scoped graveyard static"));
        }
        Ability::Static(_) | Ability::Triggered { .. } => {}
        _ => return Err(shape("scoped graveyard conditional")),
    }
    Ok(Ability::Scoped(Box::new(Scoped {
        zone: ScopeZone::Graveyard,
        cycling: false,
        reinforce: false,
        ability: lowered,
    })))
}

/// The lowering of a scoped static, `None` for any other scope: a graveyard's
/// (CR 113.6b, 604.2), or a cost reduction that works in the command zone or on
/// the battlefield (CR 113.6b, 903.6), where any other static is refused by name.
fn static_scope(x: &Value, zone: ScopeZone, inner: &Value) -> Option<Result<Ability, Refusal>> {
    if kind(inner) != Some("Static") {
        return None;
    }
    match zone {
        ScopeZone::Graveyard => Some(super::statics::yard::scoped(x, inner)),
        ScopeZone::CommandOrBattlefield if !null(x.get("condition")) => {
            Some(Err(shape("scoped condition")))
        }
        ScopeZone::CommandOrBattlefield => Some(both_zones_cost(zone, inner)),
        _ => None,
    }
}

/// CR 113.6b, 614.1c: a replacement of the graveyard scope that grants something to
/// entering objects is the card's entry grant.
fn yard_entry(zone: ScopeZone, inner: &Value) -> Option<Result<Ability, Refusal>> {
    if zone != ScopeZone::Graveyard || kind(inner) != Some("Replacement") {
        return None;
    }
    let Some(Ok(Ability::Enter(e))) = super::enter::ability(args(inner)) else {
        return None;
    };
    if e.grants.is_empty() {
        return None;
    }
    Some(Ok(Ability::Scoped(Box::new(Scoped {
        zone,
        cycling: false,
        reinforce: false,
        ability: Ability::Enter(e),
    }))))
}

fn both_zones_cost(zone: ScopeZone, inner: &Value) -> Result<Ability, Refusal> {
    match super::ability::ability(inner)? {
        a @ Ability::CostMod(_) => Ok(Ability::Scoped(Box::new(Scoped {
            zone,
            cycling: false,
            reinforce: false,
            ability: a,
        }))),
        _ => Err(shape("scoped static")),
    }
}

fn scoped(x: &Value) -> Result<Ability, Refusal> {
    // "This spell can't be countered" is a static of the card on the stack
    // (CR 101.2, 113.6e): a face fact, not a scoped activated ability.
    if stack_scope(x) {
        return own_cast(x)
            .or_else(|| taxes_its_targeting(x))
            .unwrap_or_else(|| cant_be_countered(x));
    }
    // CR 702.29c: "when you cycle this card" works wherever the cycled card
    // is put, which the release writes as a scope of every zone.
    if let Some(r) = super::discard::own_scope(x) {
        return r;
    }
    let zone = zone(x)?;
    let inner = field(x, "ability");
    // CR 113.6b, 604.2: a static that works from its owner's graveyard; its
    // scope's condition is the static's own (`statics::yard`).
    if let Some(r) = static_scope(x, zone, inner) {
        return r;
    }
    if !null(x.get("condition")) {
        return Err(shape("scoped condition"));
    }
    // CR 113.6b: a triggered ability that says it works from its
    // owner's graveyard keeps the scope; the compiler lists it there alone.
    // The same for a trigger that works in the command zone or on the
    // battlefield (CR 113.6b, 903.6; `zone` refuses any other ability there):
    // its "if", the source in one of the two, stays the body's leading
    // intervening test. The trigger index lists the source from those zones
    // alone, so the row tests nothing and the routine tests it again on
    // resolution (CR 603.4); a source that left is another object and fails
    // it (CR 400.7).
    if zone != ScopeZone::Hand && kind(inner) == Some("Triggered") {
        return Ok(Ability::Scoped(Box::new(Scoped {
            zone,
            cycling: false,
            reinforce: false,
            ability: super::ability::ability(inner)?,
        })));
    }
    // CR 702.178a-b, 113.6b: a graveyard-scoped "Max speed — ..." ability.
    if zone == ScopeZone::Graveyard && super::statics::is_max_speed_conditional(inner) {
        return yard_max_speed(inner);
    }
    // CR 113.6b, 614.1c: a replacement that works from its owner's graveyard
    // and changes how other objects enter is an entry grant of the card.
    if let Some(r) = yard_entry(zone, inner) {
        return r;
    }
    if kind(inner) != Some("Activated") {
        let yard = if zone == ScopeZone::Graveyard {
            "graveyard "
        } else {
            ""
        };
        return Err(shape(&format!(
            "scoped {yard}{}",
            kind(inner).unwrap_or("?").to_ascii_lowercase()
        )));
    }
    let origin = field(args(inner), "origin");
    let cycling = match origin.str() {
        Some("Ordinary") => false,
        // Cycling works from a hand alone (CR 702.29a).
        _ if origin.get("Cycling").is_some() && zone == ScopeZone::Hand => true,
        _ => {
            let name = origin.str().or_else(|| {
                origin
                    .obj()
                    .and_then(|o| o.first())
                    .map(|(k, _)| k.as_str())
            });
            return Err(format!("ActivationOrigin::{}", name.unwrap_or("?")));
        }
    };
    let lowered = if cycling {
        cycling_search_matches_body(origin, inner)?;
        super::ability::ability(&ordinary(inner))?
    } else {
        super::ability::ability(inner)?
    };
    // CR 113.6b: "activate only if this card is in your graveyard" inside a
    // graveyard scope repeats it; [`yard_only`] scoped the inner ability.
    if let Ability::Scoped(s) = &lowered
        && zone == ScopeZone::Graveyard
        && s.zone == zone
    {
        return Ok(lowered);
    }
    wrap(zone, cycling, typecycling_draws(cycling, lowered))
}

/// The scope `zone` around the lowered activated ability `lowered`: never a
/// mana ability or a `{T}` cost. The cost need not move the card (CR 113.6b: the ability says where it
/// works); one that stays in the hand is revealed while the ability is on the stack (CR 602.2a,
/// `gx-core::control::activate::hand::reveal_source`).
fn wrap(zone: ScopeZone, cycling: bool, lowered: Ability) -> Result<Ability, Refusal> {
    // CR 602.2: off the battlefield no opponent is offered the card's abilities.
    if let Ability::Activated { ref limits, .. } = lowered
        && limits.cond == Some(gx_ir::ability::ActCond::ByAnOpponent)
    {
        return Err(shape("scoped opponents only"));
    }
    let Ability::Activated { cost, body, .. } = &lowered else {
        return Err(shape("scoped ability"));
    };
    if body.effects.iter().any(|e| matches!(e, Effect::AddMana(_))) {
        return Err(shape("scoped mana"));
    }
    if cost.parts.contains(&CostPart::Tap) {
        return Err(shape("scoped tap"));
    }
    Ok(Ability::Scoped(Box::new(Scoped {
        zone,
        cycling,
        reinforce: false,
        ability: lowered,
    })))
}

/// "Activate only if this card is in your graveyard" (CR 113.6b, 602.5b): an
/// activated ability (its arguments `x`) whose one condition is its own source
/// in its controller's graveyard says where it works, so it is a graveyard
/// scope with no condition, offered to the card's owner alone (a card is in
/// its owner's graveyard, CR 404.1). Inside the release's own graveyard scope
/// the condition repeats it, and [`scoped`] keeps the one scope. `lower` lowers the copy of `x` without
/// the condition; a read of the copy credits the original (#6348). Any player
/// activating it refuses. `None` for any other condition.
pub fn yard_only(
    x: &Value,
    lower: fn(&Value) -> Result<Ability, Refusal>,
) -> Option<Result<Ability, Refusal>> {
    if !own_yard(field(field(x, "limits"), "condition")) {
        return None;
    }
    let copy = without_condition(x);
    let since = crate::fields::mark();
    let lowered = lower(&copy);
    if lowered.is_ok() {
        crate::fields::read_rewritten(since, x, &copy);
    }
    Some(lowered.and_then(|a| match a {
        Ability::Activated { ref limits, .. } if limits.any_player => {
            Err(shape("scoped graveyard any player"))
        }
        a => wrap(ScopeZone::Graveyard, false, a),
    }))
}

/// `ObjectMatches { object: Source, filter: InZone(Players { players:
/// One(AbilityController), zone: Graveyard }) }`, every member read.
fn own_yard(c: &Value) -> bool {
    let a = args(c);
    let me = field(a, "object");
    let f = field(a, "filter");
    let p = field(args(f), "Players");
    let who = field(p, "players");
    kind(c) == Some("ObjectMatches")
        && kind(me) == Some("Source")
        && null(me.get("args"))
        && kind(f) == Some("InZone")
        && matches!(args(f).obj(), Some([(k, _)]) if k == "Players")
        && field(p, "zone").str() == Some("Graveyard")
        && kind(who) == Some("One")
        && kind(args(who)) == Some("AbilityController")
}

/// `x` with `limits.condition` null.
fn without_condition(x: &Value) -> Value {
    let swap = |v: &Value, k: &str, f: &dyn Fn(&Value) -> Value| match v {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(n, w)| (n.clone(), if n == k { f(w) } else { w.clone() }))
                .collect(),
        ),
        _ => v.clone(),
    };
    swap(x, "limits", &|l| swap(l, "condition", &|_| Value::Null))
}

/// The search filter a typecycling origin names (CR 702.29e) must be one the
/// ability's own search body takes as a choice: the body is what lowers, so an
/// origin filter it does not carry would be dropped (#6229). Reads the origin's
/// filter when it matches; refuses the card when it does not.
fn cycling_search_matches_body(origin: &Value, inner: &Value) -> Result<(), Refusal> {
    let Some(want) = origin.get("Cycling").and_then(|c| c.get("search")) else {
        return Ok(());
    };
    if !crate::fields::is_present(want) {
        return Ok(());
    }
    let instructions = field(field(args(inner), "body"), "instructions");
    let found = instructions.arr().unwrap_or(&[]).iter().any(|i| {
        let op = field(args(i), "operation");
        kind(op) == Some("Search")
            && field(args(op), "choices")
                .arr()
                .unwrap_or(&[])
                .iter()
                .any(|c| field(c, "filter") == want)
    });
    if !found {
        return Err(shape("scoped cycling search"));
    }
    crate::fields::read(want);
    Ok(())
}

/// The toggle `typecycling-draws` (a wrong compile, CR 702.29e): a cycling
/// ability that searches draws a card instead, as plain cycling does.
fn typecycling_draws(cycling: bool, mut a: Ability) -> Ability {
    use gx_ir::filter::{PlayerRef, PlayerSet};
    if !cycling || !crate::toggle::on("typecycling-draws") {
        return a;
    }
    if let Ability::Activated { body, .. } = &mut a
        && body.effects.iter().any(|e| matches!(e, Effect::Library(_)))
    {
        body.effects = vec![Effect::Draw(
            PlayerSet::One(PlayerRef::You),
            gx_ir::value::Value::Fixed(1),
        )];
    }
    a
}
