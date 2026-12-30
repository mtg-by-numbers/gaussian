//! `gx-compile::combat::gated`: combat rules that hold only under a condition of the game ("as long
//! as you're the monarch, this can block an additional creature"; CR 611.3a, 509.1b, 509.1c).
//!
//! The check of such a rule holds the place of its condition in the face's `repl_conds`
//! ([`Check::with_cond`](gx_prog::combat::Check::with_cond)), and `gx-core` asks it as the attackers
//! or the blockers are declared, with the values of that moment. The conditions a check flag serves
//! (its source is untapped, attacks, attacks alone; [`by_flag`]) keep the flag. A static that also
//! changes characteristics is two: its checks here, the rest a static of the layers under the same
//! condition.
//!
//! | Condition | Row |
//! |---|---|
//! | the defending player controls `n` of a kind (CR 506.2, 508.5) | a count of that player's permanents |
//! | the defending player has `n` counters, or controls the most of a kind | [`cond::DEFENDER_COUNTERS`], [`cond::DEFENDER_UNBEATEN`] |
//! | cards in your graveyard, you are the monarch, the host is so, its opposite | `replace::turn::repl_cond` |
//! | the source is so, you control `n`, your life | [`crate::player_rule::seat_cond`] |
//!
//! "Can't be blocked" is a part of the layers unless its condition asks whom its source attacks or
//! how large a creature is, which the layers don't know in time (CR 613.4, 613.8): then it is the
//! check that no creature can block it.
//!
//! A tax takes no condition (all its bytes are mana), and a condition that is no row refuses.

use crate::filter::{self, Refusal, Site, Subtypes, fills};
use crate::layout::Row;
use crate::rule::Kind;
use gx_ir::arith::{DistinctProp, Expr};
use gx_ir::change::Change;
use gx_ir::filter::{
    Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, SeatDesignation, Zone,
};
use gx_ir::flow::Cond as IrCond;
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope, StaticAbility, StaticCond};
use gx_ir::value::{Cmp, Value};
use gx_prog::spell::{Cond, cond};

/// Compiles the combat rules of `s` that hold under a condition into checks of `row`, and gives the
/// static without them; `None` for a static that has none.
pub(crate) fn checks(
    s: &StaticAbility,
    st: &Subtypes,
    row: &mut Row,
) -> Result<Option<StaticAbility>, Refusal> {
    let Some(c) = s.cond.as_ref().filter(|c| !by_flag(c)) else {
        return Ok(None);
    };
    let rule = |x: &Change| match x {
        Change::Rule(r) => as_check(r, c),
        _ => None,
    };
    let rules: Vec<Rule> = s.changes.iter().filter_map(rule).collect();
    if rules.is_empty() {
        return Ok(None);
    }
    if of_defender(c) && s.scope != Scope::This {
        // Each creature of a set has a defending player of its own (CR 508.5a).
        return Err("engine:defending player condition scope".to_owned());
    }
    let free = StaticAbility {
        cond: None,
        changes: rules
            .into_iter()
            .map(|r| Change::Rule(Box::new(r)))
            .collect(),
        ..s.clone()
    };
    let from = row.combat.len();
    let parts = crate::statics::row(&free, st, &mut row.combat)?.parts;
    let at = gx_prog::player_rule::gate::with(0, row.repl_conds.len())
        .ok_or("engine:conditional replacement rows")?;
    if !parts.is_empty() {
        return Err("engine:combat condition part".to_owned());
    }
    for check in row.combat.iter_mut().skip(from) {
        *check = check.with_cond(at).ok_or("engine:combat tax condition")?;
    }
    let cond = condition(c, st)?;
    row.repl_conds.push((cond, crate::replace::filter::YOU));
    Ok(Some(StaticAbility {
        changes: { s.changes.iter() }
            .filter(|x| rule(x).is_none())
            .cloned()
            .collect(),
        ..s.clone()
    }))
}

/// Whether a check flag serves the condition `c` ([`gx_prog::combat::flags`]).
fn by_flag(c: &StaticCond) -> bool {
    matches!(
        c,
        StaticCond::SourceUntapped | StaticCond::SourceAttacking | StaticCond::EnduringStory
    ) || super::alone_cond(c)
}

/// The rule `r` under the condition `c` as a rule that compiles to a check; `None` for one that
/// stays with the layers.
fn as_check(r: &Rule, c: &StaticCond) -> Option<Rule> {
    match crate::rule::kind(r) {
        Kind::Blocker | Kind::Lure | Kind::CombatReq | Kind::AttackWhere => Some(r.clone()),
        _ if *r == Rule::CantBeBlocked && late(c) => Some(Rule::BlockedBy(Filter::Any)),
        _ if *r == Rule::CantAttack && matches!(c, StaticCond::DuringWindow(..)) => {
            Some(Rule::CantAttackUnless(Filter::Zone(Zone::Library)))
        }
        _ => None,
    }
}

