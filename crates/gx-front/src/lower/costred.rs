//! `gx-front::lower::costred`: the costred lowering family: static abilities that change what spells cost (CR 601.2f, 118.7).
//!
//! Lowered: a `Static` whose one change is `PlayerRule { SpellCost }` with a
//! `Reduce` or `Increase` modifier of constant amounts, affecting "you"
//! (`One(AbilityController)`), "your opponents" (`OpponentsOf`) or every
//! player (`All`), over any spell filter the filter lowering has. A
//! reduction names generic mana (no colour) or one colour that spills into
//! generic when the cost has none of it (CR 118.7c); an increase names
//! mana symbols, generic or one colour each. A reduction of colours that
//! does not spill lowers coloured mana only (`coloured_only`, CR 118.7,
//! 601.2f). Refused by shape: an amount that is not a constant
//! (`shape:cost amount`), a `Reduce` that mixes coloured-only and other
//! reductions (`shape:cost spill`), another cost part or symbol
//! (`shape:cost increase`), other players (`PlayerSet::*`) and a static
//! with several changes (`shape:cost changes`). A single reduction counted by
//! a battlefield set (`CountObjects`) of "your" spells scales by it
//! ([`Scale::PerCounted`], CR 601.2f, 118.7a). Any other static, and any
//! other player rule, returns `None`: today's path and today's refusal.
//!
//! Spells that target objects (CR 115.1, 601.2c, 601.2f): the spell filter the
//! release spells `TargetsAny(Objects(set))` lowers to [`Filter::HasTargetMatching`]
//! over the battlefield objects of the set (a cost change for opponents' spells
//! aimed at your creatures). The form granted to a class of permanents
//! (CR 613.1f, 113.10) is a static that grants the cost change over spells that
//! target "this": each grantee has its own ability, so it applies once for each
//! distinct grantee a spell targets, where the ungranted form is one effect about
//! the spell (CR 601.2f). Any other set (a player, a spell,
//! this object) keeps its refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{and, colour, filter, player_set, set};
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::casting::Pips;
use gx_ir::change::Change;
use gx_ir::costred::{CostMod, Scale, Who};
use gx_ir::effect::{Counter, Mana};
use gx_ir::filter::{Colour, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::statics::{Scope, StaticAbility};

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "Change::PlayerRule",
    "EffectSubjects::Players",
    "PlayerRule::SpellCost",
    "SpellCostModifier::Reduce",
    "SpellCostModifier::Increase",
    "CostPart::Mana",
    "ManaSymbol::Generic",
    "ManaSymbol::Color",
    "Expr::CountCounters",
    "Mechanic::Affinity",
    "Mechanic::Convoke",
    "Mechanic::Improvise",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "costred/9";

/// The key of a one-entry object, and its value.
fn only(v: &Value) -> Option<(&str, &Value)> {
    match v.obj()? {
        [(k, x)] => Some((k.as_str(), x)),
        _ => None,
    }
}

/// The `SpellCost` rule of a change, when it has a modifier this family takes.
fn spell_cost(c: &Value) -> Option<&Value> {
    if kind(c) != Some("PlayerRule") {
        return None;
    }
    let (k, rule) = only(args(c))?;
    let m = rule.get("modifier")?;
    let (mk, _) = only(m)?;
    (k == "SpellCost" && matches!(mk, "Reduce" | "Increase")).then_some(rule)
}

fn mana_of(c: Colour) -> Mana {
    match c {
        Colour::W => Mana::W,
        Colour::U => Mana::U,
        Colour::B => Mana::B,
        Colour::R => Mana::R,
        Colour::G => Mana::G,
    }
}

fn count(v: &Value) -> Result<u8, Refusal> {
    args(v)
        .int()
        .and_then(|n| u8::try_from(n).ok())
        .ok_or_else(|| shape("cost amount"))
}

/// Matches `CountCounters { kind: PowerToughness [1, 1], recipients: Objects(One(Source)),
/// information: CurrentOrLastKnown }` (CR 601.2f, 122.1).
fn per_source_counter(amount: &Value) -> Option<Counter> {
    if kind(amount) != Some("CountCounters") {
        return None;
    }
    let a = args(amount);
    if super::statics::check_keys(a, &["recipients", "kind", "information"]).is_err() {
        return None;
    }
    if a.get("information").and_then(Value::str) != Some("CurrentOrLastKnown") {
        return None;
    }
    let k = a.get("kind")?.get("PowerToughness")?.arr()?;
    if !matches!(k, [p, t] if p.int() == Some(1) && t.int() == Some(1)) {
        return None;
    }
    let rec = a.get("recipients")?;
    if kind(rec) != Some("Objects") {
        return None;
    }
    let objs = args(rec);
    if kind(objs) != Some("One") || kind(args(objs)) != Some("Source") {
        return None;
    }
    Some(Counter::PlusOne)
}

/// The reductions of a `Reduce`: constants (generic or one colour), or a single
/// per-source-+1/+1-counter reduction.
fn reductions(m: &Value) -> Result<(Pips, Scale, bool), Refusal> {
    let spill = m.get("spill_into_generic") == Some(&Value::Bool(true));
    let reds = m.get("reductions").and_then(Value::arr).unwrap_or(&[]);
    let colour_of = |r: &Value| -> Result<Option<Mana>, Refusal> {
        let colour = match r.get("color").and_then(Value::str) {
            None => None,
            Some(c) => Some(mana_of(colour(c).ok_or_else(|| shape("cost colour"))?)),
        };
        Ok(colour)
    };
    // A coloured reduction that does not spill lowers coloured mana only
    // (CR 118.7, 601.2f); the engine keeps those in a vector of their own, so
    // one `Reduce` is all of one kind or all of the other (`shape:cost spill`).
    let coloured = reds
        .iter()
        .any(|r| r.get("color").and_then(Value::str).is_some());
    let only = coloured && !spill;
    if only
        && reds
            .iter()
            .any(|r| r.get("color").and_then(Value::str).is_none())
    {
        return Err(shape("cost spill"));
    }
    if let [r] = reds
        && let Some(c) = per_source_counter(r.get("amount").unwrap_or(&Value::Null))
    {
        return Ok((vec![(colour_of(r)?, 1)], Scale::PerSourceCounter(c), only));
    }
    if let [r] = reds
        && let Some(counted) =
            super::lanes::cmdr_casts::is_count(r.get("amount").unwrap_or(&Value::Null))
    {
        counted?;
        return Ok((vec![(colour_of(r)?, 1)], Scale::PerCommanderCast, only));
    }
    // CR 601.2f, 118.7a: "for each creature you control" scales one generic reduction.
    if let [r] = reds
        && let Some(set) = super::casting::reduce_by_count(r)
    {
        return Ok((
            vec![(colour_of(r)?, 1)],
            Scale::PerCounted(Box::new(set)),
            only,
        ));
    }
    let mut out = Vec::new();
    for r in reds {
        let amt = r.get("amount").unwrap_or(&Value::Null);
        if kind(amt) != Some("Constant") {
            return Err(shape("cost amount"));
        }
        let n = count(amt)?;
        out.push((colour_of(r)?, n));
    }
    Ok((out, Scale::Fixed, only))
}

/// The mana symbols of an `Increase`: each generic or one colour.
fn increases(m: &Value) -> Result<Pips, Refusal> {
    let mut out = Vec::new();
    for p in m.get("parts").and_then(Value::arr).unwrap_or(&[]) {
        let Some(("Mana", syms)) = only(p) else {
            return Err(shape("cost increase"));
        };
        for s in syms.arr().unwrap_or(&[]) {
            match only(s) {
                Some(("Generic", n)) => out.push((
                    None,
                    n.int()
                        .and_then(|n| u8::try_from(n).ok())
                        .ok_or_else(|| shape("cost amount"))?,
                )),
                Some(("Color", c)) => out.push((
                    Some(mana_of(
                        c.str()
                            .and_then(colour)
                            .ok_or_else(|| shape("cost increase"))?,
                    )),
                    1,
                )),
                _ => return Err(shape("cost increase")),
            }
        }
    }
    Ok(out)
}

/// Whose spells: "you", "your opponents" or everyone.
fn who(affected: &Value) -> Result<Who, Refusal> {
    match player_set(affected)? {
        PlayerSet::One(PlayerRef::You) => Ok(Who::You),
        PlayerSet::Opponents(PlayerRef::You) => Ok(Who::Opponents),
        PlayerSet::All => Ok(Who::All),
        _ => Err(shape("cost players")),
    }
}

/// The battlefield objects `s` names as a filter, for a spell target (CR 115.1, 110.1).
fn battlefield_set(s: &Value) -> Result<Filter, Refusal> {
    match set(s)? {
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        } => Ok(and(Filter::Zone(Zone::Battlefield), filter)),
        _ => Err(shape("spell targets set")),
    }
}

