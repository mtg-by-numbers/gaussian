//! `gx-scenario::dsl::ext::cr2_queries`: the `queries` lane's expectation and
//! setup words. Seams stub: none yet. A row is an [`ExtWord`]; the engine
//! reads the parsed word in `run::engine::ext::cr2_queries`.

use super::ExtWord;

/// Expectation words of the `queries` lane.
pub(super) const EXPECTS: &[ExtWord] = &[];

/// Setup words of the `queries` lane.
pub(super) const SETUPS: &[ExtWord] = &[];
