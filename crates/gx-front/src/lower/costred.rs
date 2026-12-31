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
//! and not read by [`scale`] (`shape:cost amount`), a `Reduce` that mixes coloured-only and other
//! reductions (`shape:cost spill`), another cost part or symbol
//! (`shape:cost increase`), other players (`PlayerSet::*`) and a static
//! with several changes (`shape:cost changes`). A single reduction counted by
//! a battlefield set (`CountObjects`) of "your" spells scales by it
//! ([`Scale::PerCounted`], CR 601.2f, 118.7a). Any other static, and any
//! other player rule, returns `None`: today's path and today's refusal. A change of what activated abilities cost
//! is [`abilities`]'.
//!
//! Spells that target objects (CR 115.1, 601.2c, 601.2f): the spell filter the
//! release spells `TargetsAny(Objects(set))` lowers to [`Filter::HasTargetMatching`]
//! over the battlefield objects of the set (a cost change for opponents' spells
//! aimed at your creatures). The form granted to a class of permanents
//! (CR 613.1f, 113.10) is a static that grants the cost change over spells that
//! target "this": each grantee has its own ability, so it applies once for each
//! distinct grantee a spell targets, where the ungranted form is one effect about
//! the spell (CR 601.2f). Spells that target this object are one effect of its own ability. Any
//! other set (a player, a spell) keeps its refusal.
//!
//! "The next [spell] you cast this turn costs {N} less" ([`next_spell`], [`next_spell_x`]) is such a
//! change given to a player until that spell is cast, its number found as the effect is made (CR 608.2h).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

mod abilities;

use super::casting::amount::{less, mana_of};
use super::filter::{colour, filter, player_set, set};
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::casting::Pips;
use gx_ir::change::Change;
use gx_ir::continuous::Duration;
use gx_ir::costred::{CostMod, Priced, Scale, Who};
use gx_ir::effect::{Effect, SeatAbility};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::value::Value as Num;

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

/// The reductions of a `Reduce`, each entry read by `casting::amount::less`:
/// constants (generic or one colour), or a single entry a count scales.
fn reductions(
    m: &Value,
    scale: fn(Num) -> Result<Scale, Refusal>,
) -> Result<(Pips, Scale, bool), Refusal> {
    let spill = m.get("spill_into_generic") == Some(&Value::Bool(true));
    let reds = m.get("reductions").and_then(Value::arr).unwrap_or(&[]);
    let reds = reds
        .iter()
        .map(|r| less(r, super::filter::number))
        .collect::<Result<Vec<_>, _>>()?;
    // A coloured reduction that does not spill lowers coloured mana only
    // (CR 118.7, 601.2f); the engine keeps those in a vector of their own, so
    // one `Reduce` is all of one kind or all of the other (`shape:cost spill`).
    let only = !spill && reds.iter().any(|r| r.colour.is_some());
    if only && reds.iter().any(|r| r.colour.is_none()) {
        return Err(shape("cost spill"));
    }
    let pips: Pips = reds.iter().map(|r| (r.colour, r.each)).collect();
    let mut counts = reds.into_iter().filter_map(|r| r.count);
    let scale = match (counts.next(), counts.next()) {
        (None, _) => Scale::Fixed,
        (Some(n), None) if pips.len() == 1 => scale(n)?,
        _ => return Err(shape("cost amounts")),
    };
    Ok((pips, scale, only))
}