/// The set of a `TargetsAny(Objects(set))` spell filter, `None` for any other filter.
fn targets_set(v: &Value) -> Option<&Value> {
    (kind(v) == Some("TargetsAny") && kind(args(v)) == Some("Objects")).then(|| args(args(v)))
}

/// Whether `set` is "this" (`One(Source)`), the grantee of a granted ability (CR 113.10b).
fn is_this(set: &Value) -> bool {
    kind(set) == Some("One") && kind(args(set)) == Some("Source")
}

/// The spell filter of a `SpellCost` rule: `TargetsAny` over "this", the grantee, when
/// the rule is `granted` (CR 113.10), over its own battlefield set otherwise.
fn spells_of(v: &Value, granted: bool) -> Result<Filter, Refusal> {
    let Some(s) = targets_set(v) else {
        return filter(v);
    };
    let f = match granted {
        true if is_this(s) => Filter::SameObject(ObjRef::Source),
        true => return Err(shape("spell targets set")),
        false => battlefield_set(s)?,
    };
    Ok(Filter::HasTargetMatching(Box::new(f)))
}

fn lower(rule: &Value, affected: &Value) -> Result<Ability, Refusal> {
    lower_with(rule, affected, false)
}

fn lower_with(rule: &Value, affected: &Value, granted: bool) -> Result<Ability, Refusal> {
    let m = rule.get("modifier").unwrap_or(&Value::Null);
    let (mk, body) = only(m).ok_or_else(|| shape("cost modifier"))?;
    let increase = mk == "Increase";
    let who = who(affected)?;
    let (pips, scale, coloured_only) = if increase {
        (increases(body)?, Scale::Fixed, false)
    } else {
        reductions(body)?
    };
    // The count is the controller's: "you" is the one caster it reads.
    if matches!(scale, Scale::PerCommanderCast | Scale::PerCounted(_)) && who != Who::You {
        return Err(shape("cost players"));
    }
    let spells = super::cast_filter::with_caster_is_you(who == Who::You, || {
        spells_of(rule.get("spells").unwrap_or(&Value::Null), granted)
    })?;
    Ok(Ability::CostMod(Box::new(CostMod {
        who,
        spells,
        pips,
        increase,
        scale,
        coloured_only,
    })))
}

