//! `gx-front::lower::lanes::cast_ban`: "[a player] can't cast [some] spells" on
//! a permanent (CR 101.2, 601.3; #6808), lowered to [`Repl::CantCast`] (plain
//! filters, `CastOutside("Hand")`, passive `ObjectAction::Cast`), optionally
//! under [`Repl::When`] (turn/combat windows and per-turn limits).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{args, filter, kind};
use gx_ir::ability::{Ability, Repl};
use gx_ir::arith::{Expr, History};
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as IrVal};

/// The parser kinds this lane lowers everywhere: none; [`exempt`] scopes them.
pub const KINDS: &[&str] = &[];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    exempt: Some(exempt),
    ..Hooks::NONE
};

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

fn who(p: &Value) -> Option<PlayerSet> {
    let you = |k| {
        tagged(p, 2, k)
            .and_then(|a| tagged(a, 1, "AbilityController"))
            .is_some()
    };
    if you("One") {
        Some(PlayerSet::One(PlayerRef::You))
    } else if you("OpponentsOf") {
        Some(PlayerSet::Opponents(PlayerRef::You))
    } else if tagged(p, 1, "All").is_some() {
        Some(PlayerSet::All)
    } else {
        None
    }
}

fn plain(f: &Filter) -> bool {
    match f {
        Filter::AllOf(xs) | Filter::AnyOf(xs) => !xs.is_empty() && xs.iter().all(plain),
        Filter::Not(x) => plain(x),
        Filter::Type(_) | Filter::Colour(_) | Filter::Colourless | Filter::Multicoloured => true,
        Filter::Compare(Prop::ManaValue, _, v) => matches!(v, IrVal::Fixed(_)),
        _ => false,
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
        return None;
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
        ("Players", p)
            if p.obj()?.len() == 2 && tagged(p.get("players")?, 1, "All").is_some() =>
        {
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
            ("CastSpell", cast) => {
                Some(Repl::CantCast { who, spells: cast_spell_filter(cast, allow_any)? })
            }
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
    let who = who(players)?;
    let changes = s.get("changes")?.arr()?;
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

fn form(a: &Value) -> Option<Repl> {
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

fn ability(a: &Value) -> Answer<Ability> {
    form(a).map(|r| Ok(Ability::Replacement(r)))
}

fn exempt(a: &Value, k: &str) -> bool {
    matches!(
        k,
        "PlayerAction::CastSpell"
            | "PlayerAction::CastOutside"
            | "TurnWindow::Combat"
            | "SpellTiming::OwnTurnOnly"
            | "ObjectAction::Cast"
            | "PlayerRule::LimitPerTurn"
    ) && form(a).is_some()
}
