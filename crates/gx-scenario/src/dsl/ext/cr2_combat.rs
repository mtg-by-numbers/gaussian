//! `gx-scenario::dsl::ext::cr2_combat`: the `combat` lane's expectation and
//! setup words. Seams stub: none yet. A row is an [`ExtWord`]; the engine
//! reads the parsed word in `run::engine::ext::cr2_combat`.

use super::ExtWord;
use crate::dsl::{Arg, Cur, Problem};

fn none(_c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    Ok(Vec::new())
}

/// Expectation words of the `combat` lane.
pub(super) const EXPECTS: &[ExtWord] = &[
    ExtWord {
        name: "done-offered",
        parse: none,
        help: "done-offered: the pending attack or block declaration may be ended (CR 508.1d)",
    },
    ExtWord {
        name: "done-not-offered",
        parse: none,
        help: "done-not-offered: the pending declaration may not be ended yet (CR 508.1d)",
    },
];

/// Setup words of the `combat` lane.
pub(super) const SETUPS: &[ExtWord] = &[];
