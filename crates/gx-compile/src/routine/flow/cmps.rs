//! `gx-compile::routine::flow::cmps`: the comparison helpers of the
//! trigger-row fold (swap, negate, the filter `cmp` code) and the refusal of
//! an intervening "if" the row cannot test (CR 603.4), the monarch's row test,
//! and the resolution re-test at the head of the routine (CR 608.2a).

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
        C::OpponentHistory(..) => "OpponentHistory",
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

/// The row test of "if you're the monarch" (CR 603.4, 726.2): `cond::MONARCH`,
/// the controller's designation bit read when the event occurs; the routine
/// reads it again on resolution with a `GET` of `prop::MONARCH`. Another
/// player's monarchy refuses `engine:intervening if Monarch other`; raid is
/// the raid lane's row (`m1p_raid::row`); `None` for any other condition.
pub(super) fn monarch(k: &C) -> Result<Option<gx_prog::spell::Cond>, Refusal> {
    match k {
        C::Monarch(gx_ir::filter::PlayerRef::You) => Ok(Some(gx_prog::spell::Cond {
            kind: gx_prog::spell::cond::MONARCH,
            ..gx_prog::spell::Cond::NONE
        })),
        C::Monarch(_) => Err("engine:intervening if Monarch other".into()),
        // CR 508.1, 508.4: "if you attacked this turn", the raid lane's row.
        _ => super::super::m1p::raid::row(k),
    }
}

/// The resolution re-test of an intervening "if" `k` at the head of the
/// routine (CR 603.4, 608.2a): false, the routine returns at once. A wrong
/// compile (test-only toggle) leaves out the monarch's, or every one.
pub(super) fn retest(
    k: &C,
    c: &mut super::Compiled,
    t: &mut super::Text<'_>,
) -> Result<(), Refusal> {
    if (matches!(k, C::Monarch(_)) && crate::toggle::on("monarch-resolve-check-skipped"))
        || crate::toggle::on("intervening-on-event-only")
    {
        return Ok(());
    }
    let d = super::test(k, c, t)?;
    let next = t.pc() + 2;
    t.lines.push(format!("JUMP_IF {d}, #{next}"));
    t.lines.push("RET".into());
    Ok(())
}
