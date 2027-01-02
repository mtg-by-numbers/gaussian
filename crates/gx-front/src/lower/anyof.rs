//! `gx-front::lower::anyof`: the anyof lowering family: a triggered ability whose event is any of several, one ability per event (CR 603.2, 603.2c).
//!
//! "Whenever A or B" is several triggered abilities with one body, one
//! per alternative. One occurrence triggers an ability once (CR 603.2c), so
//! the split is sound only when no occurrence matches two alternatives:
//! [`overlap`] decides that, and a pair it cannot prove disjoint refuses
//! `shape:any of overlap`. A limit on the whole ability ("only once each turn")
//! stays on each row, and `gx-compile::layout` makes the rows one limit (CR 603.2h).
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::ability::{Ability, Alone, PlayerDeed, TriggerEvent};
use gx_ir::dmgtrig::{DamageEvent, Per, Recipients};
use gx_ir::filter::{Filter, ObjRef, Zone};

/// The abilities one printed ability `a` lowers to (a trigger on any of
/// several events, CR 603.2; `super::ability::triggered` lowers the
/// ability for one event), or `None` for today's path (`super::lower`,
/// before `mech::ability`).
pub fn abilities(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let (x, scope) = triggered(a)?;
    let split = |alts: &[Value]| split((x, scope), alts);
    let [(k, alts)] = x.get("event")?.obj()? else {
        return None;
    };
    if k == "Turn" {
        return main_phases(alts).map(|alts| split(&alts));
    }
    if k == "NthEachTurn" {
        return counts(alts).map(|alts| split(&alts));
    }
    if k == "Filtered" {
        let alts = filtered(alts)?;
        return Some(split(&alts));
    }
    if k == "Player" {
        return plays_card(alts).map(|alts| split(&alts));
    }
    let alts = alts.arr().filter(|v| k == "AnyOf" && !v.is_empty())?;
    Some(split(alts))
}

/// The triggered ability `a` is, under any printed label it has, and the scope it is in when it
/// works from another zone (CR 113.6b).
fn triggered(a: &Value) -> Option<(&Value, Option<&Value>)> {
    let mut a = a;
    let mut scope = None;
    loop {
        match kind(a)? {
            "WithPresentation" => {}
            "Scoped" if scope.is_none() => scope = Some(args(a)),
            "Triggered" => return Some((args(a), scope)),
            _ => return None,
        }
        a = args(a).get("ability")?;
    }
}

/// The event of the triggered ability `a`, in a scope or not.
fn event(a: &Ability) -> Option<&TriggerEvent> {
    match a {
        Ability::Triggered { event, .. } => Some(event),
        Ability::Scoped(s) => event(&s.ability),
        _ => None,
    }
}

/// [`event`], to be changed.
fn event_mut(a: &mut Ability) -> Option<&mut TriggerEvent> {
    match a {
        Ability::Triggered { event, .. } => Some(event),
        Ability::Scoped(s) => event_mut(&mut s.ability),
        _ => None,
    }
}

/// `v` with its member `key` replaced.
pub(super) fn with(v: &Value, key: &str, new: &Value) -> Value {
    let members = v.obj().unwrap_or_default().iter();
    Value::Obj(
        members
            .map(|(k, v)| (k.clone(), if k == key { new } else { v }.clone()))
            .collect(),
    )
}

/// An either-or trigger with a condition on the event (`Filtered { c, AnyOf
/// [a, b] }`, CR 603.2, 603.4): the condition goes with each event, so the
/// alternatives are `Filtered { c, a }` and `Filtered { c, b }` (`None` for a
/// filter over any other event, which keeps today's path). Wrong lowering
/// (scenario mutant): the condition stays on the first event only.
fn filtered(f: &Value) -> Option<Vec<Value>> {
    let c = f.get("condition")?;
    let [(k, alts)] = f.get("event")?.obj()? else {
        return None;
    };
    let alts = alts.arr().filter(|v| k == "AnyOf" && !v.is_empty())?;
    let drops = crate::toggle::on("or-trigger-drops-the-condition");
    Some(
        alts.iter()
            .enumerate()
            .map(|(i, e)| {
                if drops && i > 0 {
                    return e.clone();
                }
                let m = vec![
                    ("condition".to_owned(), c.clone()),
                    ("event".to_owned(), e.clone()),
                ];
                Value::Obj(vec![("Filtered".into(), Value::Obj(m))])
            })
            .collect(),
    )
}

