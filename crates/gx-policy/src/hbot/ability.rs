//! The ability stage of `hbot` (HB4): ports gorge's `chooseAbility`
//! (`bots/botpolicy/ability.go`, rules A1 to A7) to this crate's seat view and
//! printed-facts table.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`); the frame
//! and its rule table are in [`super`]. The stage runs where gorge's priority
//! policy runs it: a main phase of the seat's own turn, with an empty stack,
//! after the land drop and the cast (CR 305.1, 601.2, 602.1).
//!
//! | Rule | Answer | Reason | CR |
//! |---|---|---|---|
//! | A1 | never a provable no-op: an attach whose source already sits on a creature the seat controls, an attach with no creature of the seat's to receive it, a keyword grant the source has already gained from this same ability this turn, or crewing a vehicle that is a creature already | an activation that leaves the board as it is spends a decision on nothing, and the pass is what ends the turn | 701.3a, 611.2, 702.122a |
//! | A2 | among the rest, the cheaper mana cost ranks higher | a free ability forgoes nothing, so it is at least as good a trial as one that spends mana | 602.2, 118.3 |
//! | A3 | a tie goes to the lowest listed index | nothing here draws, so the answer stays a pure function of the decision | 117.3d |
//! | A4 | when nothing ranks as worth taking, pass | the explicit pass is the only thing that ends a turn no ability improves | 117.3d |
//! | A5 | at most 4 activations of one source a turn; a source the table has no cell for is not activated again this turn | an activation that changes nothing on the board is offered again at the next priority, so the budget is what guarantees the turn ends | 605.1a |
//! | A6 | an ability that would make its activator skip a turn is never taken: the printed facts carry no rider, so no activation is ever priced as one | a skipped turn costs an untap, a draw, a land drop and an attack, and nothing this stage can read proves the gain | 500.1 |
//! | A7 | a loyalty ability outranks an ordinary one: ultimate, plus, zero, then the other minuses cheapest first; a minus that would kill the walker ranks below every ordinary ability | a walker may activate one loyalty ability a turn, so taking it forgoes nothing, but spending the walker itself forgoes the abilities it could still pay for | 606.2, 606.4 |
//! | A8 | never an ability that only gives an effect, has no target and left its source as it was the last time this turn; never one with `{X}` and no target | the same effect again adds nothing, and the bot announces the least X, 0 | 611.2, 107.3a |
//!
//! The facts the rules read are the printed ones ([`AbilityFacts`]: mana
//! cost, the mana-ability bit, the loyalty cost, an attach, a grant) and the
//! view ([`SeatView`]: the source's attachment, keywords, types, loyalty
//! counters, and the creature census). Two of gorge's facts have no printed
//! form here, and the rules are written to be safe without them:
//!
//! - **A6's turn-skip rider.** The program's `SKIP_NEXT` op (CR 500.1) is not
//!   one of the facts [`AbilityFacts`] carries, and the engine offers an
//!   activation only for a permanent its controller controls
//!   (`gx_view::act_sets`), so gorge's foreign-source condition cannot hold
//!   either. The rule therefore declines every ability whose source another
//!   seat controls and prices nothing else as a skip: gorge's reads
//!   (`ForeignSource`, `SelfSkipTurns`, `MyTurn`, `IsMain`, the freed cards'
//!   mana value) have no fact here. This is the gap the brief names: an
//!   ability that skips a turn is never taken, and none is identified.
//! - **A7's ultimate and its removal band.** The facts carry the loyalty cost
//!   but not "this is the ultimate", so the walker's most negative loyalty
//!   cost stands in for it (the printed band order), and they carry no
//!   "removes a threat" bit (gorge's `Loyalty.Removal`): the removal band has
//!   no member, so the opponents' creatures the brief names for it are not
//!   read at all (a census with no ability behind it could only mis-rank).
//!
//! A grant is proved redundant only by its own effect: the seat activated
//! this source's ability this turn (A5's table), and the source's keyword set
//! has grown since. A first activation is never declined on a keyword the
//! source already had — the facts do not name the granted keyword — and an
//! `ADD_EFFECT` that both pumps and grants is declined on its repeat although
//! the pump would still add, because the printed facts carry neither half.

