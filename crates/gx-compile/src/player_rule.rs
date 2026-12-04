//! `gx-compile::player_rule`: rules whose subject is a player, as player rules
//! (CR 402.2, 305.2, 601.3e, 702.11c).
//!
//! A static whose subject is a seat is not a layer part: it is one
//! [`PlayerRule`] of the face's [`Row::player_rules`](crate::layout::Row::player_rules),
//! which a program serves through `Program::player_rules` and the readers
//! collect from the battlefield (`gx-core` `control::player_rules`).
//!
//! | Change | Rule | CR | State |
//! |---|---|---|---|
//! | `Rule::NoMaxHandSize` | [`kind::NO_MAX_HAND`] | 402.2 | built |
//! | `Rule::ExtraLands(n)` | [`kind::EXTRA_LANDS`], `n` more | 305.2 | refuses `engine:extra lands` (M1L-16b) |
//! | `Change::FlashFor(f)` | [`kind::FLASH_FOR`], filter `f` | 601.3e, 702.8a | refuses `engine:flash for` (M1L-16c) |
//! | `Rule::Hexproof` | [`kind::HEXPROOF`] | 702.11c | refuses `engine:player hexproof` (M1L-16e) |
//!
//! The subject must be the source's controller ("you"): the reader walks the
//! permanents a seat controls, so a rule for another seat or for every seat
//! has no home and refuses as `engine:player rule scope`. A player rule under
//! an object scope refuses there too (`engine:player rule scope`).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{Refusal, Subtypes};
use gx_ir::change::Change;
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope as IrScope, StaticAbility};
use gx_prog::player_rule::MAX_PER_FACE;
use gx_prog::player_rule::{PlayerRule, kind};

/// Whether `x` is a rule of a seat rather than of the battlefield (CR 402.2,
/// 305.2, 702.11c).
pub const fn is_seat_rule(x: &Rule) -> bool {
    matches!(
        x,
        Rule::NoMaxHandSize | Rule::ExtraLands(_) | Rule::Hexproof
    )
}

/// Whether the static's subject is its controller ("you"), the one subject a
/// player rule serves: the reader walks the permanents a seat controls.
fn seat_scope(sc: &IrScope) -> bool {
    matches!(sc, IrScope::Players(PlayerSet::One(PlayerRef::You)))
}

/// The player rule a seat rule or a flash grant compiles to (CR 402.2, 305.2,
/// 601.3e, 702.11c).
fn one(c: &Change, _st: &Subtypes) -> Result<PlayerRule, Refusal> {
    Ok(match c {
        Change::Rule(x) => match **x {
            Rule::NoMaxHandSize => PlayerRule {
                kind: kind::NO_MAX_HAND,
                ..PlayerRule::NONE
            },
            // The reader of each of these lands with its own follow-up brief
            // (the table above): until then the rule refuses by name rather
            // than serve a row no reader consults.
            Rule::ExtraLands(_) => return Err("engine:extra lands".to_owned()),
            Rule::Hexproof => return Err("engine:player hexproof".to_owned()),
            _ => return Err("engine:player rule scope".to_owned()),
        },
        Change::FlashFor(_) => return Err("engine:flash for".to_owned()),
        _ => return Err("engine:player rule scope".to_owned()),
    })
}

/// Compiles a static ability whose subject is a player into `out`: `Ok(true)`
/// when it is one (every change a player rule), `Ok(false)` when its subject
/// is an object and it belongs to the layer walk.
pub fn row(s: &StaticAbility, st: &Subtypes, out: &mut Vec<PlayerRule>) -> Result<bool, Refusal> {
    let IrScope::Players(_) = &s.scope else {
        return Ok(false);
    };
    if !seat_scope(&s.scope) || s.cond.is_some() {
        return Err("engine:player rule scope".to_owned());
    }
    if s.changes.is_empty() {
        return Err("engine:player rule scope".to_owned());
    }
    for c in &s.changes {
        out.push(one(c, st)?);
    }
    if out.len() > MAX_PER_FACE {
        return Err("engine:player rules".to_owned());
    }
    Ok(true)
}