/// Whether `f` is the test "you cast it" with no zone (`Cast { by: you, from: null }`).
fn is_cast_by_you(f: &Value) -> bool {
    let a = args(f);
    kind(f) == Some("Cast")
        && a.get("from").is_none_or(|z| matches!(z, Value::Null))
        && a.get("by")
            .is_some_and(|w| kind(w) == Some("One") && kind(args(w)) == Some("AbilityController"))
}

/// "Spells you cast have affinity for artifacts" (CR 702.41a, 613.1f): a static that grants
/// affinity for a card type to spells its controller casts is that many generic less for each
/// permanent of the type the caster controls ([`Scale::PerControlled`]). The spell filter is the
/// static's own, less the zoneless `Cast` test of "you cast" ([`Who::You`]; every spell whose
/// cost is set was cast, a copy has none, CR 707.10). Affinity for a subtype refuses by name.
fn granted_affinity(x: &Value) -> Option<Result<Ability, Refusal>> {
    let objs = x.get("affected")?.get("Objects")?;
    let changes = x.get("changes")?.arr()?;
    let [c] = changes else { return None };
    let m = args(c)
        .get("args")
        .filter(|_| kind(c) == Some("GrantAbility"))?;
    match m.get("mechanic").and_then(Value::str)? {
        "Affinity" => Some(granted_affinity_of(x, objs, m)),
        "Convoke" => granted_tap_pay(x, objs, m, Scale::GrantConvoke),
        "Improvise" => granted_tap_pay(x, objs, m, Scale::GrantImprovise),
        _ => None,
    }
}