use gx_core::legal::class;
use gx_encode::facts::{AbilityFacts, ability_effect};
use gx_encode::view::Named;
use gx_encode::{Pending, SeatView};

use super::board::{Board, Source};
use super::cost::{self, Seat};
use super::{Acts, MAX_ACTIVATIONS, pass};
use crate::repeat::TurnHistory;

/// The rank of an ordinary ability with no mana cost (A2): an ordinary
/// ability scores [`ORDINARY`] less its printed mana cost, so a cheaper one
/// ranks higher and the tie goes to the lowest index (A3).
const ORDINARY: i32 = 1000;

/// A7's bands, high to low. A loyalty ability outranks an ordinary one
/// (CR 606.2): taking it forgoes nothing a walker could do afterwards.
const ULTIMATE: i32 = 1900;
/// A plus: it builds the walker toward its ultimate.
const PLUS: i32 = 1200;
/// A zero: it does something for no loyalty.
const ZERO: i32 = 1150;
/// A minus that leaves the walker alive: [`MINUS`] plus the (negative)
/// loyalty cost, so the cheapest minus ranks highest.
const MINUS: i32 = 1100;
/// A minus that would kill the walker (CR 606.6, 704.5i): below every
/// ordinary ability, which leaves the walker its remaining abilities.
const KILLS_WALKER: i32 = 900;

/// What else an ability may do that shows nowhere on its source (A8).
const MORE: u16 = ability_effect::TARGET
    | ability_effect::DRAW
    | ability_effect::RAMP
    | ability_effect::REMOVAL
    | ability_effect::TOKEN
    | ability_effect::RECURSION;

/// A7: the rank of one loyalty ability of `s`.
///
/// The bands are gorge's (`ability.go:121-140`) with the facts this crate
/// prints: an ultimate (the walker's most negative loyalty cost) first, then
/// a plus, a zero, and the remaining minuses cheapest first; a minus that
/// would remove the walker's last loyalty counter ranks below an ordinary
/// ability. The removal band gorge ranks second needs a "removes a threat"
/// fact the printed table does not carry (see the module doc).
fn loyalty_rank(s: &Source, ability: u8) -> i32 {
    let delta = s.loyalty_cost(ability);
    let kills = delta < 0 && u32::from(delta.unsigned_abs()) >= s.loyalty;
    if kills {
        // CR 606.6, 704.5i: paying it puts the walker at 0 loyalty.
        return KILLS_WALKER;
    }
    if delta > 0 {
        return PLUS + i32::from(delta);
    }
    if delta == 0 {
        return ZERO;
    }
    if delta == s.ultimate() {
        return ULTIMATE;
    }
    MINUS + i32::from(delta)
}

/// The rank of one listed activation, or `None` when a rule says it is not
/// worth taking (A1, A5, A6, and a mana ability). A4 is the caller's pass.
///
/// `seat` is there when the whole cost counts ([`cost`]); without it only mana does.
fn rank(s: &Source, ability: u8, b: &Board, m: &Acts, seat: Option<&Seat>) -> Option<i32> {
    let ab: &AbilityFacts =
        s.ab.get(usize::from(ability))
            .filter(|_| ability < s.n_ab)?;
    // CR 605.1a: a mana ability is never activated at priority; the engine
    // pays it.
    if ab.mana {
        return None;
    }
    // A6: the facts carry no turn-skip rider, so an ability whose source is
    // another seat's permanent (the rider's own shape) is never taken.
    if s.controller != 0 {
        return None;
    }
    // A1: an attach with nothing of the seat's to attach to, or one whose
    // source already sits on a creature of the seat's, leaves the board as
    // it is (CR 701.3a).
    if ab.attach && (b.n_own == 0 || s.bearer_own) {
        return None;
    }
    // A1: a keyword grant this same source has already gained from this same
    // ability this turn adds nothing (CR 611.2).
    if ab.grant && m.granted(s.at, ability, s.keywords) {
        return None;
    }
    // A1: crewing makes a vehicle a creature until the turn ends, and this one
    // is one (CR 702.122a). A mount's card is a creature, so saddling it stays.
    if ab.crew.is_some() && s.animated {
        return None;
    }
    // A8: the same untargeted effect again, when the last time left the source
    // as it was.
    if ab.grant && ab.effects & MORE == 0 && m.idle(s, ability) {
        return None;
    }
    // A8: an X nothing targets is announced as 0 (`choose`: the first listed).
    if ab.effects & (ability_effect::X_COST | ability_effect::TARGET) == ability_effect::X_COST {
        return None;
    }
    // A5: the source's repeatability budget is spent, or the turn's table
    // holds no cell left for a source it has not counted.
    if m.full || m.count(s.at) >= MAX_ACTIVATIONS {
        return None;
    }
    if s.walker() {
        return Some(loyalty_rank(s, ability));
    }
    let besides = match seat {
        Some(seat) => cost::besides_mana(s, ab, seat)?,
        None => 0,
    };
    Some(ORDINARY - i32::from(ab.cost) - besides)
}

