//! `gx-front::lower::player_rule::ban`: "[a player] can't cast [some] spells" on
//! a permanent (CR 101.2, 601.3; #6808), lowered to [`Repl::CantCast`] (plain
//! filters, `CastOutside("Hand")`, passive `ObjectAction::Cast`), optionally
//! under [`Repl::When`] (turn/combat windows and per-turn limits).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use crate::json::Value;
use crate::lower::{Refusal, args, filter, kind, shape};
use gx_ir::ability::Repl;
use gx_ir::arith::{Expr, History};
use gx_ir::filter::{
    CardType, ChosenQuality, Filter, KeywordFamily, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop,
    SetProp, Zone,
};
use gx_ir::flow::Cond;
use gx_ir::rule::Activated;
use gx_ir::value::{Cmp, Value as IrVal};

fn tagged<'a>(v: &'a Value, n: usize, k: &str) -> Option<&'a Value> {
    (v.obj()?.len() == n && kind(v) == Some(k)).then(|| args(v))
}

fn only(v: &Value) -> Option<(&str, &Value)> {
    match v.obj()? {
        [(k, x)] => Some((k, x)),
        _ => None,
    }
}

fn when(cond: Cond, repl: Repl) -> Repl {
    Repl::When {
        cond: Box::new(cond),
        repl: Box::new(repl),
    }
}

fn plain(f: &Filter) -> bool {
    match f {
        Filter::AllOf(xs) | Filter::AnyOf(xs) => !xs.is_empty() && xs.iter().all(plain),
        Filter::Not(x) => plain(x),
        Filter::Type(_) | Filter::Colour(_) | Filter::Colourless | Filter::Multicoloured => true,
        Filter::Compare(Prop::ManaValue, _, v) => matches!(v, IrVal::Fixed(_)),
        Filter::Parity(Prop::ManaValue, _) => true,
        // CR 607.2, 201.2, 105.1: what the permanent's controller chose for it as it entered.
        Filter::ChosenName
        | Filter::ChosenColour
        | Filter::ChosenQuality(ChosenQuality::CardType | ChosenQuality::Parity) => true,
        // CR 107.3: the spell has {X} in its mana cost.
        Filter::HasFamily(k) => *k == KeywordFamily::HasX,
        _ => false,
    }
}

/// Whether `f` is "with the same name as the exiled card": a card exiled with the permanent (CR 201.2a, 607.2a).
fn named_like_the_exiled(f: &Filter) -> bool {
    let all = Filter::ExiledWith { link: 0 };
    matches!(f, Filter::SharesWithSet(SetProp::Name, set)
        if matches!(&**set, ObjSet::Zone { zone: Zone::Exile, filter, .. } if *filter == all))
}

/// Whether `f` reads what was chosen for the permanent with the ban.
fn reads_choice(f: &Filter) -> bool {
    match f {
        Filter::AllOf(xs) | Filter::AnyOf(xs) => xs.iter().any(reads_choice),
        Filter::Not(x) => reads_choice(x),
        _ => matches!(
            f,
            Filter::ChosenName | Filter::ChosenColour | Filter::ChosenQuality(_)
        ),
    }
}

/// Passive voice: "Creature spells can't be cast" (`Objects(Stack, Spell)` + `Prohibit(Cast)`).
fn passive_ban(s: &Value, objs: &Value) -> Option<Repl> {
    let oa = tagged(objs, 2, "Zone")?;
    let ("Shared", sh) = (oa.obj()?.len() == 3 && oa.get("kind")?.str() == Some("Spell"))
        .then(|| only(oa.get("scope")?))
        .flatten()?
    else {
        return None;
    };
    let [change] = s.get("changes")?.arr()? else {
        return None;
    };
    let ("Prohibit", act) = only(tagged(change, 2, "Rule")?)? else {
        return None;
    };
    let spells = (sh.str() == Some("Stack") && act.str() == Some("Cast"))
        .then(|| filter::filter(oa.get("filter")?).ok())
        .flatten()
        .filter(plain)?;
    Some(Repl::CantCast {
        who: PlayerSet::All,
        spells,
    })
}