/// The spells whose cast plays a card (CR 701.18b), from exile with `from_exile`: the one reader of it.
pub(super) fn spell_played(from_exile: bool) -> Value {
    let one = |k: &str, v: Value| Value::Obj(vec![(k.into(), v)]);
    let kind = |k: &str| one("kind", Value::Str(k.into()));
    // CR 707.12: a copy of a card is cast, but only a card is played.
    // Wrong lowering: a copy is played too.
    let card = if crate::toggle::on("plays-a-copy-of-a-card") {
        kind("Any")
    } else {
        kind("IsCard")
    };
    if !from_exile {
        return card;
    }
    let node = |k: &str, v: Value| {
        Value::Obj(vec![
            ("kind".into(), Value::Str(k.into())),
            ("args".into(), v),
        ])
    };
    let exile = one("from", one("Shared", Value::Str("Exile".into())));
    node("AllOf", Value::Arr(vec![card, node("Cast", exile)]))
}

/// "Whenever you play a card" (CR 701.18b): a player event `p` of a land played or a spell cast, from exile
/// where it says so, as the two events (`None` for any other).
fn plays_card(p: &Value) -> Option<Vec<Value>> {
    let one = |k: &str, v: Value| Value::Obj(vec![(k.into(), v)]);
    let any = one("kind", Value::Str("Any".into()));
    let (land, spells) = match p.get("event")?.str()? {
        "PlaysCard" if kind(p.get("objects")?) == Some("Any") => ("PlaysLand", spell_played(false)),
        "PlaysCardFromExile" if in_exile(p.get("objects")?) => {
            ("PlaysLandFromExile", spell_played(true))
        }
        _ => return None,
    };
    // Wrong lowering (CR 701.18b): only a land is played.
    let land_only = crate::toggle::on("plays-a-card-is-a-land");
    let land = with(p, "event", &Value::Str(land.into()));
    let cast = Value::Obj(vec![
        ("event".into(), Value::Str("Cast".into())),
        ("players".into(), p.get("players")?.clone()),
        ("spells".into(), spells),
    ]);
    let mut out = vec![one("Player", with(&land, "objects", &any))];
    if !land_only {
        out.push(one("Spell", cast));
    }
    Some(out)
}

/// Whether the set `of` is every card in exile.
fn in_exile(of: &Value) -> bool {
    let zone = |z: &Value| {
        let any = z.get("filter").and_then(kind) == Some("Any");
        let scope = z.get("scope").and_then(|s| s.get("Shared"));
        any && z.get("kind").and_then(Value::str) == Some("Card")
            && scope.and_then(Value::str) == Some("Exile")
    };
    kind(of) == Some("InSet") && kind(args(of)) == Some("Zone") && zone(args(args(of)))
}

/// "Your first or second each turn" (CR 603.2): an `NthEachTurn` event `e` whose test is any of
/// several, as one alternative for each test. One occurrence is one place in the turn's count, so
/// two different places are disjoint (`None` for a single test, which keeps today's path).
fn counts(e: &Value) -> Option<Vec<Value>> {
    let t = e.get("test")?;
    let tests = (args(t).arr()).filter(|v| kind(t) == Some("AnyOf") && !v.is_empty())?;
    let one = |t| Value::Obj(vec![("NthEachTurn".into(), with(e, "test", t))]);
    Some(tests.iter().map(one).collect())
}

/// The trigger on the start of each of its controller's main phases (CR 505.1, 603.2): the turn
/// event `t` at `MainPhaseBegins` as two alternatives, the precombat and the
/// postcombat main phase (`None` for any other turn point). The steps are
/// different classes, so the split is disjoint (CR 603.2c).
fn main_phases(t: &Value) -> Option<Vec<Value>> {
    let Value::Obj(members) = t else {
        return None;
    };
    if t.get("point")?.str() != Some("MainPhaseBegins") {
        return None;
    }
    let with = |point: &str| {
        let m = members
            .iter()
            .map(|(k, v)| match k.as_str() {
                "point" => (k.clone(), Value::Str(point.into())),
                _ => (k.clone(), v.clone()),
            })
            .collect();
        Value::Obj(vec![("Turn".into(), Value::Obj(m))])
    };
    Some(vec![
        with("FirstMainPhaseBegins"),
        with("PostcombatMainPhaseBegins"),
    ])
}

/// The printed triggered ability `x` with its event replaced by the one
/// alternative `ev`: lowered through `super::ability::ability`, so the lane
/// hooks on a whole ability (an "up to one target", the card an earlier
/// instruction moved) see it as they see the same body under one event.
fn one_event((x, scope): (&Value, Option<&Value>), ev: &Value) -> Value {
    let Value::Obj(members) = x else {
        return x.clone();
    };
    // Wrong lowering (scenario mutant): "up to one" becomes exactly one.
    let drops = crate::toggle::on("or-trigger-drops-up-to");
    let args = members
        .iter()
        .map(|(k, v)| match k.as_str() {
            "event" => (k.clone(), ev.clone()),
            "announcement" if drops => (k.clone(), exactly(v)),
            _ => (k.clone(), v.clone()),
        })
        .collect();
    let node = |kind: &str, args| {
        Value::Obj(vec![
            ("args".into(), args),
            ("kind".into(), Value::Str(kind.into())),
        ])
    };
    let one = node("Triggered", Value::Obj(args));
    match scope {
        Some(s) => node("Scoped", with(s, "ability", &one)),
        None => one,
    }
}

