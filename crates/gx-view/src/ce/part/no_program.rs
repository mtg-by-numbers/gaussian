//! `gx-view::ce::part::NoProgram`: the program with no cards
//! (docs/hld/06-layers.md, "Data").

use super::{Face, Part, Program, Static};

/// A program with no cards: every face is blank and has no statics. Views
/// that read no characteristics (`sba_cand` today) are pulled with it.
pub struct NoProgram;

impl Program for NoProgram {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
}
