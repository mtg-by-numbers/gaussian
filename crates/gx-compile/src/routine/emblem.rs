//! `gx-compile::routine::emblem`: "you get an emblem with ..." as one
//! `CREATE_EMBLEM #J, ctx.controller` op (CR 114.1, 114.2).
//!
//! The emblem's owner is the player who gets it (CR 114.2): the controller of the ability that makes
//! it, or each one it names; `#J` is the routine's J-th token or emblem face
//! (`crate::tokens`), which the program links to the face's card id. The
//! emblem's ability is compiled as a row of its own, not here (CR 113.6: it
//! works from the command zone).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::shield::to_each;
use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::{PlayerRef, PlayerSet};

/// Whether `e` makes an emblem.
pub(super) fn owns(e: &Effect) -> bool {
    use Effect::{CreateEmblem, CreateEmblemOf, EmblemFor};
    matches!(e, CreateEmblem(_) | CreateEmblemOf(_) | EmblemFor(..))
}

/// Compiles one emblem-making effect: each of its players gets it, the controller where it names none. A
/// player who has left gets none (CR 800.4a).
pub(super) fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let who = match e {
        Effect::EmblemFor(who, _) => who,
        _ => &PlayerSet::One(PlayerRef::You),
    };
    let j = super::tokens::made(t);
    // Wrong compile (scenario mutant): the one who makes it gets it.
    if *who == PlayerSet::One(PlayerRef::You) || crate::toggle::on("emblem-for-its-maker") {
        t.lines.push(format!("CREATE_EMBLEM #{j}, ctx.controller"));
        return Ok(());
    }
    to_each(&Recipient::Players(*who), c, t, |o| {
        format!("CREATE_EMBLEM #{j}, {o}")
    })
}
