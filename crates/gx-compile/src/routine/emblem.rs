//! `gx-compile::routine::emblem`: "you get an emblem with ..." as one
//! `CREATE_EMBLEM #J, ctx.controller` op (CR 114.1, 114.2).
//!
//! The emblem's owner is the controller of the ability that makes it (CR
//! 114.2); `#J` is the routine's J-th token or emblem face
//! (`crate::tokens`), which the program links to the face's card id. The
//! emblem's ability is compiled as a row of its own, not here (CR 113.6: it
//! works from the command zone).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::Text;
use crate::filter::Refusal;

/// Compiles one emblem-making effect.
pub(super) fn line(t: &mut Text<'_>) -> Result<(), Refusal> {
    let j = super::tokens::made(t);
    t.lines.push(format!("CREATE_EMBLEM #{j}, ctx.controller"));
    Ok(())
}
