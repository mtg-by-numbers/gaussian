//! `gx-compile::routine::flow::cmps`: the comparison helpers of the
//! trigger-row fold (swap, negate, the filter `cmp` code) and the refusal of
//! an intervening "if" the row cannot test (CR 603.4).

use crate::filter::Refusal;
use gx_ir::flow::Cond as C;
use gx_ir::value::Cmp;
use gx_prog::filter::cmp;

/// `cmp` with its operands swapped (`a < b` is `b > a`).
pub(super) fn swap(c: Cmp) -> Cmp {
    match c {
        Cmp::Lt => Cmp::Gt,
        Cmp::Le => Cmp::Ge,
        Cmp::Gt => Cmp::Lt,
        Cmp::Ge => Cmp::Le,
        x => x,
    }
}

/// The negation of `cmp` (`a < b` fails exactly when `a >= b`).
pub(super) fn negate(c: Cmp) -> Cmp {
    match c {
        Cmp::Lt => Cmp::Ge,
        Cmp::Le => Cmp::Gt,
        Cmp::Gt => Cmp::Le,
        Cmp::Ge => Cmp::Lt,
        Cmp::Eq => Cmp::Ne,
        Cmp::Ne => Cmp::Eq,
    }
}

/// The refusal for an intervening "if" of kind `k` the row cannot test.
pub(super) fn refuse<T>(k: &C) -> Result<T, Refusal> {
    let name = match k {
        C::Compare(..) => "Compare",
        C::Is(..) => "Is",
        C::Not(_) => "Not",
        C::All(_) => "All",
        C::Any(_) => "Any",
        C::OnEvent(_) => "OnEvent",
        C::Paid(_) => "Paid",
        C::Kicked => "Kicked",
        C::KickedWith(_) => "KickedWith",
        C::GiftPromised => "GiftPromised",
        C::OpponentHasMore(_) => "OpponentHasMore",
        C::Monarch(_) => "Monarch",
        C::HighestAmong(..) => "HighestAmong",
        C::SubjectHadCounters => "SubjectHadCounters",
        C::EventSubjectIs(_) => "EventSubjectIs",
        C::DuringStep(_) => "DuringStep",
        C::ActivePlayerIs(_) => "ActivePlayerIs",
    };
    Err(format!("engine:intervening if {name}"))
}

/// The `gx_prog::filter::cmp` code of `c`.
pub(super) fn code(c: Cmp) -> u8 {
    match c {
        Cmp::Eq => cmp::EQ,
        Cmp::Ne => cmp::NE,
        Cmp::Lt => cmp::LT,
        Cmp::Le => cmp::LE,
        Cmp::Gt => cmp::GT,
        Cmp::Ge => cmp::GE,
    }
}