/// The listed activation the A rules take, or the pass when nothing ranks as
/// worth taking (A4), the table is full (A5) or the list cannot be read.
///
/// A taken activation is recorded in `m` before it is answered, so the next
/// decision of the turn sees it (A5's budget, A1's redundant grant).
pub(super) fn choose(
    v: &SeatView<'_>,
    p: &Pending<'_>,
    b: &Board,
    m: &mut Acts,
    seat: Option<&Seat>,
    repeat: &TurnHistory,
    key: u64,
) -> Option<usize> {
    m.turn(v.turn());
    let o = v.options(p).ok()?;
    // The best candidate: its rank, its listed index, and what recording it
    // needs (A3 keeps the first of equal ranks).
    let mut best: Option<(i32, usize, &Source, u8)> = None;
    for i in 0..o.len() {
        if repeat.is_banned_at(p, key, i) {
            continue;
        }
        let Some(a) = o.get(i) else {
            continue;
        };
        if a.class != class::ACTIVATE {
            continue;
        }
        let Named::Object(at) = a.subject else {
            continue;
        };
        let Some(s) = b.source_at(at) else {
            continue;
        };
        let Some(r) = rank(s, a.ability, b, m, seat) else {
            continue;
        };
        if best.is_none_or(|(x, ..)| r > x) {
            best = Some((r, i, s, a.ability));
        }
    }
    let Some((_, i, s, ability)) = best else {
        // A4: nothing ranks as worth taking, so the frame's pass ends the turn.
        return pass(p);
    };
    if !m.note(s, ability) {
        // A5: the table holds no cell for this source, so nothing more is
        // activated this turn.
        return pass(p);
    }
    Some(i)
}

#[cfg(test)]
mod tests {
    use super::{Acts, Board, ability_effect};
    use super::{KILLS_WALKER, MINUS, ORDINARY, PLUS, ULTIMATE, ZERO, loyalty_rank, rank};
    use crate::hbot::board::Source;

    /// A walker with loyalty counters `loyalty` and the loyalty costs `ab`.
    fn walker(loyalty: u32, ab: [i8; 3]) -> Source {
        let mut s = Source::NONE;
        s.types = gx_compile::layout::types::PLANESWALKER;
        s.loyalty = loyalty;
        s.n_ab = 3;
        for (cell, &delta) in s.ab.iter_mut().zip(ab.iter()) {
            cell.loyalty = delta;
        }
        s
    }

    /// A1 (CR 702.122a): a vehicle that is a creature already is not crewed
    /// again; one that is none, and a mount, whose card is a creature, are.
    #[test]
    fn a_vehicle_that_is_a_creature_is_not_crewed_again() {
        let crew = |animated| {
            let mut s = Source::NONE;
            (s.n_ab, s.animated) = (1, animated);
            s.ab[0].crew = Some((0, 3));
            rank(&s, 0, &Board::EMPTY, &Acts::NEW, None)
        };
        assert_eq!(crew(false), Some(ORDINARY));
        assert_eq!(crew(true), None);
        let mut pump = Source::NONE;
        (pump.n_ab, pump.animated) = (1, true);
        assert_eq!(
            rank(&pump, 0, &Board::EMPTY, &Acts::NEW, None),
            Some(ORDINARY)
        );
    }