/// What scales a reduction counted by `n` (CR 601.2f, 118.7a): the counters of
/// one kind on the source (CR 122.1), the controller's commander casts (CR
/// 903.8), the objects of a set, the power of the source, or a count of this turn.
fn scale(n: Num) -> Result<Scale, Refusal> {
    match n {
        Num::Count(set) if matches!(*set, ObjSet::Zone { .. }) => Ok(Scale::PerCounted(set)),
        Num::Expr(e) => match *e {
            Expr::CountersOn(Some(k), ObjRef::Source) => Ok(Scale::PerSourceCounter(k)),
            Expr::PlayerCounters(k, PlayerSet::One(PlayerRef::You)) => {
                Ok(Scale::PerPlayerCounter(k))
            }
            Expr::CommanderCasts(PlayerRef::You) => Ok(Scale::PerCommanderCast),
            // CR 208.1, 500.4, 702.179f: the power of the source or its host, the seat's
            // speed, or a count of this turn.
            e @ (Expr::Of(Prop::Power, ObjRef::Source | ObjRef::AttachedToSource)
            | Expr::Speed(PlayerRef::You)
            | Expr::TurnHistory(..)
            | Expr::Sub(..)) => Ok(Scale::Number(super::enter::sums::opponents(Num::Expr(
                Box::new(e),
            )))),
            _ => Err(shape("cost amount")),
        },
        _ => Err(shape("cost amount")),
    }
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

/// The spell filter of a `SpellCost` rule. Of a `granted` rule only spells that target "this",
/// the grantee, are read (CR 113.10b).
fn spells_of(v: &Value, granted: bool) -> Result<Filter, Refusal> {
    let f = filter(v)?;
    let this = Filter::SameObject(ObjRef::Source);
    let ok = match &f {
        Filter::HasTargetMatching(t) => !granted || **t == this,
        _ => !granted,
    };
    ok.then_some(f).ok_or_else(|| shape("spell targets set"))
}

fn lower(rule: &Value, affected: &Value) -> Result<Ability, Refusal> {
    lower_with(rule, affected, false)
}

fn lower_with(rule: &Value, affected: &Value, granted: bool) -> Result<Ability, Refusal> {
    if rule
        .get("floor")
        .is_some_and(|v| !super::statics::is_inert(v))
    {
        return Err(shape("cost floor"));
    }
    let m = rule.get("modifier").unwrap_or(&Value::Null);
    let (mk, body) = only(m).ok_or_else(|| shape("cost modifier"))?;
    let increase = mk == "Increase";
    let who = who(affected)?;
    let (pips, scale, coloured_only) = if increase {
        (increases(body)?, Scale::Fixed, false)
    } else {
        reductions(body, scale)?
    };
    // The count is the controller's: "you" is the one caster it reads.
    let yours = matches!(
        scale,
        Scale::PerCommanderCast
            | Scale::PerCounted(_)
            | Scale::PerPlayerCounter(_)
            | Scale::Number(_)
    );
    if yours && who != Who::You {
        return Err(shape("cost players"));
    }
    let spells = super::cast_filter::with_caster_is_you(who == Who::You, || {
        spells_of(rule.get("spells").unwrap_or(&Value::Null), granted)
    })?;
    Ok(Ability::CostMod(Box::new(CostMod {
        of: Priced::Spells,
        who,
        spells,
        pips,
        increase,
        scale,
        coloured_only,
        cond: None,
    })))
}

/// A change of the cost of the controller's next spell of a kind (CR 601.2f, 611.2a): `n` says whose, which
/// and whether this turn, `less` what it takes off, a number that is found as the effect is made (CR 608.2h).
fn next_less(
    (player, spells, turn): (Option<&Value>, &Value, Option<&Value>),
    (pips, scale, coloured_only): (Pips, Scale, bool),
) -> Result<Effect, Refusal> {
    if player.and_then(kind) != Some("AbilityController") {
        return Err(shape("next spell of another player"));
    }
    // No card of the pool says it with no end to it.
    if turn != Some(&Value::Bool(true)) {
        return Err(shape("next spell of any turn"));
    }
    let spells = super::cast_filter::with_caster_is_you(true, || filter(spells))?;
    let ability = Ability::CostMod(Box::new(CostMod {
        of: Priced::Spells,
        who: Who::You,
        spells,
        pips,
        increase: false,
        scale,
        coloured_only,
        cond: None,
    }));
    Ok(Effect::SeatAbility(Box::new(SeatAbility {
        seat: PlayerRef::You,
        ability,
        until: Duration::EndOfTurn,
        next_spell: true,
    })))
}

/// The card type of a `GrantAbility(Mechanic(Affinity, CardType(t)))` change, or `None`.
fn next_affinity(c: &Value) -> Option<Result<gx_ir::filter::CardType, Refusal>> {
    if kind(c) != Some("GrantAbility") || kind(args(c)) != Some("Mechanic") {
        return None;
    }
    let m = args(args(c));
    if m.get("mechanic").and_then(Value::str) != Some("Affinity") {
        return None;
    }
    if ["amount", "cost"]
        .iter()
        .any(|k| !matches!(m.get(k), None | Some(Value::Null)))
    {
        return Some(Err(shape("granted affinity args")));
    }
    let of = m.get("filter").unwrap_or(&Value::Null);
    Some(match kind(of) {
        Some("CardType") => match filter(of) {
            Ok(Filter::Type(t)) => Ok(t),
            Ok(_) => Err(shape("granted affinity for")),
            Err(e) => Err(e),
        },
        _ => Err(shape("granted affinity for")),
    })
}

/// `ChangeSpell` of the next spell a player casts, whose one change is a reduction of its cost
/// or affinity for a card type ([`next_less`], CR 601.2f, 611.2a, 702.41a), or `None`.
pub(super) fn next_spell(a: &Value) -> Option<Result<Effect, Refusal>> {
    let n = a.get("subject")?.get("Next")?;
    let [c] = a.get("changes")?.arr()? else {
        return None;
    };
    let less = if let Some(m) = args(c)
        .get("Reduce")
        .filter(|_| kind(c) == Some("SpellCost"))
    {
        reductions(m, |n| Ok(Scale::Number(n)))
    } else {
        let t = next_affinity(c)?;
        t.map(|t| (vec![(None, 1)], Scale::PerControlled(t), false))
    };
    if n.get("from_hand") != Some(&Value::Bool(false)) {
        return Some(Err(shape("next spell from hand")));
    }
    let spells = n.get("spells").unwrap_or(&Value::Null);
    let of = (n.get("player"), spells, n.get("this_turn"));
    Some(less.and_then(|less| next_less(of, less)))
}

/// `EffectOn` of each spell the controller casts this turn, whose one effect takes `{N}` off its
/// cost (CR 601.2f, 611.2a), or `None`.
pub(super) fn each_spell_less(a: &Value) -> Option<Result<Effect, Refusal>> {
    let each = a.get("subject")?.get("EachSpell")?;
    let [term] = a.get("effects")?.arr()? else {
        return None;
    };
    let t = args(term);
    let said = |k: &str| t.get(k).and_then(Value::str);
    if (said("family"), said("form")) != (Some("SpellEffect"), Some("DecreaseManaCost")) {
        return None;
    }
    if a.get("until").and_then(Value::str) != Some("EndOfTurn") {
        return Some(Err(shape("effect on an object duration")));
    }
    let [sym] = t.get("operands")?.arr()? else {
        return Some(Err(shape("each spell cost")));
    };
    let s = args(sym);
    let generic = kind(sym) == Some("Term")
        && s.get("family").and_then(Value::str) == Some("CostReductionSymbol")
        && s.get("form").and_then(Value::str) == Some("CostReduceGeneric");
    let n = generic
        .then(|| s.get("operands")?.arr())
        .flatten()
        .and_then(|xs| match xs {
            [v] if kind(v) == Some("Integer") => args(v).int().and_then(|i| u8::try_from(i).ok()),
            _ => None,
        });
    let Some(n) = n.filter(|&n| n > 0) else {
        return Some(Err(shape("each spell cost")));
    };
    let spells = if is_cast_by_you(each) {
        Ok(Filter::Any)
    } else if kind(each) == Some("AllOf") {
        let parts = args(each).arr().unwrap_or(&[]);
        if parts.iter().filter(|p| is_cast_by_you(p)).count() != 1 {
            return Some(Err(shape("each spell cost")));
        }
        parts
            .iter()
            .filter(|p| !is_cast_by_you(p))
            .map(filter)
            .collect::<Result<Vec<_>, _>>()
            .map(|mut v| match v.len() {
                1 => v.pop().unwrap_or(Filter::Any),
                _ => Filter::AllOf(v),
            })
    } else {
        return Some(Err(shape("each spell cost")));
    };
    Some(spells.map(|spells| {
        Effect::SeatAbility(Box::new(SeatAbility {
            seat: PlayerRef::You,
            ability: Ability::CostMod(Box::new(CostMod {
                of: Priced::Spells,
                who: Who::You,
                spells,
                pips: vec![(None, n)],
                increase: false,
                scale: Scale::Fixed,
                coloured_only: false,
                cond: None,
            })),
            until: Duration::EndOfTurn,
            next_spell: false,
        }))
    }))
}

/// `EffectOn` of the next spell a player casts, whose one effect takes {X} off its cost
/// ([`next_less`]), or `None`.
pub(super) fn next_spell_x(a: &Value) -> Option<Result<Effect, Refusal>> {
    let n = a.get("subject")?.get("NextSpell")?;
    let [term] = a.get("effects")?.arr()? else {
        return None;
    };
    let t = args(term);
    let said = |k: &str| t.get(k).and_then(Value::str);
    if kind(term) != Some("Term")
        || (said("family"), said("form")) != (Some("SpellEffect"), Some("DecreaseManaCostX"))
    {
        return None;
    }
    let [list, x] = t.get("operands")?.arr()? else {
        return None;
    };
    let symbol = |s: &Value| {
        let v = args(s);
        kind(s) == Some("Vocabulary")
            && v.get("family").and_then(Value::str) == Some("CostReductionSymbolX")
            && v.get("form").and_then(Value::str) == Some("CostReduceX")
    };
    let one = kind(list) == Some("List") && matches!(args(list).arr(), Some([s]) if symbol(s));
    let null = |k: &str, v: &Value| matches!(v.get(k), None | Some(Value::Null));
    if !one || kind(x) != Some("Number") || !null("from", n) || !null("until", a) {
        return Some(Err(shape("next spell cost")));
    }
    let spells = n.get("spells").unwrap_or(&Value::Null);
    let of = (n.get("caster"), spells, n.get("this_turn"));
    Some(
        super::filter::number(args(x))
            .and_then(|x| next_less(of, (vec![(None, 1)], Scale::Number(x), false))),
    )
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
    if kind(args(c)) != Some("Mechanic") {
        return None;
    }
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
            of: Priced::Spells,
            who: Who::You,
            spells,
            pips: Vec::new(),
            increase: false,
            scale,
            coloured_only: false,
            cond: None,
        })))
    })())
}