/// `v` with each `UpTo` count named `Exactly` (the scenario mutant's lowering).
fn exactly(v: &Value) -> Value {
    match v {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| {
                    let k = if k == "UpTo" { "Exactly" } else { k };
                    (k.to_owned(), exactly(x))
                })
                .collect(),
        ),
        Value::Arr(xs) => Value::Arr(xs.iter().map(exactly).collect()),
        _ => v.clone(),
    }
}

/// One ability per alternative of `alts`, each lowered with the printed
/// ability's own body, after disjointifying a pure-source alternative against
/// same-kind non-source alternatives (`P(x) ∨ x=s ≡ (P(x) ∧ x≠s) ∨ x=s`)
/// and running the overlap check.
fn split(x: (&Value, Option<&Value>), alts: &[Value]) -> Result<Vec<Ability>, Refusal> {
    // CR 603.1b: every alternative is a trigger condition of the one effect.
    let alts = if crate::toggle::on("anyof-first-alternative-only") {
        alts.get(..1).unwrap_or(alts)
    } else {
        alts
    };
    let mut out = Vec::with_capacity(alts.len());
    for ev in alts {
        out.push(super::ability::ability(&one_event(x, ev))?);
    }
    disjointify_source(&mut out);
    disjointify_spells(&mut out);
    join_alike(&mut out);
    let events: Vec<&TriggerEvent> = out.iter().filter_map(event).collect();
    for (i, a) in events.iter().enumerate() {
        // CR 603.2h: the rows of one limit are found among a card's plain triggers only.
        if x.1.is_some() && matches!(a, TriggerEvent::OnceEachTurn(_)) {
            return Err(shape("limit on any of in a scope"));
        }
        // CR 603.2h: one limit for all its events, which no row of a card says.
        if events.len() > 1 && matches!(a, TriggerEvent::OnceEver(_)) {
            return Err(shape("any of that triggers only once"));
        }
        if events.iter().skip(i + 1).any(|b| overlap(a, b)) {
            return Err(shape("any of overlap"));
        }
    }
    Ok(out)
}

/// Two alternatives that one occurrence could both match, alike in everything
/// but what the event's object must be, become one ability over either filter,
/// so that occurrence triggers it once (CR 603.2c). Two spell casts stay
/// apart and refused: the release gives that shape to two printed abilities
/// too, which one spell of both kinds triggers once each.
fn join_alike(out: &mut Vec<Ability>) {
    let mut i = 0;
    while i < out.len() {
        let mut j = i + 1;
        while j < out.len() {
            match out.get(i).zip(out.get(j)).and_then(|(a, b)| joined(a, b)) {
                Some(one) => {
                    if let Some(slot) = out.get_mut(i) {
                        *slot = one;
                    }
                    out.remove(j);
                }
                None => j += 1,
            }
        }
        i += 1;
    }
}

/// The event inside a limit wrapper of `e`, as a mutable move.
fn move_mut(e: &mut TriggerEvent) -> &mut TriggerEvent {
    use TriggerEvent as T;
    match e {
        T::OnceEachTurn(i) | T::OnceEver(i) | T::NthEachTurn(i, _) | T::Batch(i) => move_mut(i),
        _ => e,
    }
}

/// The move event inside a limit wrapper of `e`.
fn move_ref(e: &TriggerEvent) -> &TriggerEvent {
    use TriggerEvent as T;
    match e {
        T::OnceEachTurn(i) | T::OnceEver(i) | T::NthEachTurn(i, _) | T::Batch(i) => move_ref(i),
        _ => e,
    }
}

/// Whether one alternative's move from a stated zone covers the other's, which is from any zone
/// but requires it was cast from that zone (CR 601.2a, 603.2c): every spell cast from a zone that
/// enters the battlefield entered from that zone.
fn cast_from_within(a: &Ability, b: &Ability) -> bool {
    a_covers_b(a, b) || a_covers_b(b, a)
}

fn a_covers_b(a: &Ability, b: &Ability) -> bool {
    let (Some(x), Some(y)) = (event(a), event(b)) else {
        return false;
    };
    move_covers(move_ref(x), move_ref(y)) == Some(true)
}

/// Whether `a` is a move `from: Some(z)` whose filter is `b`, a move from any zone whose filter is
/// `b`'s plus `CastFrom(z)`.
fn move_covers(a: &TriggerEvent, b: &TriggerEvent) -> Option<bool> {
    use TriggerEvent as T;
    match (a, b) {
        (
            T::ZoneChange {
                from: Some(z),
                to: ta,
                objects: fa,
            },
            T::ZoneChange {
                from: None,
                to: tb,
                objects: fb,
            },
        ) if ta == tb => Some(without_cast_from(fb, *z).is_some_and(|rest| rest == fa.clone())),
        _ => None,
    }
}