    /// A8 (CR 611.2, 107.3a): an untargeted effect is not given twice when the
    /// first time changed nothing on its source; one that grew it, aims at
    /// something or does more is. An `{X}` nothing targets is never paid.
    #[test]
    fn an_effect_that_changed_nothing_is_not_given_again() {
        let source = |effects| {
            let mut s = Source::NONE;
            (s.n_ab, s.size) = (1, (2, 2));
            (s.ab[0].grant, s.ab[0].effects) = (true, effects);
            s
        };
        let again = |effects, size| {
            let (mut m, mut s) = (Acts::NEW, source(effects));
            assert_eq!(rank(&s, 0, &Board::EMPTY, &m, None), Some(ORDINARY));
            assert!(m.note(&s, 0));
            s.size = size;
            rank(&s, 0, &Board::EMPTY, &m, None)
        };
        let buff = ability_effect::BUFF;
        assert_eq!(again(buff, (2, 2)), None);
        assert_eq!(again(buff, (3, 2)), Some(ORDINARY), "it grew");
        for more in [ability_effect::TARGET, ability_effect::DRAW] {
            assert_eq!(again(buff | more, (2, 2)), Some(ORDINARY));
        }
        let x = ability_effect::X_COST;
        assert_eq!(rank(&source(x), 0, &Board::EMPTY, &Acts::NEW, None), None);
        let aimed = source(x | ability_effect::TARGET);
        assert_eq!(
            rank(&aimed, 0, &Board::EMPTY, &Acts::NEW, None),
            Some(ORDINARY)
        );
    }

    /// A7 (CR 606.2, 606.4, 606.6): the bands, high to low, on a walker with
    /// 8 loyalty: ultimate, plus, zero, cheapest minus, and the minus that
    /// would kill it last, below every ordinary ability.
    #[test]
    fn loyalty_bands_rank_in_gorge_order() {
        let s = walker(8, [-7, -1, 2]);
        let ultimate = loyalty_rank(&s, 0);
        let minus = loyalty_rank(&s, 1);
        let plus = loyalty_rank(&s, 2);
        assert_eq!(ultimate, ULTIMATE, "the most negative cost is the ultimate");
        assert_eq!(plus, PLUS + 2, "a plus is its cost above the band floor");
        assert!(ultimate > plus, "an ultimate outranks a plus");
        assert!(plus > ZERO, "a plus outranks a zero");
        assert_eq!(ZERO, loyalty_rank(&walker(4, [-1, 0, 2]), 1), "a zero");
        assert!(ZERO > minus, "a zero outranks the other minuses");
        assert!(
            minus > ORDINARY,
            "a minus that leaves the walker alive outranks an ordinary ability"
        );

        // The cheapest minus ranks highest among the remaining minuses (the
        // walker's most negative cost is its ultimate, ranked above them).
        let m = walker(8, [-6, -2, -1]);
        assert!(loyalty_rank(&m, 2) > loyalty_rank(&m, 1));
        assert!(loyalty_rank(&m, 1) > ORDINARY);
        assert_eq!(loyalty_rank(&m, 2), MINUS - 1, "MINUS plus the cost");
        assert_eq!(loyalty_rank(&m, 0), ULTIMATE);

        // CR 704.5i: a minus that would take the last counter ranks below
        // every ordinary ability, even when it is the walker's ultimate.
        let k = walker(2, [-7, -2, 1]);
        assert_eq!(loyalty_rank(&k, 0), KILLS_WALKER);
        assert_eq!(loyalty_rank(&k, 1), KILLS_WALKER);
        assert!(
            loyalty_rank(&k, 1) < ORDINARY,
            "below every ordinary ability"
        );
    }
}
