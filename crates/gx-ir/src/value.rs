//! `gx-ir::value`: the typed IR: numbers and comparisons (CR 107).
//!
//! A [`Value`] is a fixed number, the announced X (CR 107.3), or the count
//! of a set of objects (CR 107.3a "for each" and "the number of").
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::ObjSet;

/// A number an instruction or filter reads.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Value {
    /// A constant.
    Fixed(i32),
    /// The X announced for the spell or ability (CR 107.3, 601.2b).
    X,
    /// The number of objects in a set, counted when the instruction runs.
    Count(Box<ObjSet>),
    /// A number computed from other numbers (CR 107.1; `crate::arith`).
    Expr(Box<crate::arith::Expr>),
    /// A number bound by an earlier `Effect::BindValue` in the same routine (CR 608.2h).
    Bound(u8),
    /// The number of times the source spell, or the permanent it became, was
    /// kicked (CR 702.33d); 0 when it was not kicked or has no kick record.
    Kicks,
    // M1T-5 (seam M1-IR2)
    /// The share of a divided amount assigned to target slot `k` as the spell
    /// was put on the stack (CR 601.2d).
    Share(u8),
    // M1+ dash 7 (D-LABEL, IR 205)
    /// The number when the condition holds, else 0 (CR 608.2c): "if it was
    /// kicked, it enters with two +1/+1 counters" (CR 702.33d), "raid: if
    /// you attacked this turn, ..." (CR 508.1). Only an entry's counter
    /// amount reads it today (`gx_compile::enter`); every other site refuses.
    When(Box<crate::flow::Cond>, Box<Value>),
}

/// A comparison (CR 107.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Cmp {
    /// Equal.
    Eq,
    /// Not equal.
    Ne,
    /// Less than.
    Lt,
    /// Less than or equal.
    Le,
    /// Greater than.
    Gt,
    /// Greater than or equal.
    Ge,
}