/// `f` without its required `CastFrom(z)` conjunct, or `None` when it does not require it.
fn without_cast_from(f: &Filter, z: gx_ir::filter::Zone) -> Option<Filter> {
    match f {
        Filter::AllOf(v)
            if v.iter()
                .any(|x| matches!(x, Filter::CastFrom(w) if *w == z)) =>
        {
            Some(Filter::AllOf(
                v.iter()
                    .filter(|x| !matches!(x, Filter::CastFrom(w) if *w == z))
                    .cloned()
                    .collect(),
            ))
        }
        _ => None,
    }
}

/// Rewrite a move from a stated zone as a move from any zone whose objects filter requires it
/// entered from that zone, so that "entered from exile or was cast from exile" has one filter
/// shape on both alternatives and joins to one row (CR 603.2c, 611.2b).
fn fold_from(e: &mut TriggerEvent) {
    if let TriggerEvent::ZoneChange { from, objects, .. } = move_mut(e)
        && let Some(z) = from.take()
    {
        let prev = std::mem::replace(objects, Filter::Any);
        *objects = super::filter::and(prev, Filter::EnteredFrom(z));
    }
}

/// Whether `f` requires that a spell was cast from a zone.
fn has_cast_from(f: &Filter) -> bool {
    match f {
        Filter::CastFrom(_) => true,
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().any(has_cast_from),
        _ => false,
    }
}

/// The one ability `a` and `b` are when they overlap and differ only in the
/// filter; `None` otherwise, or when a filter names the source itself.
fn joined(a: &Ability, b: &Ability) -> Option<Ability> {
    if !overlap(event(a)?, event(b)?) {
        return None;
    }
    let (mut one, mut other) = (a.clone(), b.clone());
    // A move from a stated zone and a move from any zone cast from it have one filter shape
    // once folded, so they join to one row (CR 603.2c).
    if cast_from_within(a, b) {
        if let Some(e) = event_mut(&mut one) {
            fold_from(e);
        }
        if let Some(e) = event_mut(&mut other) {
            fold_from(e);
        }
    }
    let take = |a: &mut Ability, with: Filter| {
        // Damage sources are told apart, never joined.
        let event = event_mut(a).filter(|e| !matches!(e, TriggerEvent::Damage(_)))?;
        objects_mut(move_mut(event)).map(|f| std::mem::replace(f, with))
    };
    let f = take(&mut one, Filter::Any)?;
    let g = take(&mut other, Filter::Any)?;
    if one != other || is_source(&f) || is_source(&g) {
        return None;
    }
    // Wrong lowering (`anyof-join-keeps-cast-from-only`, CR 603.2c): only the cast-from
    // alternative is kept, which never hears an entry that was not cast.
    let both = if crate::toggle::on("anyof-join-keeps-cast-from-only") {
        if has_cast_from(&g) { g } else { f }
    } else {
        Filter::AnyOf(vec![f, g])
    };
    take(&mut one, both)?;
    Some(one)
}

/// When one alternative is a pure `SameObject(Source)` non-batch event and
/// another is the same non-batch event kind whose filter neither requires nor
/// excludes the source, conjoins `Not(SameObject(Source))` onto the other
/// alternative so the two alternatives are provably disjoint (CR 603.2c).
fn disjointify_source(out: &mut [Ability]) {
    let sources: Vec<TriggerEvent> = out
        .iter()
        .filter_map(|a| match a {
            Ability::Triggered { event, .. } if is_pure_source_event(event) => Some(event.clone()),
            _ => None,
        })
        .collect();
    if sources.is_empty() {
        return;
    }
    for ab in out.iter_mut() {
        let Ability::Triggered { event, .. } = ab else {
            continue;
        };
        let needs_sub = sources.iter().any(|s| same_non_batch_kind(s, event));
        // A damage row reads "what this is attached to" as written, and it
        // is never the source (CR 301.5c).
        let worn = Filter::SameObject(ObjRef::AttachedToSource);
        let as_written = matches!(event, TriggerEvent::Damage(x) if x.sources == worn);
        if !needs_sub || as_written {
            continue;
        }
        if let Some(f) = objects_mut(event)
            && !is_source(f)
            && !not_source(f)
        {
            let prev = std::mem::replace(f, Filter::Any);
            *f = super::filter::and(
                prev,
                Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
            );
        }
    }
}

