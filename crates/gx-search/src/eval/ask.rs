//! `gx-search::eval::ask`: what a net prior is asked at.
//!
//! Design: [the leaf evaluator](../../../../docs/search-bot.md#the-leaf-evaluator).

use gx_core::control::Decision;
use gx_encode::view::Pending;
use gx_state::play::scratch::Scratch;
use gx_view::ce::part::Program;
use gx_view::chars;

use super::{Board, Evaluator, NETS, PerSeat, PriorError, SeatView, net};
use crate::determinise::{Dv, St};
use crate::sim::SEATS;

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
    /// candidates leave out costs no more than its row); no allocation. With
    /// `heads` (when `dec`'s answerer is the seat whose value is wanted), the
    /// value heads come from the same `eval`, as [`Evaluator::value_prior`]
    /// reads them.
    pub fn logits(
        &mut self,
        (g, d, x): (&mut St, &mut Dv, &mut Scratch),
        program: &dyn Program,
        dec: &gx_core::control::Decision,
        codes: &[u32],
        heads: Option<&mut [PerSeat; NETS]>,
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
        match heads {
            Some(h) => net.logits_heads(&v, &p, h),
            None => net.logits(&v, &p),
        }
    }

    /// [`Evaluator::prior`] from the logits `score[j]` of candidate `j`, held
    /// from a [`Evaluator::logits`] read at the same point: the same shares,
    /// bit for bit, and no net `eval`.
    pub fn prior_scored(
        &self,
        cands: &[u16],
        score: &[i32],
        out: &mut [u32],
    ) -> Result<(), PriorError> {
        let net = self
            .net
            .as_deref()
            .filter(|_| self.core.prior)
            .ok_or(PriorError::NoPolicy)?;
        net.shares_of(cands, score, out)
    }

    /// [`Evaluator::value`] for `seat` with the net's value heads already read
    /// at this world (`heads`, from [`Evaluator::logits`]): the bits `value`
    /// gives, and no net `eval`.
    pub fn value_held(
        &mut self,
        (g, d, x): (&mut St, &mut Dv, &mut Scratch),
        program: &dyn Program,
        seat: u8,
        heads: &[PerSeat; NETS],
    ) -> [i64; SEATS] {
        self.value_with(g, d, program, x, seat, (None, Some(heads)))
            .0
    }

    /// How many net `eval`s this evaluator has run.
    pub fn evals(&self) -> u64 {
        self.net.as_deref().map_or(0, net::Read::evals)
    }
}
