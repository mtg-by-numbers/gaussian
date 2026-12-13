//! `gx-search::eval::ask`: what a net prior is asked at.
//!
//! Design: [the leaf evaluator](../../../../docs/search-bot.md#the-leaf-evaluator).

use gx_core::control::Decision;
use gx_encode::view::Pending;
use gx_state::scratch::n4::Scratch;
use gx_view::ce::part::Program;
use gx_view::chars;

use super::{Board, Evaluator, PriorError, SeatView};
use crate::determinise::{Dv, St};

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

impl Evaluator {
    /// The net's policy logit of each code of `codes` at `dec`, read as
    /// [`Evaluator::prior`] reads it (one row per code, so a code the
    /// candidates leave out costs no more than its row); no allocation.
    pub fn logits(
        &mut self,
        (g, d, x): (&mut St, &mut Dv, &mut Scratch),
        program: &dyn Program,
        dec: &gx_core::control::Decision,
        codes: &[u32],
    ) -> Result<&[i32], PriorError> {
        let net = self
            .net
            .as_deref_mut()
            .filter(|_| self.core.prior)
            .ok_or(PriorError::NoPolicy)?;
        if chars::pull(&*g, d, &program, x).is_err() {
            return Err(PriorError::Chars);
        }
        let view = gx_view::derive::Buffer::view(&*d);
        let mut v = SeatView::new(Board::new(g, Some(view)), dec.answerer);
        let mut p = pending(program, dec, codes);
        if let Some(f) = self.facts.as_deref() {
            v = v.with_facts(f);
            p = p.with_facts(f);
        }
        net.logits(&v, &p)
    }
}
