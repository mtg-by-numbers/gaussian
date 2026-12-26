//! `gx-compile::enter::spell_fact`: the counted mode of an entry amount that
//! reads a fact of the entering permanent's spell (CR 702.33d, 702.51c, 702.54b,
//! 702.44a). Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md).

use gx_ir::filter::{ObjRef, PlayerRef, PlayerSet};
use gx_ir::value::Value;

/// The counted mode and mana query byte of an amount that reads a fact of the
/// entering permanent's spell or of the turn: times kicked (CR 702.33d), the
/// damage dealt to the opponents (CR 702.54b), or mana and colours spent
/// (CR 601.2h, 702.44a).
pub(super) fn spell_fact(n: &Value) -> Option<(u8, u8)> {
    use gx_ir::arith::{Expr, History};
    use gx_prog::enter::counted;
    use gx_prog::filter::mana_spent;
    let Value::Expr(x) = n else {
        return matches!(n, Value::Kicks).then_some((counted::KICKS, 0));
    };
    match &**x {
        Expr::TurnHistory(PlayerSet::Opponents(PlayerRef::You), History::DamageTaken) => {
            Some((counted::OPP_DAMAGE, 0))
        }
        Expr::TurnHistory(PlayerSet::One(PlayerRef::You), h) => {
            crate::routine::m1p::history::id(*h)
                .ok()
                .and_then(|id| u8::try_from(id).ok())
                .map(|id| (counted::TALLY, id))
        }
        // CR 702.51c: the creatures that convoked the spell, times a constant.
        Expr::ConvokeCount(ObjRef::Source) => Some((counted::CONVOKED, 1)),
        Expr::Mul(Value::Fixed(k), Value::Expr(c)) | Expr::Mul(Value::Expr(c), Value::Fixed(k))
            if matches!(**c, Expr::ConvokeCount(ObjRef::Source)) =>
        {
            u8::try_from(*k).ok().map(|k| (counted::CONVOKED, k))
        }
        Expr::ManaSpent(ObjRef::Source, mask) => Some((counted::MANA_SPENT, *mask)),
        Expr::ManaSpentColours(ObjRef::Source) => Some((counted::MANA_SPENT, mana_spent::COLOURS)),
        Expr::ManaSpentMaxColour(ObjRef::Source) => {
            Some((counted::MANA_SPENT, mana_spent::MAX_COLOUR))
        }
        _ => None,
    }
}
