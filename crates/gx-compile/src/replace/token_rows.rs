//! `gx-compile::replace::token_rows`: the rows of the replacements that change
//! the tokens a player creates (CR 614.1a, 111.1, 616.1): riders ("plus an
//! additional token", "that many ... instead"), kind-limited rows, and an
//! optional replacement's one row for each face.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{ENTER, ProgFilters, ReplDef, class, filter, flags, kind, qual, routine, row};
use crate::filter::Refusal;
use gx_ir::ability::Repl;
use gx_ir::filter::{Filter, Relation};

/// The row of a token rider: a creation of the controller whose `REPEAT`
/// argument holds the mode bits and the next rider index (CR 614.1a, 111.1).
pub(super) fn token_rider(
    instead: bool,
    that_many: bool,
    out: &[ReplDef],
) -> Result<ReplDef, Refusal> {
    let rider = out
        .iter()
        .map(|d| routine::riders(d.routine))
        .sum::<usize>();
    let rider = u16::try_from(rider).map_err(|_| "engine:replacement riders")?;
    if rider >= routine::COPY_OF_HOST {
        return Err("engine:replacement riders".into());
    }
    let mode = if instead {
        routine::TOKEN_SWAP
    } else if that_many {
        routine::TOKEN_PLUS | routine::TOKEN_THAT_MANY
    } else {
        routine::TOKEN_PLUS
    };
    Ok(ReplDef {
        kind: kind::ZONE_MOVE,
        zq: ENTER,
        qualifier: qual::CREATED,
        class: class::OTHER,
        flags: 0,
        routine: routine::code(routine::REPEAT, mode | rider),
        affected: filter::YOU,
        source: filter::ANY,
    })
}

/// A [`Repl::TokensOf`]: the row of its change, whose affected side is the
/// tokens that pass the kind under the player who creates them (CR 614.1a,
/// 111.1, 111.2), read from the creation row as the token would exist.
pub(super) fn tokens_of(
    r: &Repl,
    out: &mut Vec<ReplDef>,
    pf: &mut ProgFilters<'_>,
) -> Result<(), Refusal> {
    let Repl::TokensOf {
        kind,
        that_many,
        change,
    } = r
    else {
        return Ok(());
    };
    let mut def = match &**change {
        Repl::TokensChange { instead, .. } => token_rider(*instead, *that_many, out)?,
        Repl::TokensTimes(_) if !*that_many => {
            let mut one = Vec::new();
            row(change, &mut one, pf)?;
            one.pop().ok_or("engine:token replacement")?
        }
        _ => return Err("engine:token replacement".into()),
    };
    if **kind != Filter::Any {
        let limit = Filter::AllOf(vec![
            Filter::Token,
            (**kind).clone(),
            Filter::Controller(Relation::You),
        ]);
        def.affected = pf.code(&limit)?;
    }
    out.push(def);
    Ok(())
}

/// An optional replacement of the controller's tokens with `faces` faces: one
/// optional rider row for each, taken one at a time and never twice for one
/// event (CR 614.1a, 614.5, 616.1).
pub(super) fn tokens_may(faces: usize, out: &mut Vec<ReplDef>) -> Result<(), Refusal> {
    for _ in 0..faces {
        let def = token_rider(true, false, out)?;
        out.push(ReplDef {
            flags: flags::OPTIONAL,
            ..def
        });
    }
    Ok(())
}

/// A [`Repl::FirstTokensCopyHost`]: one optional swap of the first tokens of the turn.
pub(super) fn first_copy_host() -> ReplDef {
    ReplDef {
        qualifier: qual::CREATED_FIRST,
        flags: flags::OPTIONAL,
        routine: routine::code(routine::REPEAT, routine::TOKEN_SWAP | routine::COPY_OF_HOST),
        ..times(1, filter::YOU)
    }
}

/// A [`Repl::TokensEach`] of `faces` faces: one row, as the sentence is one replacement
/// effect (CR 614.1a, 614.5). Each token of `kind` the controller creates becomes the first
/// face, and one token of every other face is added for it (CR 111.1, 111.2).
pub(super) fn tokens_each(
    kind: &Filter,
    faces: usize,
    out: &mut Vec<ReplDef>,
    pf: &mut ProgFilters<'_>,
) -> Result<(), Refusal> {
    let limit = Filter::AllOf(vec![
        Filter::Token,
        kind.clone(),
        Filter::Controller(Relation::You),
    ]);
    let mut def = token_rider(true, false, out)?;
    let first = def.routine & (routine::TOKEN_THAT_MANY - 1);
    let more = faces
        .checked_sub(1)
        .and_then(|n| u16::try_from(n).ok())
        .filter(|&n| n < 8 && first < 1 << routine::EACH_MORE)
        .ok_or("engine:replacement riders")?;
    def.routine |= routine::TOKEN_EACH | more << routine::EACH_MORE;
    def.affected = pf.code(&limit)?;
    out.push(def);
    Ok(())
}

/// CR 614.1a, 111.1: each creation row under the control of `whose`, you or anyone, is repeated `n`
/// times.
pub(super) fn times(n: u8, whose: u16) -> ReplDef {
    ReplDef {
        kind: kind::ZONE_MOVE,
        zq: ENTER,
        qualifier: qual::CREATED,
        class: class::OTHER,
        flags: 0,
        routine: routine::code(routine::REPEAT, u16::from(n)),
        affected: whose,
        source: filter::ANY,
    }
}

/// CR 614.1a, 111.2, 616.1b: each creation row under an opponent's control is created under your
/// control instead.
pub(super) fn under_you() -> ReplDef {
    ReplDef {
        kind: kind::ZONE_MOVE,
        zq: ENTER,
        qualifier: qual::CREATED,
        class: class::CONTROL,
        flags: 0,
        routine: routine::code(routine::REPEAT, routine::TOKEN_UNDER_YOU),
        affected: filter::OPPONENT,
        source: filter::ANY,
    }
}