/// Where one alternative is about spells and another of the same event about permanents ("a creature you
/// control or a creature spell you control", "a red creature or spell"), the other says that it is no spell,
/// so that no occurrence is both (CR 109.2, 603.2c).
fn disjointify_spells(out: &mut [Ability]) {
    let sorts = |e: &TriggerEvent| {
        (
            class(e),
            one_object(e).is_some_and(|f| requires(f, &Filter::Spell)),
        )
    };
    let all: Vec<_> = out.iter().filter_map(event).map(sorts).collect();
    let mixed = |c: &Class| all.contains(&(*c, true)) && all.contains(&(*c, false));
    for ab in out.iter_mut() {
        let Some(e) = event_mut(ab).filter(|e| {
            let hears = matches!(
                e,
                TriggerEvent::Damage(_) | TriggerEvent::BecomesTarget { .. }
            );
            hears && mixed(&class(e)) && !sorts(e).1
        }) else {
            continue;
        };
        if let Some(f) = objects_mut(e) {
            let prev = std::mem::replace(f, Filter::Any);
            *f = super::filter::and(prev, Filter::Not(Box::new(Filter::Spell)));
        }
    }
}

fn is_pure_source_event(e: &TriggerEvent) -> bool {
    use TriggerEvent as T;
    let src = Filter::SameObject(ObjRef::Source);
    match e {
        T::ZoneChange { objects, .. }
        | T::Leaves(objects)
        | T::LeavesAlive(objects)
        | T::Attacks(objects)
        | T::AttacksAlone(objects, _)
        | T::Blocks(objects)
        | T::BecomesTapped(objects)
        | T::Sacrifices { objects, .. } => *objects == src,
        T::Damage(x) => x.sources == src,
        _ => false,
    }
}

fn same_non_batch_kind(src_ev: &TriggerEvent, other: &TriggerEvent) -> bool {
    use TriggerEvent as T;
    match (src_ev, other) {
        (
            T::ZoneChange {
                from: sf, to: st, ..
            },
            T::ZoneChange {
                from: of, to: ot, ..
            },
        ) => st == ot && (sf.is_none() || sf == of),
        (T::Sacrifices { players: a, .. }, T::Sacrifices { players: b, .. }) => a == b,
        // Alike but for the source, and one occurrence for each source.
        (T::Damage(a), T::Damage(b)) => {
            a.per != Per::Recipient
                && (&a.recipients, a.kind, a.subject, a.per)
                    == (&b.recipients, b.kind, b.subject, b.per)
        }
        (T::Leaves(_), T::Leaves(_))
        | (T::LeavesAlive(_), T::LeavesAlive(_))
        | (T::Attacks(_), T::Attacks(_))
        | (T::AttacksAlone(_, Alone::Combat), T::AttacksAlone(_, Alone::Combat))
        | (T::AttacksAlone(_, Alone::Player), T::AttacksAlone(_, Alone::Player))
        | (T::Blocks(_), T::Blocks(_))
        | (T::BecomesTapped(_), T::BecomesTapped(_)) => true,
        _ => false,
    }
}

fn objects_mut(e: &mut TriggerEvent) -> Option<&mut Filter> {
    use TriggerEvent as T;
    match e {
        T::ZoneChange { objects, .. }
        | T::Leaves(objects)
        | T::LeavesAlive(objects)
        | T::Attacks(objects)
        | T::AttacksAlone(objects, _)
        | T::Blocks(objects)
        | T::BecomesTapped(objects)
        | T::Sacrifices { objects, .. } => Some(objects),
        T::BecomesTarget { objects, .. } => Some(objects),
        T::Damage(x) => Some(&mut x.sources),
        _ => None,
    }
}

/// The engine event an alternative hears: two alternatives of different
/// classes never match one occurrence. Every move away from the
/// battlefield or into a graveyard is one class: the engine's rows for them
/// (die, leave, leave to exile, to graveyard) overlap.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Enter,
    Moves,
    Step(u8),
    Other(u8),
}

/// The deed whose occurrence `deed` is part of: one roll is heard as dice, as a die and as a roll to visit
/// (CR 706.1, 701.52a).
const fn occurrence(deed: PlayerDeed) -> PlayerDeed {
    match deed {
        PlayerDeed::RollsADie | PlayerDeed::RollsToVisit => PlayerDeed::RollsDice,
        _ => deed,
    }
}

