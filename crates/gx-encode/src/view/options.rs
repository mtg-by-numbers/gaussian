//! The decoded actions of a decision ([`Options`]).

use gx_core::legal::{LIST, arg_of, class, code};

use super::{Act, Named, Operand, SeatView};

/// A decision's actions as one seat may read them: what
/// [`SeatView::options`] hands out, so no encoder decodes a code itself.
pub struct Options<'v, 'a> {
    pub(super) v: &'v SeatView<'a>,
    pub(super) codes: &'v [u32],
    pub(super) names: &'v [u32],
    pub(super) name_count: u32,
    pub(super) operand: Operand,
}

impl Options<'_, '_> {
    /// Whether this decision appends a [`Named::NameRange`] option record for
    /// the format-legal card-name universe (CR 201.4, D-AP7): when every name is offered. A choice
    /// restricted to some names ("a nonland card name", CR 201.4a) leaves codes out of the run, and
    /// has one row a code.
    fn has_name_range(&self) -> bool {
        let all = self.names.len() + self.name_count as usize;
        let n = self.codes.len();
        // The codes ascend, so the last one says whether one before it is missing.
        self.operand == Operand::Name
            && self.name_count > 0
            && n >= all.min(LIST)
            && (self.codes.last()).is_none_or(|&c| arg_of(c) as usize + 1 == n)
    }

    /// The `(first, count)` range record appended for a `kind::NAME` universe
    /// choice (`first = S`, `count = U`), or `None` when no universe range is
    /// attached.
    pub fn name_range(&self) -> Option<(u32, u32)> {
        self.has_name_range()
            .then_some((self.names.len() as u32, self.name_count))
    }

    /// The number of encoded option rows: for a `kind::NAME` universe choice
    /// (`name_count > 0`), the `S` shortlist rows plus 1 range row; otherwise
    /// one row per legal action code.
    pub fn len(&self) -> usize {
        if self.has_name_range() {
            self.names.len() + 1
        } else {
            self.codes.len()
        }
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// What this decision's `CHOOSE` operands are.
    pub fn operand(&self) -> Operand {
        self.operand
    }

    /// Decodes an engine action code (such as `CHOOSE | (first + name_id)`
    /// constructed from a [`Named::NameRange`] record) under this decision's
    /// operand convention.
    pub fn decode_code(&self, c: u32) -> Act {
        self.v.act(c, self.operand, self.names, self.name_count)
    }

    /// Action `i`, decoded.
    pub fn get(&self, i: usize) -> Option<Act> {
        if self.has_name_range() {
            let s = self.names.len();
            if i < s {
                let c = code(class::CHOOSE, i as u32);
                return Some(self.v.act(c, self.operand, self.names, self.name_count));
            }
            if i == s {
                return Some(Act {
                    class: class::CHOOSE,
                    subject: Named::NameRange {
                        first: s as u32,
                        count: self.name_count,
                    },
                    target: Named::None,
                    ability: 0,
                    face: 0,
                    mode: 0,
                    value: self.name_count as i32,
                    attacker: Named::None,
                });
            }
            return None;
        }
        self.codes
            .get(i)
            .map(|&c| self.v.act(c, self.operand, self.names, self.name_count))
    }

    /// Every action, decoded, in list order.
    pub fn iter(&self) -> impl Iterator<Item = Act> + '_ {
        (0..self.len()).filter_map(move |i| self.get(i))
    }
}