/// `PlayerRule::SpellsHaveAbilities` granting convoke, improvise, or delve to
/// matching spells (CR 702.51a, 702.66a, 702.126a): lowers to the same
/// `CostMod` grant representation as `granted_tap_pay`.
fn granted_spell_abilities(x: &Value) -> Option<Result<Ability, Refusal>> {
    let affected = x.get("affected")?.get("Players")?;
    let [c] = x.get("changes")?.arr()? else {
        return None;
    };
    if kind(c) != Some("PlayerRule") {
        return None;
    }
    let ("SpellsHaveAbilities", body) = only(args(c))? else {
        return None;
    };
    let list = body.get("abilities")?;
    let [term] = args(list).arr().filter(|_| kind(list) == Some("List"))? else {
        return None;
    };
    let t = args(term);
    if kind(term) != Some("Term")
        || t.get("family").and_then(Value::str) != Some("SpellEffect")
        || !t
            .get("operands")
            .and_then(Value::arr)
            .is_some_and(|a| a.is_empty())
    {
        return None;
    }
    let scale = match t.get("form").and_then(Value::str)? {
        "Convoke" => Scale::GrantConvoke,
        "Improvise" => Scale::GrantImprovise,
        "Delve" => Scale::GrantDelve,
        _ => return None,
    };
    Some((|| {
        super::statics::check_keys(x, &["kind", "affected", "changes"])?;
        super::statics::check_keys(body, &["abilities", "from", "nth_each_turn", "spells"])?;
        if !matches!(body.get("from"), None | Some(Value::Null))
            || !matches!(body.get("nth_each_turn"), None | Some(Value::Null))
        {
            return Err(shape("granted spell abilities"));
        }
        let who = who(affected)?;
        let spells = super::cast_filter::with_caster_is_you(who == Who::You, || {
            filter(body.get("spells").unwrap_or(&Value::Null))
        })?;
        Ok(Ability::CostMod(Box::new(CostMod {
            of: Priced::Spells,
            who,
            spells,
            pips: Vec::new(),
            increase: false,
            scale,
            coloured_only: false,
            cond: None,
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
        of: Priced::Spells,
        who: Who::You,
        spells,
        pips: vec![(None, 1)],
        increase: false,
        scale: Scale::PerControlled(t),
        coloured_only: false,
        cond: None,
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
    let spells = rule.get("spells")?;
    if kind(spells) != Some("TargetsAny") || kind(args(spells)) != Some("Objects") {
        return None;
    }
    let affected = inner.get("affected")?.get("Players")?;
    Some((|| {
        super::statics::check_keys(x, &["kind", "affected", "changes"])?;
        super::statics::check_keys(inner, &["kind", "affected", "changes"])?;
        if kind(inner) != Some("Ordinary") {
            return Err(shape("cost granted static"));
        }
        let scope = set(objs)?;
        if !matches!(
            &scope,
            ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                ..
            }
        ) {
            return Err(shape("spell targets set"));
        }
        let given = lower_with(rule, affected, true)?;
        Ok(Ability::Static(StaticAbility {
            scope: Scope::Objects(scope),
            changes: vec![Change::GrantAbility(Box::new(given))],
            cond: None,
        }))
    })())
}

/// The ability a `Static` ability's arguments `x` lower to when it changes
/// spell costs, or `None` for today's path (`super::statics::ability`).
pub fn ability(x: &Value) -> Option<Result<Ability, Refusal>> {
    if kind(x) != Some("Ordinary") {
        return None;
    }
    if let Some(r) = granted_affinity(x)
        .or_else(|| granted_spell_abilities(x))
        .or_else(|| granted_targeting(x))
    {
        return Some(r);
    }
    let changes = x.get("changes").and_then(Value::arr)?;
    if !changes.iter().all(changes_a_cost) {
        return None;
    }
    let affected = x.get("affected").and_then(|a| a.get("Players"))?;
    // The static is this family's: a key it does not read refuses, never
    // drops (TC1-I363). Its own list, so a key `statics` learns to read
    // still refuses here until this family lowers it too.
    if let Err(e) = super::statics::check_keys(x, &["kind", "affected", "changes"]) {
        return Some(Err(e));
    }
    Some(match changes {
        [one] => match (spell_cost(one), abilities::rule(one)) {
            (Some(rule), _) => lower(rule, affected),
            (_, Some(rule)) => abilities::lower(rule, affected),
            _ => Err(shape("cost changes")),
        },
        _ => Err(shape("cost changes")),
    })
}

/// Whether the change `c` is one of what spells or abilities cost.
pub(super) fn changes_a_cost(c: &Value) -> bool {
    spell_cost(c).is_some() || abilities::rule(c).is_some()
}
