//! `gx-search::eval::ask`: what a net prior is asked at.
//!
//! Design: [the leaf evaluator](../../../../docs/search-bot.md#the-leaf-evaluator).

use gx_core::control::Decision;
use gx_encode::view::Pending;
use gx_view::ce::part::Program;

/// What a prior is asked at: the decision, its legal list, each
/// candidate's first code index into it, and where each candidate's share of
/// 65,536 is written (as long as `cands`).
pub struct Ask<'a> {
    /// The decision; its answerer's view is read.
    pub dec: &'a Decision,
    /// Its legal list.
    pub codes: &'a [u32],
    /// Each candidate's code index.
    pub cands: &'a [u16],
    /// Each candidate's prior.
    pub out: &'a mut [u32],
}

/// `dec`'s pending form over `codes` with the program's name shortlist and
/// count, as the training record encodes a decision's options.
pub(super) fn pending<'a>(
    program: &'a dyn Program,
    dec: &Decision,
    codes: &'a [u32],
) -> Pending<'a> {
    Pending::of(dec, codes)
        .with_names(program.choosable_names())
        .with_name_count(program.name_count())
}
