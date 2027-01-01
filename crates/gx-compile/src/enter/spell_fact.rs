//! `gx-compile::enter::spell_fact`: the counted mode of an entry amount that
//! reads a fact of the entering permanent's spell (CR 702.33d, 702.51c, 702.54b,
//! 702.44a). Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md).

use gx_ir::filter::{ObjRef, PlayerRef, PlayerSet};
use gx_ir::value::{Cmp, Value};
use gx_prog::spell::tally::Watch;

use crate::filter::{Refusal, Subtypes};

/// The counted mode and its argument for an amount that reads a fact of the
/// entering permanent's spell or of the turn or the game: times kicked (CR
/// 702.33d), convoked (CR 702.51c), mana and colours spent (CR 601.2h, 702.44a),
/// a tally of this turn of the controller, of all players or of the opponents
/// (CR 702.54b), the commander casts (CR 903.8) or their life total (CR 119.1) ([`player_fact`]).
pub(super) fn spell_fact(
    n: &Value,
    watches: &mut Vec<Watch>,
    st: &Subtypes,
) -> Result<Option<(u8, u16)>, Refusal> {
    let own = of_spell(n, ObjRef::Source, st)?;
    if own.is_some() {
        return Ok(own);
    }
    player_fact(n, watches, st)
}

/// The counted mode and its argument for an amount that reads a fact of the turn or the game of the
/// controller or their opponents, which the entry of one permanent and a grant to others read alike.
pub(super) fn player_fact(
    n: &Value,
    watches: &mut Vec<Watch>,
    st: &Subtypes,
) -> Result<Option<(u8, u16)>, Refusal> {
    use gx_ir::arith::Expr;
    use gx_prog::enter::counted;
    let Value::Expr(x) = n else {
        return Ok(None);
    };
    Ok(match &**x {
        Expr::TurnHistory(p, h) => tally(p, *h).map(|id| (counted::TALLY, id)),
        // CR 603.6a: "for each land that entered under your control this turn".
        Expr::Watched { edge, filter } => {
            let id = crate::routine::m1p::history::watch_in(*edge, filter, watches, st)?;
            Some((counted::TALLY, id))
        }
        Expr::PlayersWho(who) => opponents_with(who).map(|id| (counted::OPPONENTS_WITH, id)),
        Expr::CommanderCasts(PlayerRef::You) => Some((counted::CMDR_CASTS, 0)),
        Expr::Life(PlayerRef::You) => Some((counted::LIFE, 0)),
        _ => None,
    })
}

/// The tally of which each opponent `who` counts has one or more this turn (CR 102.2, 119.3): "for each
/// opponent who lost life this turn".
fn opponents_with(who: &gx_ir::players::Who) -> Option<u16> {
    use gx_ir::arith::Expr;
    let gx_ir::flow::Cond::Compare(Value::Expr(x), Cmp::Ge, Value::Fixed(1)) = &who.cond else {
        return None;
    };
    match &**x {
        Expr::TurnHistory(PlayerSet::One(PlayerRef::Bound(b)), h)
            if *b == who.binding && who.seats == gx_ir::players::Seats::Opponents =>
        {
            tally(&PlayerSet::One(PlayerRef::You), *h)
        }
        _ => None,
    }
}

/// The counted mode and its argument for an amount that reads a fact of the spell the entering permanent `it`
/// was: the source of its own entry, the subject of the event a grant changes.
pub(super) fn of_spell(n: &Value, it: ObjRef, st: &Subtypes) -> Result<Option<(u8, u16)>, Refusal> {
    use gx_ir::arith::Expr;
    use gx_prog::enter::counted;
    use gx_prog::filter::mana_spent;
    let Value::Expr(x) = n else {
        let own = it == ObjRef::Source && matches!(n, Value::Kicks);
        return Ok(own.then_some((counted::KICKS, 0)));
    };
    Ok(match &**x {
        Expr::ConvokeCount(o) if *o == it && it == ObjRef::Source => Some((counted::CONVOKED, 0)),
        Expr::ManaSpent(o, mask) if *o == it => Some((counted::MANA_SPENT, (*mask).into())),
        Expr::ManaSpentFrom(o, f) if *o == it => {
            Some((counted::MANA_SPENT, st.mana_source(f)?.into()))
        }
        Expr::ManaSpentColours(o) if *o == it => {
            Some((counted::MANA_SPENT, mana_spent::COLOURS.into()))
        }
        Expr::ManaSpentMaxColour(o) if *o == it => {
            Some((counted::MANA_SPENT, mana_spent::MAX_COLOUR.into()))
        }
        _ => None,
    })
}

/// The tally id of `h` over the players `p`, with the flag that says whose. A tally the engine
/// keeps only for a program that names it, or a mask of seats, is `None`: an entry names none.
pub(crate) fn tally(p: &PlayerSet, h: gx_ir::arith::History) -> Option<u16> {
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