fn class(e: &TriggerEvent) -> Class {
    use {Class::Other, TriggerEvent as T};
    match e {
        T::ZoneChange {
            to: Zone::Battlefield,
            ..
        }
        | T::CreatesToken { .. }
        | T::PlaysLand { .. } => Class::Enter,
        // CR 701.21a: a sacrifice is a move off the battlefield.
        T::ZoneChange { .. }
        | T::Leaves(_)
        | T::LeavesAlive(_)
        | T::Sacrifices { .. }
        | T::LeavesGraveyard { .. }
        | T::Mills { .. } => Class::Moves,
        T::Step { step, .. } => Class::Step(*step as u8),
        // One engine event, the declaration of attackers, by a creature or by a player, so an
        // alternative pair of these is never provably disjoint (CR 508.1, 508.3a, 603.2c).
        T::Attacks(_) | T::AttacksAlone(..) | T::AttacksDefender { .. } => Other(0),
        T::AttacksEnchanted { .. } | T::AttacksWith { .. } | T::AttacksTogether { .. } => Other(0),
        T::AttacksPlayer { .. } | T::AttacksEachDefender { .. } => Other(0),
        T::AttacksEnchantedPlayer { .. } | T::AttacksWhole { .. } => Other(0),
        T::Blocks(_) | T::BlocksAttacker(_) => Other(1),
        // CR 509.3d: a block pair read from the attacker's side.
        T::BecomesBlockedBy(_) => Other(33),
        // CR 509.3c: the declaration of blockers, an `Act` per attacker, never
        // a block pair.
        T::BecomesBlocked(_) => Other(18),
        // CR 509.3g: the same declaration point, but a different engine row.
        T::AttacksUnblocked(_) => Other(23),
        // CR 106.12a: a tap for mana is a `Tap` too (605.1b), so it is the same engine event as a
        // plain becomes-tapped and never proved disjoint from it.
        T::BecomesTapped(_) | T::Taps { .. } | T::TappedForMana { .. } => Other(2),
        // CR 701.26b: becoming untapped is its own occurrence.
        T::BecomesUntapped(_) => Other(42),
        // CR 601.2: a cast that must target is the same cast event.
        T::Cast { .. } | T::CastGiven { .. } => Other(3),
        T::CastTargeting { .. } | T::CastTargetingOnly { .. } => Other(3),
        T::Draws(_) => Other(4),
        T::GainsLife(_) => Other(5),
        T::LosesLife(_) => Other(6),
        T::Damage(_) => Other(7),
        T::Discards(_) | T::Discarded { .. } => Other(8),
        // CR 603.2, 122.1a: counters put is its own occurrence.
        T::CountersPut { .. } | T::EachCounterPut { .. } | T::NthCounterPut { .. } => Other(9),
        // CR 603.2, 122.1: a counter running out is its own occurrence; it is
        // also a removal, so never disjoint from one (CR 122.6).
        T::LastCounterRemoved { .. } | T::CountersRemoved { .. } => Other(35),
        // Seam M1-IR2: each its own occurrence (CR 603.8, 717.2a).
        T::State(_) => Other(11),
        T::ClassLevel { .. } => Other(12),
        // Seam 12-04 (SEAM-LAY-1): a chapter is never disjoint from another
        // chapter of the same Saga (CR 715.2a); a transform or convert
        // (701.27f, 701.28a), a door unlock (709.5h-i) and a mutate
        // (702.140d) are each their own occurrence.
        T::Chapter(_) => Other(13),
        T::Transforms(_) => Other(14),
        T::UnlocksThisDoor | T::FullyUnlocks(_) => Other(15),
        T::Mutates(_) => Other(16),
        // CR 701.6a: a countered spell is its own occurrence (CORE-5).
        T::Countered { .. } => Other(17),
        // CR 707.10: a copy is never cast, so it is its own occurrence.
        T::Copies { .. } => Other(26),
        // CR 732.1: a change of the day and night designation is its own occurrence.
        T::DayNightChanges => Other(28),
        // CR 603.10d: a control change is its own occurrence.
        T::ControlChange { .. } => Other(29),
        // CR 701.37a, 701.50f: becoming monstrous and conniving are each their own occurrence.
        T::BecomesRenowned(_) | T::BecomesSaddled(_) => Other(104),
        T::Evolves(_) => Other(105),
        T::Visited(_) | T::Stickered { .. } => Other(106),
        T::BecomesMonstrous(_) => Other(30),
        T::Connives(_) => Other(31),
        // CR 701.43, 701.43d: exerting is its own occurrence.
        T::ExertedAsAttacks | T::Exerts { .. } => Other(32),
        // CR 701.14a: each fighting creature is its own occurrence.
        T::Fights(_) => Other(33),
        // CR 701.3a, 701.3d: one move of an attachment is both at once, and what it was on may leave.
        T::BecomesAttached { .. } | T::BecomesUnattached(_) => Class::Moves,
        // CR 603.2: each deed is its own occurrence.
        T::ActsOn { deed, .. } => Other(100 + *deed as u8),
        // CR 702.122e: becoming crewed is its own occurrence.
        T::Crewed(_) => Other(34),
        // CR 708.8: turning face up is its own occurrence.
        T::TurnedFaceUp(_) | T::TurnsFaceUp { .. } => Other(19),
        // CR 702.170a: becoming plotted is its own occurrence.
        T::BecomesPlotted(_) => Other(43),
        // CR 603.9, 603.10b: each its own occurrence.
        T::PlayerLoses(_) => Other(20),
        T::PhasesOut(_) => Other(21),
        // CR 603.2: a permanent becoming a target is its own occurrence.
        T::BecomesTarget { .. } => Other(22),
        // CR 603.2c: a spell that targets a player and a permanent does each once.
        T::PlayerBecomesTarget { .. } => Other(44),
        // CR 602.2: activating an ability is its own occurrence.
        T::Activated { .. } => Other(45),
        // CR 700.13: a crime is its own occurrence.
        T::CommitsCrime(_) => Other(24),
        // CR 700.14: reaching a total is its own occurrence.
        T::Expends { .. } => Other(35),
        // CR 700.17: facing a dilemma is its own occurrence.
        T::FacesDilemma(_) => Other(36),
        // CR 702.26a, 702.26c: phasing in is its own occurrence.
        T::PhasesIn(_) => Other(37),
        // CR 701.22d, 701.25d, 701.44b: scrying, surveiling and exploring are
        // each their own occurrence.
        T::Scries(_) => Other(38),
        T::Surveils(_) => Other(39),
        T::Explores(_) => Other(40),
        // CR 603.2: each deed is its own occurrence.
        T::Does(deed, _) => Other(110 + occurrence(*deed) as u8),
        // CR 702.110b: exploiting a creature is its own occurrence.
        T::Exploits(_) => Other(41),
        // CR 107.14: getting energy is its own occurrence.
        T::GetsEnergy(_) => Other(27),
        // CR 309.4: a room's ability is its own occurrence.
        T::Room { .. } => Other(25),
        // CR 103.6: no event at all.
        T::OpeningHand { .. } => Other(43),
        // CR 603.2: "the Nth time each turn" hears its inner event, so it is
        // never provably disjoint from another alternative on that event.
        T::NthEachTurn(inner, _)
        | T::FromNthEachTurn(inner, _)
        | T::NthOfTurn(inner, _)
        | T::OnceEachTurn(inner)
        | T::OnceEver(inner) => class(inner),
        T::Batch(inner) | T::PairOther(inner, _) => class(inner),
    }
}