/// `LimitPerTurn(CastSpell, 1)` backed by a per-caster turn tally (`EventSubject`).
fn limit_rule(who: PlayerSet, lim: &Value) -> Option<Repl> {
    let ("CastSpell", cast) = (lim.obj()?.len() == 2
        && tagged(lim.get("amount")?, 2, "Constant")?.uint() == Some(1))
    .then(|| only(lim.get("action")?))
    .flatten()?
    else {
        return None;
    };
    let spells = (cast.obj()?.len() == 2 && cast.get("from")?.is_null())
        .then(|| filter::filter(cast.get("filter")?).ok())
        .flatten()?;
    let hist = if spells == Filter::Any {
        History::SpellsCast
    } else if spells == Filter::Not(Box::new(Filter::Type(CardType::Creature))) {
        History::NoncreatureSpellsCast
    } else {
        // CR 601.2i: such a spell that isn't the first of its kind the player casts this turn.
        let first = Filter::Not(Box::new(Filter::NthCast(Box::new(spells.clone()), 1)));
        let spells = Filter::AllOf(vec![spells, first]);
        return Some(Repl::CantCast { who, spells });
    };
    let e = Expr::TurnHistory(PlayerSet::One(PlayerRef::EventSubject), hist);
    let cond = Cond::Compare(IrVal::Expr(Box::new(e)), Cmp::Ge, IrVal::Fixed(1));
    Some(when(cond, Repl::CantCast { who, spells }))
}

fn from_zone(v: &Value) -> Option<Option<Zone>> {
    if v.is_null() {
        return Some(None);
    }
    match only(v)? {
        ("Shared", z) if z.str() == Some("Exile") => Some(Some(Zone::Exile)),
        ("Players", p) if p.obj()?.len() == 2 && tagged(p.get("players")?, 1, "All").is_some() => {
            match p.get("zone")?.str()? {
                "Graveyard" => Some(Some(Zone::Graveyard)),
                "Library" => Some(Some(Zone::Library)),
                _ => None,
            }
        }
        _ => None,
    }
}

fn cast_spell_filter(cast: &Value, allow_any: bool) -> Option<Filter> {
    if cast.obj()?.len() != 2 {
        return None;
    }
    let from = from_zone(cast.get("from")?)?;
    let spells = filter::filter(cast.get("filter")?).ok()?;
    match from {
        None if !allow_any && named_like_the_exiled(&spells) => Some(spells),
        None => (plain(&spells) || (allow_any && spells == Filter::Any)).then_some(spells),
        Some(z) if spells == Filter::Any => Some(Filter::CastFrom(z)),
        Some(z) if plain(&spells) => Some(Filter::AllOf(vec![spells, Filter::CastFrom(z)])),
        Some(_) => None,
    }
}

fn prohibit_cast(change: &Value, allow_any: bool) -> Option<Filter> {
    let ("Prohibit", act) = only(tagged(change, 2, "PlayerRule")?)? else {
        return None;
    };
    let ("CastSpell", cast) = only(act)? else {
        return None;
    };
    cast_spell_filter(cast, allow_any)
}

fn single_rule(who: PlayerSet, change: &Value, allow_any: bool) -> Option<Repl> {
    match only(tagged(change, 2, "PlayerRule")?)? {
        ("Prohibit", act) => match only(act)? {
            ("CastOutside", z) if !allow_any && z.str() == Some("Hand") => Some(Repl::CantCast {
                who,
                spells: Filter::Not(Box::new(Filter::CastFrom(Zone::Hand))),
            }),
            ("CastSpell", cast) => Some(Repl::CantCast {
                who,
                spells: cast_spell_filter(cast, allow_any)?,
            }),
            _ => None,
        },
        ("SpellTiming", st)
            if !allow_any
                && who == PlayerSet::All
                && st.obj()?.len() == 2
                && st.get("timing")?.str() == Some("OwnTurnOnly") =>
        {
            let spells = filter::filter(st.get("spells")?).ok()?;
            (spells == Filter::Any || plain(&spells)).then(|| {
                let c = Cond::Not(Box::new(Cond::ActivePlayerIs(PlayerRef::EventSubject)));
                when(c, Repl::CantCast { who, spells })
            })
        }
        // CR 307.5, 601.3: "only any time they could cast a sorcery".
        ("SpellTiming", st)
            if !allow_any
                && st.obj()?.len() == 2
                && st.get("timing")?.str() == Some("SorceryOnly") =>
        {
            let spells = filter::filter(st.get("spells")?).ok()?;
            (spells == Filter::Any || plain(&spells)).then(|| {
                let c = Cond::Not(Box::new(Cond::SorceryTime(PlayerRef::EventSubject)));
                when(c, Repl::CantCast { who, spells })
            })
        }
        ("LimitPerTurn", lim) if !allow_any => limit_rule(who, lim),
        _ => None,
    }
}

