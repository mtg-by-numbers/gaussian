//! `gx-compile::effects::seat`: a static ability about players that an effect gives a player for a
//! time (`Effect::SeatAbility`; CR 611.2a, 611.2c).
//!
//! "Your opponents can't cast spells this turn" changes no object, so it locks no set: it is asked
//! whenever a spell would be cast, until the effect ends. The ability is compiled by the owner of the
//! printed one (`crate::player_rule`, `crate::costred`) to a row among the statics the card gives, and
//! the effect is a record of no object whose one part names that row; the readers of a permanent's
//! rules read the record's after them (`gx-core` `control::player_rules::seat_statics`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md) ("Player rules").

use super::EffectPart;
use crate::filter::{Refusal, Subtypes};
use crate::layout::granted::{Granted, push_static};
use crate::routine::Text;
use crate::statics::{Op, StaticRow};
use gx_ir::ability::{Ability, Repl};
use gx_ir::costred::Scale;
use gx_ir::effect::{Effect, SeatAbility};
use gx_ir::statics::Scope;
use gx_prog::player_rule::{kind, ward};

/// The ability of `x` in two: the events that it says can't happen to the players ("can't gain life", CR
/// 101.2, 119.7), and what else it says. The engine asks no static for the first, so
/// `crate::routine::made::event_ban` makes its rows; the second is a part of the effect record.
pub(crate) fn split(x: &SeatAbility) -> (Option<SeatAbility>, Option<SeatAbility>) {
    use gx_ir::change::Change;
    let event = |c: &Change| {
        matches!(
            c,
            Change::NoLifeGain | Change::NoLifeLoss | Change::NoDraws(0)
        )
    };
    let Ability::Static(s) = &x.ability else {
        return (None, Some(x.clone()));
    };
    if !matches!(s.scope, Scope::Players(_)) {
        return (None, Some(x.clone()));
    }
    let (events, rest): (Vec<_>, Vec<_>) = s.changes.iter().cloned().partition(event);
    let with = |changes: Vec<Change>| {
        (!changes.is_empty()).then(|| SeatAbility {
            ability: Ability::Static(gx_ir::statics::StaticAbility {
                changes,
                ..s.clone()
            }),
            ..x.clone()
        })
    };
    (with(events), with(rest))
}

/// The ability that `e` gives a player as a part of its effect record ([`split`]).
pub(super) fn given(e: &Effect) -> Option<SeatAbility> {
    match e {
        Effect::SeatAbility(x) => split(x).1,
        _ => None,
    }
}

/// Whether the static says only that its controller chooses how creatures block (CR 509.1a).
fn decides_blocks(s: &gx_ir::statics::StaticAbility) -> bool {
    use gx_ir::change::Change;
    let rule = |c: &Change| matches!(c, Change::Rule(r) if **r == gx_ir::rule::Rule::DecidesBlocks);
    let you = gx_ir::filter::PlayerSet::One(gx_ir::filter::PlayerRef::You);
    s.cond.is_none() && matches!(&s.changes[..], [c] if rule(c)) && s.scope == Scope::Players(you)
}

/// The row of the ability `a`, by the owner of the printed one.
fn row(a: &Ability, st: &Subtypes) -> Result<StaticRow, Refusal> {
    let mut face = crate::layout::Row::default();
    match a {
        Ability::Replacement(Repl::CantCast { who, spells }) => {
            crate::player_rule::ban((*who, spells), None, st, &mut face)?;
        }
        // CR 509.1a: read among the effects alone, so a printed one has no place.
        Ability::Static(s) if decides_blocks(s) => {
            face.player_rules.push(gx_prog::player_rule::PlayerRule {
                kind: kind::DECIDES_BLOCKS,
                ..gx_prog::player_rule::PlayerRule::NONE
            });
        }
        Ability::Static(s) => {
            crate::player_rule::row(s, st, &mut face.player_rules)?;
        }
        // CR 608.2h, 611.2d: a number is found once, as the effect is made; a row counts it anew.
        Ability::CostMod(m) if m.scale == Scale::Fixed => {
            crate::costred::row(m, st, &mut face.cost_mods)?;
        }
        _ => return Err("engine:seat ability".into()),
    }
    let rules = &face.player_rules;
    // A use each turn is written on the permanent that has the rule (CR 514.2), which an effect is not.
    let known = |r: &gx_prog::player_rule::PlayerRule| match r.kind {
        _ if r.what() == kind::CANT_CAST => true,
        kind::HAND_SIZE | kind::CANT_PLAY_LANDS | kind::RETAIN_MANA | kind::DECIDES_BLOCKS => true,
        // Hexproof is a row of the turn (`crate::routine::turn_rule`).
        kind::HEXPROOF => r.n == ward::SHROUD || r.n == ward::PROTECTION,
        kind::DAMAGE_FLOOR => gx_prog::player_rule::gate::index(r.n).is_none(),
        kind::EXTRA_LANDS | kind::PLAY_FROM_TOP | kind::PLAY_LANDS_FROM_GRAVE => true,
        kind::PLAY_LIMITED => r.n & gx_prog::player_rule::limited::ANY_NUMBER != 0,
        _ => false,
    };
    if !rules.iter().all(known) || rules.is_empty() == face.cost_mods.mods.is_empty() {
        return Err("engine:seat ability".into());
    }
    // A tally the row counts would be a watch of the face, which a given ability has not.
    if !face.cost_mods.watches.is_empty() || face.cost_mods.mods.iter().any(|m| m.nth != 0) {
        return Err("engine:seat ability tally".into());
    }
    Ok(StaticRow {
        player_rules: face.player_rules,
        cost_mods: face.cost_mods.mods,
        ..StaticRow::default()
    })
}

/// The one part of the effect's record: the row it names, appended to the statics the card gives.
pub(super) fn part(
    x: &SeatAbility,
    chooses: bool,
    st: &Subtypes,
    granted: &mut Vec<Granted>,
) -> Result<EffectPart, Refusal> {
    let r = row(&x.ability, st)?;
    // The effect would have to keep the choice of this resolution, which goes with its object
    // (CR 608.2c, 611.2a).
    if chooses
        && (r.cost_mods.iter().any(|m| m.filter.reads_chosen())
            || r.player_rules.iter().any(|p| p.filter.reads_chosen()))
    {
        return Err(crate::filter::CHOSEN_SITE.into());
    }
    let k = push_static(r, granted)?;
    Ok(EffectPart::new(Op::SeatStatic(k), false))
}

/// `ADD_EFFECT` of no object, its operand the player who has the ability.
pub(crate) fn line(x: &SeatAbility, t: &mut Text<'_>) -> Result<(), Refusal> {
    let seat = crate::routine::player(&x.seat, t)?;
    let a = super::next_part(t)? as u16 | super::LIVE_SCOPE;
    let dur = super::live::dur_code(x.until)?;
    t.lines.push(format!("ADD_EFFECT #{a}, {seat}, #{dur}"));
    Ok(())
}
