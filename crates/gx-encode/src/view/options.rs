//! The decoded actions of a decision ([`Options`]).

use super::{Act, Operand, SeatView};

/// A decision's actions as one seat may read them: what
/// [`SeatView::options`] hands out, so no encoder decodes a code itself.
pub struct Options<'v, 'a> {
    pub(super) v: &'v SeatView<'a>,
    pub(super) codes: &'v [u32],
    pub(super) names: &'v [u32],
    pub(super) operand: Operand,
}

impl Options<'_, '_> {
    /// The number of legal actions.
    pub fn len(&self) -> usize {
        self.codes.len()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.codes.is_empty()
    }

    /// What this decision's `CHOOSE` operands are.
    pub fn operand(&self) -> Operand {
        self.operand
    }

    /// Action `i`, decoded.
    pub fn get(&self, i: usize) -> Option<Act> {
        self.codes
            .get(i)
            .map(|&c| self.v.act(c, self.operand, self.names))
    }

    /// Every action, decoded, in list order.
    pub fn iter(&self) -> impl Iterator<Item = Act> + '_ {
        self.codes
            .iter()
            .map(move |&c| self.v.act(c, self.operand, self.names))
    }
}