fn static_ban(a: &Value, allow_any: bool) -> Option<Repl> {
    let s = tagged(a, 2, "Static")?;
    if s.obj()?.len() != 3 || kind(s) != Some("Ordinary") {
        return None;
    }
    let players = match only(s.get("affected")?)? {
        ("Objects", objs) if !allow_any => return passive_ban(s, objs),
        ("Players", p) => p,
        _ => return None,
    };
    let changes = s.get("changes")?.arr()?;
    if !allow_any
        && let [change] = changes
        && let Some(r) =
            already_cast_ban(players, change).or_else(|| attacked_you_ban(players, change))
    {
        return Some(r);
    }
    let who = super::bearer(players)?;
    if let [change] = changes {
        return single_rule(who, change, allow_any);
    }
    if allow_any || changes.is_empty() {
        return None;
    }
    let filters = changes
        .iter()
        .map(|c| prohibit_cast(c, false))
        .collect::<Option<Vec<_>>>()?;
    Some(Repl::CantCast {
        who,
        spells: Filter::AnyOf(filters),
    })
}

/// A per-turn cast limit written as a `Matching` over `EventHistory(Cast, Bound, F) >= 1` with
/// `Prohibit(CastSpell(F))` (CR 101.2, 601.2i), lowered like [`limit_rule`].
fn already_cast_ban(players: &Value, change: &Value) -> Option<Repl> {
    crate::fields::attempt(|| {
        let m = tagged(players, 2, "Matching")?;
        let b = m.get("binding")?.int()?;
        let cmp = tagged(m.get("condition")?, 2, "Compare")?;
        let hist = tagged(cmp.get("left")?, 2, "EventHistory")?;
        let test = tagged(cmp.get("test")?, 2, "Compare")?;
        let ge = test.get("comparison")?.str() == Some("GreaterOrEqual")
            && tagged(test.get("value")?, 2, "Constant")?.int() == Some(1);
        let spell = (ge
            && hist.get("measure")?.str() == Some("Occurrences")
            && hist.get("window")?.str() == Some("ThisTurn"))
        .then(|| only(hist.get("event")?))
        .flatten()
        .filter(|(k, _)| *k == "Spell")?
        .1;
        let who = tagged(spell.get("players")?, 2, "One")
            .and_then(|p| tagged(p, 2, "Bound"))
            .and_then(Value::int);
        if spell.get("event")?.str() != Some("Cast") || who != Some(b) {
            return None;
        }
        let hist_f = filter::filter(spell.get("spells")?).ok()?;
        let ban_f = prohibit_cast(change, false)?;
        if hist_f != ban_f {
            return None;
        }
        let first = Filter::Not(Box::new(Filter::NthCast(Box::new(ban_f.clone()), 1)));
        Some(Repl::CantCast {
            who: PlayerSet::All,
            spells: Filter::AllOf(vec![ban_f, first]),
        })
    })
}

