//! `repl_index::defs`: one source slot's replacement definitions, from the
//! program or the stub table (07 "Data").
//!
//! A reserved stub card id (`>= stub::FIRST`) keeps its hand-built definitions
//! in [`stub`]; any other card's come from [`Program::repl_defs`], which a
//! program with no such card answers with none at all
//! ([`Program::has_repl_defs`] false: one flag test, no row lookup).

use super::{ReplDef, stub};
use crate::ce::part::Program;

/// The replacement definitions of face `face` of card `card`: the stub
/// table's for a reserved stub id, the program's otherwise ([`Program::has_repl_defs`]
/// gates the program read so a program with none pays the stub test alone).
#[inline]
pub fn defs(prog: &dyn Program, card: u16, face: u8) -> &[ReplDef] {
    if face & crate::ce::part::copy_val::PROFILE != 0 {
        return &[];
    }
    if card >= stub::FIRST {
        return stub::defs(card);
    }
    if !prog.has_repl_defs() {
        return &[];
    }
    prog.repl_defs(card, face)
}
