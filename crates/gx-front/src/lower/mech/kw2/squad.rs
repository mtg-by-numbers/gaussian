//! Squad (CR 702.157a): "As an additional cost to cast this spell, you may pay
//! [cost] any number of times" and "When this permanent enters, if its squad
//! cost was paid, create a token that is a copy of it for each time its squad
//! cost was paid." The repeatable cost is the multikicker record and the
//! trigger is built in [`super::kickcopy`], counting the permanent's own kicks.
//! The wrong compile (`cr_compile_kw2b`) makes one copy however often it was
//! paid.

use super::kickcopy;
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::tokens::CopyExcept;
use gx_ir::value::Value as Num;

/// The mechanic name this module lowers.
pub const NAME: &str = "Squad";

/// The abilities a printed squad ability `a` lowers to, or `None` when `a` is
/// not one.
pub fn abilities(a: &Value) -> Option<Result<Vec<Ability>, super::super::Refusal>> {
    let count = if toggle::on("squad-makes-one") {
        Num::Fixed(1)
    } else if toggle::on("squad-copies-doubled") {
        // Scoped wrong lowering (CR 702.157): twice a copy for each payment.
        Num::Expr(Box::new(Expr::Mul(Num::Kicks, Num::Fixed(2))))
    } else {
        Num::Kicks
    };
    kickcopy::abilities(a, NAME, true, count, CopyExcept::default())
}