/// First arm of [`attacked_you_ban`]: `Matching(b, EventHistory(Attack(by: One(Bound(b)),
/// attackers: Any, defenders: Players(One(AbilityController))), Occurrences, ThisTurn) >= 1)`.
fn attacked_you_arm(v: &Value) -> Option<()> {
    let m = tagged(v, 2, "Matching")?;
    let b = m.get("binding")?.int()?;
    let cmp = tagged(m.get("condition")?, 2, "Compare")?;
    let hist = tagged(cmp.get("left")?, 2, "EventHistory")?;
    let test = tagged(cmp.get("test")?, 2, "Compare")?;
    let ge = test.get("comparison")?.str() == Some("GreaterOrEqual")
        && tagged(test.get("value")?, 2, "Constant")?.int() == Some(1);
    let atk = (ge
        && hist.get("measure")?.str() == Some("Occurrences")
        && hist.get("window")?.str() == Some("ThisTurn"))
    .then(|| only(hist.get("event")?))
    .flatten()
    .filter(|(k, _)| *k == "Attack")?
    .1;
    let by = tagged(atk.get("by")?, 2, "One")
        .and_then(|p| tagged(p, 2, "Bound"))
        .and_then(Value::int);
    let any_atk = atk.get("attackers").and_then(kind) == Some("Any");
    let def_you = only(atk.get("defenders")?)
        .filter(|(k, _)| *k == "Players")
        .and_then(|(_, p)| tagged(p, 2, "One"))
        .and_then(|p| tagged(p, 1, "AbilityController"))
        .is_some();
    (by == Some(b) && any_atk && def_you).then_some(())
}

/// Second arm of [`attacked_you_ban`]: `Matching(b, PlayerDid(Bound(b),
/// AttackedDefender(Planeswalker & ControlledBy(AbilityController)), ThisTurn))`.
fn attacked_walker_arm(v: &Value) -> Option<()> {
    let m = tagged(v, 2, "Matching")?;
    let b = m.get("binding")?.int()?;
    let did = tagged(m.get("condition")?, 2, "PlayerDid")?;
    let by = tagged(did.get("player")?, 2, "Bound").and_then(Value::int);
    if by != Some(b) || did.get("window")?.str() != Some("ThisTurn") {
        return None;
    }
    let ("AttackedDefender", def_f) = only(did.get("event")?)? else {
        return None;
    };
    let want_pw = Filter::AllOf(vec![
        Filter::Type(CardType::Planeswalker),
        Filter::Controller(gx_ir::filter::Relation::You),
    ]);
    (filter::filter(def_f).ok()? == want_pw).then_some(())
}

/// Cast ban binding opponents who attacked the controller or a planeswalker they control this turn
/// (CR 101.2, 508.1, 601.3): `Intersection([OpponentsOf(AbilityController), Union([attacked you,
/// attacked a planeswalker you control])])` with `Prohibit(CastSpell)`.
fn attacked_you_ban(players: &Value, change: &Value) -> Option<Repl> {
    crate::fields::attempt(|| {
        let [opp, union] = tagged(players, 2, "Intersection")?.arr()? else {
            return None;
        };
        tagged(tagged(opp, 2, "OpponentsOf")?, 1, "AbilityController")?;
        let [by_player, by_walker] = tagged(union, 2, "Union")?.arr()? else {
            return None;
        };
        attacked_you_arm(by_player)?;
        attacked_walker_arm(by_walker)?;
        let spells = prohibit_cast(change, true)?;
        Some(when(
            Cond::PlayerAttackedYou { walkers: true },
            Repl::CantCast {
                who: PlayerSet::Opponents(PlayerRef::You),
                spells,
            },
        ))
    })
}

/// The ban on casting that the change `c` of an effect about `who` is (CR 101.2, 611.2a): on any
/// spell, or on those a printed ban names. Never one with a condition.
pub(super) fn change(who: PlayerSet, c: &Value) -> Option<Repl> {
    single_rule(who, c, true)
        .or_else(|| single_rule(who, c, false))
        // CR 607.2: a choice belongs to a permanent, and an effect has none that keeps it; the name
        // chosen in the same resolution is one the effect itself keeps.
        .filter(|r| {
            let own = |f: &Filter| {
                *f == Filter::ChosenName || !reads_choice(f) && !named_like_the_exiled(f)
            };
            matches!(r, Repl::CantCast { spells, .. } if own(spells))
        })
        .or_else(|| kept(c).map(|spells| Repl::CantCast { who, spells }))
}

