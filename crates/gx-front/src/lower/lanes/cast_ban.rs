//! `gx-front::lower::lanes::cast_ban`: the lowering of "[a player] can't cast
//! [some] spells" on a permanent (CR 101.2, 601.3; #6808, first form). One
//! `Ordinary` static whose subject is its controller, that player's opponents
//! or every player, and whose one change prohibits `CastSpell` with a filter
//! over card types, colours and a fixed mana value. It is [`Repl::CantCast`].
//!
//! A `from` zone, a condition, a limit, any other filter and any other subject
//! are not this form: the lane answers `None` and [`exempt`] is false, so the
//! ability keeps its refusal by `PlayerAction::CastSpell`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{args, filter, kind};
use gx_ir::ability::{Ability, Repl};
use gx_ir::filter::{Filter, PlayerRef, PlayerSet, Prop};

/// The parser kinds this lane lowers everywhere: none. The one it lowers in
/// its own form only is [`exempt`]'s.
pub const KINDS: &[&str] = &[];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The players a ban binds: "you", "your opponents" or "each player".
fn who(p: &Value) -> Option<PlayerSet> {
    let you = || kind(args(p)) == Some("AbilityController");
    match kind(p)? {
        "One" if you() => Some(PlayerSet::One(PlayerRef::You)),
        "OpponentsOf" if you() => Some(PlayerSet::Opponents(PlayerRef::You)),
        "All" => Some(PlayerSet::All),
        _ => None,
    }
}

/// Whether `f` names spells by card type, colour and fixed mana value alone.
fn plain(f: &Filter) -> bool {
    match f {
        Filter::AllOf(xs) | Filter::AnyOf(xs) => !xs.is_empty() && xs.iter().all(plain),
        Filter::Not(x) => plain(x),
        Filter::Type(_) | Filter::Colour(_) | Filter::Colourless | Filter::Multicoloured => true,
        Filter::Compare(Prop::ManaValue, _, v) => matches!(v, gx_ir::value::Value::Fixed(_)),
        _ => false,
    }
}

/// The one key of `v` and its value.
fn only(v: &Value) -> Option<(&str, &Value)> {
    match v.obj()? {
        [(k, x)] => Some((k, x)),
        _ => None,
    }
}

/// The ban `a` states, when it is this lane's form.
fn form(a: &Value) -> Option<Repl> {
    if kind(a) != Some("Static") {
        return None;
    }
    let s = args(a);
    if s.obj()?.len() != 3 || kind(s) != Some("Ordinary") {
        return None;
    }
    let ("Players", players) = only(s.get("affected")?)? else {
        return None;
    };
    let [change] = s.get("changes")?.arr()? else {
        return None;
    };
    if kind(change) != Some("PlayerRule") {
        return None;
    }
    let ("Prohibit", act) = only(args(change))? else {
        return None;
    };
    let ("CastSpell", cast) = only(act)? else {
        return None;
    };
    if cast.obj()?.len() != 2 || !cast.get("from")?.is_null() {
        return None;
    }
    let spells = filter::filter(cast.get("filter")?).ok().filter(plain)?;
    Some(Repl::CantCast {
        who: who(players)?,
        spells,
    })
}

fn ability(a: &Value) -> Answer<Ability> {
    form(a).map(|r| Ok(Ability::Replacement(r)))
}

/// `PlayerAction::CastSpell` is lowered inside this lane's form only.
fn exempt(a: &Value, k: &str) -> bool {
    k == "PlayerAction::CastSpell" && form(a).is_some()
}