/// Whether the layers can't answer `c`: it asks whom the source attacks, or for a power or toughness.
fn late(c: &StaticCond) -> bool {
    match c {
        c if of_defender(c) => true,
        StaticCond::HostMatches(f) | StaticCond::SourceMatches(f) => sized(f),
        _ => false,
    }
}

/// Whether `c` is asked of the player its source attacks (CR 506.2, 508.5).
pub(crate) fn of_defender(c: &StaticCond) -> bool {
    matches!(
        c,
        StaticCond::DefenderControls { .. }
            | StaticCond::DefenderCounters(..)
            | StaticCond::DefenderControlsMost(_)
    )
}

/// Whether `f` compares a power or a toughness.
fn sized(f: &Filter) -> bool {
    match f {
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().any(sized),
        Filter::Not(x) => sized(x),
        f => matches!(f, Filter::Compare(Prop::Power | Prop::Toughness, ..)),
    }
}

/// The condition `c` as a row that `gx-core` reads outside a trigger (module table).
pub(crate) fn condition(c: &StaticCond, st: &Subtypes) -> Result<Cond, Refusal> {
    if let StaticCond::DefenderControls { filter, n } = c {
        // `trigger::cond::view` fills whom the source attacks (CR 506.2, 508.5).
        let theirs = Filter::Controller(Relation::DefendingPlayerOfSource);
        let theirs = Filter::AllOf(vec![(**filter).clone(), theirs]);
        return Ok(Cond {
            kind: cond::COUNT,
            filter: filter::compile_with(&theirs, Site::Other, st, fills::COND)?,
            cmp: gx_prog::filter::cmp::GE,
            value: (*n).into(),
        });
    }
    if let StaticCond::DefenderCounters(k, n) = c {
        return Ok(Cond {
            kind: cond::DEFENDER_COUNTERS,
            cmp: gx_prog::filter::cmp::GE,
            value: i16::from_le_bytes([*n, crate::routine::counter::seat_of(*k)?]),
            ..Cond::NONE
        });
    }
    if let StaticCond::DefenderControlsMost(f) = c {
        return Ok(Cond {
            kind: cond::OPP_MORE_COUNT,
            filter: filter::compile(f, Site::Other, st)?,
            value: cond::DEFENDER_UNBEATEN,
            ..Cond::NONE
        });
    }
    match state(c) {
        Some(c) => crate::replace::turn::repl_cond(&c, st, false),
        None => crate::player_rule::seat_cond(c, st),
    }
}

/// The conditions [`crate::player_rule::seat_cond`] has no row for.
fn state(c: &StaticCond) -> Option<IrCond> {
    let least = |set: ObjSet, n: u8| {
        IrCond::Compare(Value::Count(Box::new(set)), Cmp::Ge, Value::Fixed(n.into()))
    };
    Some(match c {
        StaticCond::YardAtLeast { filter, n } => {
            let yours = ObjSet::Zone {
                zone: Zone::Graveyard,
                players: Some(PlayerSet::One(PlayerRef::You)),
                filter: (**filter).clone(),
            };
            least(yours, *n)
        }
        StaticCond::PowersAtLeast { filter, n } => {
            let set = ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: (**filter).clone(),
            };
            let powers = Expr::Distinct(set, DistinctProp::Powers);
            let powers = Value::Expr(Box::new(powers));
            IrCond::Compare(powers, Cmp::Ge, Value::Fixed((*n).into()))
        }
        // CR 102.1: "during turns other than yours".
        StaticCond::Not(x) if **x == StaticCond::DuringYourTurn => {
            IrCond::Not(Box::new(IrCond::ActivePlayerIs(PlayerRef::You)))
        }
        // CR 500.1, 500.7, 506.8: a named part of a turn.
        StaticCond::DuringWindow(p, t) => IrCond::During(*p, *t),
        // CR 702.178a, 702.179e: "max speed".
        StaticCond::MaxSpeed => IrCond::MaxSpeed(PlayerRef::You),
        StaticCond::YouAreMonarch => IrCond::Holds(SeatDesignation::Monarch, PlayerRef::You),
        StaticCond::TurnHistory(h, n) => {
            let yours = Expr::TurnHistory(PlayerSet::One(PlayerRef::You), *h);
            let yours = Value::Expr(Box::new(yours));
            IrCond::Compare(yours, Cmp::Ge, Value::Fixed((*n).into()))
        }
        StaticCond::HostMatches(f) => IrCond::Is(ObjRef::AttachedToSource, (**f).clone()),
        // Of an object that is not there neither the one nor the other is true.
        StaticCond::Not(x) if matches!(**x, StaticCond::HostMatches(_)) => {
            IrCond::Not(Box::new(state(x)?))
        }
        _ => return None,
    })
}