/// The spells of a ban about something the effect finds once, as it is made (CR 608.2h, 611.2d): the
/// name of a target, or the mana value of the spell its trigger is about.
fn kept(c: &Value) -> Option<Filter> {
    let ("Prohibit", act) = only(tagged(c, 2, "PlayerRule")?)? else {
        return None;
    };
    let ("CastSpell", cast) = only(act)? else {
        return None;
    };
    let f =
        (cast.obj()?.len() == 2 && cast.get("from")?.is_null()).then(|| cast.get("filter"))??;
    if let Some(s) = tagged(f, 2, "Shares") {
        // CR 603.2: "that spell's mana value", in a cast trigger's body.
        let spell =
            kind(s.get("with")?) == Some("EventSubject") && crate::lower::evsubj::in_cast_body();
        let values = s.obj()?.len() == 2 && s.get("property")?.str() == Some("ManaValues");
        return (values && spell).then(|| {
            let value = Expr::Of(Prop::ManaValue, ObjRef::EventSubject);
            Filter::Compare(Prop::ManaValue, Cmp::Eq, IrVal::Expr(Box::new(value)))
        });
    }
    tagged(f, 2, "SharesNameWith")?;
    let spells = filter::filter(f).ok()?;
    matches!(spells, Filter::SharesNameWith(ObjRef::Target(_))).then_some(spells)
}

/// The ban `a` is, alone or under a condition on the turn.
pub(super) fn form(a: &Value) -> Option<Repl> {
    if let Some(c) = tagged(a, 2, "Conditional") {
        let [inner] = (c.obj()?.len() == 3 && c.get("otherwise")?.arr()?.is_empty())
            .then(|| c.get("then")?.arr())
            .flatten()?
        else {
            return None;
        };
        let cond = c.get("condition")?;
        let ir = if tagged(cond, 2, "PlayerIsActive")
            .and_then(|x| tagged(x, 1, "AbilityController"))
            .is_some()
        {
            Cond::ActivePlayerIs(PlayerRef::You)
        } else if tagged(cond, 2, "Window").and_then(Value::str) == Some("Combat") {
            Cond::DuringCombat
        } else {
            return None;
        };
        return static_ban(inner, true).map(|r| when(ir, r));
    }
    static_ban(a, false)
}

/// The abilities a `Prohibit` of `Activate` is about (CR 602.5) and what their sources are: "unless
/// they're mana abilities" or "loyalty abilities", said of the sources one `Of` names, or cycling. A ban that would
/// stop mana abilities too refuses: no payment asks it.
pub(in crate::lower) fn activated(v: &Value) -> Result<(Activated, Filter), Refusal> {
    if v.str() == Some("Cycling") {
        return Ok((Activated::Cycling, Filter::Any));
    }
    let one = [v.clone()];
    let terms = match only(v) {
        Some(("All", all)) => all.arr().unwrap_or_default(),
        _ => &one,
    };
    let (mut which, mut of) = (None, None);
    for t in terms {
        activated_term(t, &mut which, &mut of)?;
    }
    let which = which.ok_or_else(|| shape("activation ban of mana abilities"))?;
    Ok((which, of.unwrap_or(Filter::Any)))
}

fn activated_term(
    t: &Value,
    which: &mut Option<Activated>,
    of: &mut Option<Filter>,
) -> Result<(), Refusal> {
    match only(t) {
        // CR 605.1a, 606.1: "that aren't mana abilities or loyalty abilities".
        Some(("Not", x))
            if *which == Some(Activated::NotMana)
                && only(x).is_some_and(|(k, l)| k == "Is" && l.str() == Some("Loyalty")) =>
        {
            *which = Some(Activated::NotManaOrLoyalty);
        }
        Some(("Not", x)) if x.str() == Some("Mana") && which.is_none() => {
            *which = Some(Activated::NotMana);
        }
        Some(("Is", x)) if x.str() == Some("Loyalty") && which.is_none() => {
            *which = Some(Activated::Loyalty);
        }
        Some(("Is", x))
            if only(x).is_some_and(|(k, v)| k == "Keyword" && v.str() == Some("PowerUp"))
                && which.is_none() =>
        {
            *which = Some(Activated::PowerUp);
        }
        Some(("Of", f)) if of.is_none() => *of = Some(filter::filter(f)?),
        _ => return Err(shape("activation ban")),
    }
    Ok(())
}
