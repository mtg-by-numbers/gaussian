//! `gx-compile::count::chosen`: a counted size that is about the player the source chose as it
//! entered ("the number of cards in the chosen player's hand", CR 607.2d, 604.3).
//!
//! The set is packed as it would be if that player were "you", under
//! [`COUNT_CHOSEN_PLAYER`]: there is one packing of a count, and the walk swaps the seat. A set the
//! packing has no bits for is `None`, and may still be counted by a filter ([`super::by_filter`]).
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{COUNT_DISTINCT_SHIFT, COUNT_HAND, EXT_DISTINCT_TYPES, REL_YOU, packed};
use crate::filter::Subtypes;
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Relation};
use gx_ir::value::Value;
use gx_prog::count::COUNT_CHOSEN_PLAYER;

/// The `(arg, ext)` of the count `v` of the chosen player's objects.
pub(super) fn word(v: &Value, st: &Subtypes) -> Option<(u64, u16)> {
    let Value::Count(set) = v else {
        return None;
    };
    let yours = as_yours(set)?;
    let (arg, ext) = packed(&Value::Count(Box::new(yours)), st)?;
    let code = 0x3F << COUNT_DISTINCT_SHIFT;
    // The word names nobody's objects, so a reader that knows no code 15 takes them for anybody's.
    let yours = if arg & COUNT_HAND == 0 { REL_YOU } else { 0 };
    (arg & code == 0 && ext & EXT_DISTINCT_TYPES == 0).then_some((
        arg & !yours | COUNT_CHOSEN_PLAYER << COUNT_DISTINCT_SHIFT,
        ext | EXT_DISTINCT_TYPES,
    ))
}

/// `set` with "you" for the chosen player; `None` when it names no chosen player, or names another
/// player too.
fn as_yours(set: &ObjSet) -> Option<ObjSet> {
    let ObjSet::Zone {
        zone,
        players,
        filter,
    } = set
    else {
        return None;
    };
    let mut named = 0u8;
    let filter = renamed(filter, &mut named)?;
    let players = match players {
        Some(PlayerSet::One(PlayerRef::Chosen)) => {
            named += 1;
            Some(PlayerSet::One(PlayerRef::You))
        }
        None => None,
        Some(_) => return None,
    };
    (named == 1).then_some(ObjSet::Zone {
        zone: *zone,
        players,
        filter,
    })
}

/// The conjunction `f` with "you control" for "the chosen player controls", counted in `named`;
/// `None` when a part names a player otherwise.
fn renamed(f: &Filter, named: &mut u8) -> Option<Filter> {
    Some(match f {
        Filter::AllOf(v) => Filter::AllOf(
            v.iter()
                .map(|x| renamed(x, named))
                .collect::<Option<Vec<_>>>()?,
        ),
        Filter::Controller(Relation::ChosenPlayer) => {
            *named = named.saturating_add(1);
            Filter::Controller(Relation::You)
        }
        Filter::Controller(_) | Filter::Owner(_) => return None,
        x => x.clone(),
    })
}