/// "Artifact spells you cast have convoke"
/// (CR 702.51a, 613.1f): lowers to a `CostMod` carrying `scale` and empty `pips`.
fn granted_tap_pay(
    x: &Value,
    objs: &Value,
    m: &Value,
    scale: Scale,
) -> Option<Result<Ability, Refusal>> {
    let z = args(objs);
    let ok = kind(objs) == Some("Zone")
        && z.get("kind").and_then(Value::str) == Some("Spell")
        && z.get("scope")
            .and_then(|s| s.get("Shared"))
            .and_then(Value::str)
            == Some("Stack");
    if !ok {
        return None;
    }
    Some((|| {
        super::statics::check_keys(x, &["kind", "affected", "changes"])?;
        if ["amount", "cost", "filter"]
            .iter()
            .any(|k| !matches!(m.get(k), None | Some(Value::Null)))
        {
            return Err(shape("granted tap-pay args"));
        }
        let f = z.get("filter").unwrap_or(&Value::Null);
        let spells = if is_cast_by_you(f) {
            Filter::Any
        } else {
            let parts = (kind(f) == Some("AllOf"))
                .then(|| args(f).arr().unwrap_or(&[]))
                .filter(|p| p.iter().filter(|q| is_cast_by_you(q)).count() == 1)
                .ok_or_else(|| shape("granted tap-pay cast"))?;
            Filter::AllOf(
                parts
                    .iter()
                    .filter(|p| !is_cast_by_you(p))
                    .map(filter)
                    .collect::<Result<_, _>>()?,
            )
        };
        Ok(Ability::CostMod(Box::new(CostMod {
            who: Who::You,
            spells,
            pips: Vec::new(),
            increase: false,
            scale,
            coloured_only: false,
        })))
    })())
}

fn granted_affinity_of(x: &Value, objs: &Value, m: &Value) -> Result<Ability, Refusal> {
    super::statics::check_keys(x, &["kind", "affected", "changes"])?;
    let zone = args(objs);
    if kind(objs) != Some("Zone")
        || zone.get("kind").and_then(Value::str) != Some("Spell")
        || zone
            .get("scope")
            .and_then(|s| s.get("Shared"))
            .and_then(Value::str)
            != Some("Stack")
    {
        return Err(shape("granted affinity of"));
    }
    let of = m.get("filter").unwrap_or(&Value::Null);
    let t = match kind(of) {
        Some("CardType") => match filter(of)? {
            gx_ir::filter::Filter::Type(t) => t,
            _ => return Err(shape("granted affinity for")),
        },
        _ => return Err(shape("granted affinity for")),
    };
    let f = zone.get("filter").unwrap_or(&Value::Null);
    let spells = if is_cast_by_you(f) {
        Filter::Any
    } else if kind(f) == Some("AllOf") {
        let parts = args(f).arr().unwrap_or(&[]);
        if parts.iter().filter(|p| is_cast_by_you(p)).count() != 1 {
            return Err(shape("granted affinity cast"));
        }
        let rest = parts
            .iter()
            .filter(|p| !is_cast_by_you(p))
            .map(filter)
            .collect::<Result<Vec<_>, _>>()?;
        Filter::AllOf(rest)
    } else {
        return Err(shape("granted affinity cast"));
    };
    Ok(Ability::CostMod(Box::new(CostMod {
        who: Who::You,
        spells,
        pips: vec![(None, 1)],
        increase: false,
        scale: Scale::PerControlled(t),
        coloured_only: false,
    })))
}

