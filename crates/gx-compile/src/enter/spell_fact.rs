//! `gx-compile::enter::spell_fact`: the counted mode of an entry amount that
//! reads a fact of the entering permanent's spell (CR 702.33d, 702.51c, 702.54b,
//! 702.44a). Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md).

use gx_ir::filter::{ObjRef, PlayerRef, PlayerSet};
use gx_ir::value::Value;

/// The counted mode and its argument for an amount that reads a fact of the
/// entering permanent's spell or of the turn or the game: times kicked (CR
/// 702.33d), convoked (CR 702.51c), mana and colours spent (CR 601.2h, 702.44a),
/// a tally of this turn of the controller, of all players or of the opponents
/// (CR 702.54b), the commander casts (CR 903.8) or their life total (CR 119.1).
pub(super) fn spell_fact(n: &Value) -> Option<(u8, u16)> {
    use gx_ir::arith::Expr;
    use gx_prog::enter::counted;
    use gx_prog::filter::mana_spent;
    let Value::Expr(x) = n else {
        return matches!(n, Value::Kicks).then_some((counted::KICKS, 0));
    };
    match &**x {
        Expr::TurnHistory(p, h) => tally(p, *h).map(|id| (counted::TALLY, id)),
        Expr::CommanderCasts(PlayerRef::You) => Some((counted::CMDR_CASTS, 0)),
        Expr::Life(PlayerRef::You) => Some((counted::LIFE, 0)),
        Expr::ConvokeCount(ObjRef::Source) => Some((counted::CONVOKED, 0)),
        Expr::ManaSpent(ObjRef::Source, mask) => Some((counted::MANA_SPENT, (*mask).into())),
        Expr::ManaSpentColours(ObjRef::Source) => {
            Some((counted::MANA_SPENT, mana_spent::COLOURS.into()))
        }
        Expr::ManaSpentMaxColour(ObjRef::Source) => {
            Some((counted::MANA_SPENT, mana_spent::MAX_COLOUR.into()))
        }
        _ => None,
    }
}

/// The tally id of `h` over the players `p`, with the flag that says whose. A tally the engine
/// keeps only for a program that names it, or a mask of seats, is `None`: an entry names none.
fn tally(p: &PlayerSet, h: gx_ir::arith::History) -> Option<u16> {
    use gx_prog::spell::tally::{ANY_OPPONENT, EVERY_SEAT, GATED, MASKS};
    let id = crate::routine::m1p::history::id(h).ok()?;
    let whose = match p {
        PlayerSet::One(PlayerRef::You) => 0,
        PlayerSet::All => EVERY_SEAT,
        PlayerSet::Opponents(PlayerRef::You) => ANY_OPPONENT,
        _ => return None,
    };
    ((GATED | MASKS) & (1 << id) == 0).then_some(id | whose)
}