fn objects(e: &TriggerEvent) -> Option<&Filter> {
    use TriggerEvent as T;
    match e {
        T::ZoneChange { objects, .. } => Some(objects),
        T::Leaves(f)
        | T::LeavesAlive(f)
        | T::Attacks(f)
        | T::AttacksAlone(f, _)
        | T::Blocks(f)
        | T::BlocksAttacker(f)
        | T::BecomesTapped(f)
        | T::BecomesBlocked(f)
        | T::BecomesBlockedBy(f)
        | T::AttacksUnblocked(f)
        | T::TurnedFaceUp(f)
        | T::BecomesPlotted(f)
        | T::PhasesOut(f)
        | T::PhasesIn(f)
        | T::BecomesMonstrous(f)
        | T::Connives(f)
        | T::Explores(f)
        | T::Fights(f)
        | T::Crewed(f) => Some(f),
        T::AttacksDefender { attackers, .. } | T::AttacksEnchanted { attackers } => Some(attackers),
        T::CountersPut { objects, .. }
        | T::EachCounterPut { objects, .. }
        | T::NthCounterPut { objects, .. }
        | T::LastCounterRemoved { objects, .. }
        | T::CountersRemoved { objects, .. }
        | T::ControlChange { objects, .. }
        | T::CreatesToken { objects, .. }
        | T::PlaysLand { objects, .. }
        | T::Taps { objects, .. }
        | T::TurnsFaceUp { objects, .. }
        | T::Exerts { objects, .. } => Some(objects),
        T::NthEachTurn(inner, _)
        | T::FromNthEachTurn(inner, _)
        | T::NthOfTurn(inner, _)
        | T::OnceEachTurn(inner)
        | T::OnceEver(inner) => objects(inner),
        T::Batch(inner) | T::PairOther(inner, _) => objects(inner),
        _ => None,
    }
}

/// The one object each occurrence of `e` is about, where [`objects`] has none
/// or the pair "this" and "what this is attached to" may be told apart.
fn one_object(e: &TriggerEvent) -> Option<&Filter> {
    use TriggerEvent as T;
    match e {
        T::Sacrifices { objects, .. } | T::BecomesTarget { objects, .. } => Some(objects),
        // Damage grouped by recipient is one occurrence of several sources.
        T::Damage(x) if x.per != Per::Recipient => Some(&x.sources),
        T::Damage(_) => None,
        T::OnceEachTurn(inner) | T::OnceEver(inner) => one_object(inner),
        other => objects(other),
    }
}