/// A static that grants its objects a cost rule over spells that target "this"
/// (CR 613.1f, 113.10): a static of the granting permanent whose one change is the grant.
fn granted_targeting(x: &Value) -> Option<Result<Ability, Refusal>> {
    let objs = x.get("affected")?.get("Objects")?;
    let [c] = x.get("changes")?.arr()? else {
        return None;
    };
    let g = args(c);
    if kind(c) != Some("GrantAbility") || kind(g) != Some("Static") {
        return None;
    }
    let inner = args(g);
    let [rule] = inner.get("changes")?.arr()? else {
        return None;
    };
    let rule = spell_cost(rule)?;
    targets_set(rule.get("spells")?)?;
    let affected = inner.get("affected")?.get("Players")?;
    Some((|| {
        super::statics::check_keys(x, &["kind", "affected", "changes"])?;
        super::statics::check_keys(inner, &["kind", "affected", "changes"])?;
        if kind(inner) != Some("Ordinary") {
            return Err(shape("cost granted static"));
        }
        battlefield_set(objs)?;
        let given = lower_with(rule, affected, true)?;
        Ok(Ability::Static(StaticAbility {
            scope: Scope::Objects(set(objs)?),
            changes: vec![Change::GrantAbility(Box::new(given))],
            cond: None,
        }))
    })())
}

/// Whether every `TargetsAny` of ability `a` is the spell filter of a cost rule this
/// family lowers (the census's exemption for `ObjectFilter::TargetsAny`).
pub fn exempt(a: &Value, k: &str) -> bool {
    fn walk(v: &Value, n: &mut [u32; 2]) {
        if let Some(items) = v.arr() {
            items.iter().for_each(|x| walk(x, n));
        }
        let Some(members) = v.obj() else { return };
        n[0] += u32::from(kind(v) == Some("TargetsAny"));
        if let Some(sp) = v.get("SpellCost").and_then(|r| r.get("spells")) {
            n[1] += u32::from(targets_set(sp).is_some());
        }
        members.iter().for_each(|(_, x)| walk(x, n));
    }
    let mut n = [0; 2];
    walk(a, &mut n);
    k == "ObjectFilter::TargetsAny" && n[0] > 0 && n[0] == n[1]
}

/// The ability a `Static` ability's arguments `x` lower to when it changes
/// spell costs, or `None` for today's path (`super::statics::ability`).
pub fn ability(x: &Value) -> Option<Result<Ability, Refusal>> {
    if kind(x) != Some("Ordinary") {
        return None;
    }
    if let Some(r) = granted_affinity(x).or_else(|| granted_targeting(x)) {
        return Some(r);
    }
    let changes = x.get("changes").and_then(Value::arr)?;
    let rules = changes.iter().map(spell_cost).collect::<Option<Vec<_>>>()?;
    let affected = x.get("affected").and_then(|a| a.get("Players"))?;
    // The static is this family's: a key it does not read refuses, never
    // drops (TC1-I363). Its own list, so a key `statics` learns to read
    // still refuses here until this family lowers it too.
    if let Err(e) = super::statics::check_keys(x, &["kind", "affected", "changes"]) {
        return Some(Err(e));
    }
    Some(match rules.as_slice() {
        [rule] => lower(rule, affected),
        _ => Err(shape("cost changes")),
    })
}