/// Whether no object passes both `f` and `g` by what they say of the source and
/// of what it is attached to (CR 301.5c, 303.4d: never itself), or as one is a spell and the other none.
fn never_one(f: &Filter, g: &Filter) -> bool {
    let (spell, none) = (Filter::Spell, Filter::Not(Box::new(Filter::Spell)));
    if requires(f, &spell) && requires(g, &none) || requires(f, &none) && requires(g, &spell) {
        return true;
    }
    let is = |f: &Filter, r: ObjRef| requires(f, &Filter::SameObject(r));
    let not = |f: &Filter, r: ObjRef| requires(f, &Filter::Not(Box::new(Filter::SameObject(r))));
    let apart = |f: &Filter, g: &Filter| {
        is(f, ObjRef::Source) && (not(g, ObjRef::Source) || is(g, ObjRef::AttachedToSource))
            || is(f, ObjRef::AttachedToSource) && not(g, ObjRef::AttachedToSource)
    };
    apart(f, g) || apart(g, f)
}

/// Whether `f` is `x` or a conjunction that holds it.
fn requires(f: &Filter, x: &Filter) -> bool {
    f == x || matches!(f, Filter::AllOf(v) if v.iter().any(|m| requires(m, x)))
}

fn is_source(f: &Filter) -> bool {
    match f {
        Filter::SameObject(ObjRef::Source) => true,
        Filter::AllOf(v) => v.iter().any(is_source),
        _ => false,
    }
}

fn not_source(f: &Filter) -> bool {
    match f {
        Filter::Not(b) => matches!(**b, Filter::SameObject(ObjRef::Source)),
        Filter::AllOf(v) => v.iter().any(not_source),
        // A joined pair excludes it when each side does.
        Filter::AnyOf(v) => !v.is_empty() && v.iter().all(not_source),
        _ => false,
    }
}

/// Whether one occurrence can match both `a` and `b` (CR 603.2c): they hear
/// the same class of engine event and are not provably disjoint, by
/// destination zone or by "this" against "another".
pub fn overlap(a: &TriggerEvent, b: &TriggerEvent) -> bool {
    // CR 603.2, 121.2: the first and the second of one count are two occurrences.
    if let (TriggerEvent::NthEachTurn(x, n), TriggerEvent::NthEachTurn(y, m)) = (a, b)
        && x == y
        && n != m
    {
        return false;
    }
    // One batch may hold both objects, so only a single occurrence's object
    // tells two alternatives apart by the rules below.
    let single = !matches!(a, TriggerEvent::Batch(_)) && !matches!(b, TriggerEvent::Batch(_));
    if single
        && let (Some(f), Some(g)) = (one_object(a), one_object(b))
        && class(a) == class(b)
        && never_one(f, g)
    {
        return false;
    }
    let a = match a {
        TriggerEvent::Batch(inner) => inner.as_ref(),
        other => other,
    };
    let b = match b {
        TriggerEvent::Batch(inner) => inner.as_ref(),
        other => other,
    };
    if class(a) != class(b) {
        return false;
    }
    if let (TriggerEvent::ZoneChange { to: x, .. }, TriggerEvent::ZoneChange { to: y, .. }) = (a, b)
        && x != y
    {
        return false;
    }
    if single && left(a) & left(b) == 0 {
        return false;
    }
    if let (TriggerEvent::Damage(x), TriggerEvent::Damage(y)) = (a, b)
        && recipients_disjoint(x, y)
    {
        return false;
    }
    match (objects(a), objects(b)) {
        (Some(f), Some(g)) => !((is_source(f) && not_source(g)) || (is_source(g) && not_source(f))),
        _ => true,
    }
}

/// The zones the object of a move `e` may have left, a bit each (CR 400.1, 603.6c); every bit for any other
/// event. One move leaves one zone, and not the one it goes to.
fn left(e: &TriggerEvent) -> u32 {
    let bit = |z: Zone| 1u32 << z as u32;
    match e {
        TriggerEvent::ZoneChange { from: Some(z), .. } => bit(*z),
        TriggerEvent::LeavesGraveyard { .. } => bit(Zone::Graveyard),
        TriggerEvent::ZoneChange {
            objects: Filter::AllOf(v),
            to,
            ..
        } => v.iter().fold(!bit(*to), |m, f| match f {
            Filter::Not(x) => match **x {
                Filter::Zone(z) => m & !bit(z),
                _ => m,
            },
            _ => m,
        }),
        _ => u32::MAX,
    }
}

/// Whether no one occurrence of damage events `x` and `y` is dealt to a
/// recipient both accept: one is to players and the other to objects ("combat
/// damage to a player or a battle"), the rest of the event the same, and each
/// occurrence has one recipient (CR 603.2c, 510.2). Damage to several
/// recipients at once for one source (`Per::Source`) is one occurrence for
/// both, so it is never disjoint.
fn recipients_disjoint(x: &DamageEvent, y: &DamageEvent) -> bool {
    let kinds = matches!(
        (&x.recipients, &y.recipients),
        (Recipients::Players(_), Recipients::Objects(_))
            | (Recipients::Objects(_), Recipients::Players(_))
    );
    kinds
        && x.per != Per::Source
        && y.per != Per::Source
        && x.sources == y.sources
        && x.kind == y.kind
        && x.subject == y.subject
}
