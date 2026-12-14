//! The target stage of `hbot` (HB7).
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`); the rules
//! are tabled in [`super`]. The behaviour is gorge's `chooseTargets`
//! (`bots/botpolicy/target.go:600-657`, rules R1 to R7 there), ported here to
//! this crate's seat view and printed-facts table; the code and the docs are
//! gaussian's.
//!
//! | Rule | Answer | Reason | CR |
//! |---|---|---|---|
//! | R1 | never an option of the seat's own while any opposing option is listed | a target belonging to the seat is only ever the answer when the decision offers nothing else (a pump, an Aura, a recursion), so the seat's own permanents are never touched while an opponent's are offered | 601.2c |
//! | R2 | an opponent's battlefield creature over an opponent's face | the view cannot read what the effect does, so a face is a claim it cannot support: the face ranks neutrally below every creature's threat | 601.2c, 120.3 |
//! | R2' | when the spell on the stack names a constant damage ([`gx_encode::facts::FaceFacts::face_damage`]): first an opposing creature that may kill this seat and that the damage kills, then a face the damage is lethal to, then the most powerful opposing creature it kills | the amount makes the kill provable, so it outranks the plain scale; an unreadable amount is never treated as lethal | 120.3 |
//! | R3 | creatures rank by threat: power, remaining toughness, untapped, evasion keywords | a dying 4/1 is worth less than a healthy 3/3, and a tapped creature cannot block | 208.1, 509.1 |
//! | R4 | an unreadable option ranks lowest | an option the view lists no fact for (an ability object, a departed source) is a 0 score, never a panic | 400.2 |
//! | R7 | a tie goes to the lowest listed index; among tied players, to the seat next in turn order (`hbot-v1` keeps the lowest listed) | the list runs by seat number, so the first listed player is always seat 0 and a seat the bot has no reason to hit would be hit by every chooser alike; the next seat differs for each chooser, so the hits spread over the table (#5125) | 601.2c, 800.4 |
//! | R8 | a card chosen eight times this turn goes behind every other target that R1 lets through | a ring of permanents that exile one another comes round for ever, and each player must break it by another choice | 733.3 |
//! | — | when every option is the seat's own, its own most threatening creature | the only sensible aim of a boon | 601.2c |
//!
//! The ranking is one pass over the listed options against the board fill
//! ([`Board::target`], one walk of the seat view), then one pick: the best
//! opposing option, else the best own one. Nothing here reads a card's text,
//! draws, or allocates.
//!
//! Two differences from gorge, both named rather than hidden: R2's third tier
//! is not gated on the spare-mana reserve gorge proves before promoting it
//! (`hasSpareManaAfter`), because the damage amount a spell names is the only
//! fact this stage reads about its effect; and the removal tier gorge adds for
//! a non-creature permanent's mana value (`removalRanker`) is not ported, so an
//! opposing artifact or enchantment stays at R4's 0 rather than outranking a
//! face. Neither reaches a decision in the fixed decks: the only spell that
//! names a damage amount there targets players alone.

use gx_encode::view::{Named, Options};
use gx_encode::{Pending, SeatView};
use gx_state::zone::status;
use gx_view::chars::kw;

use super::aims::Aims;
use super::board::{Board, Creature};

/// The score offsets of R2''s three tiers, so a tier outranks everything in
/// the tier below it (a creature's [`threat`] is bounded far under the gap).
const TIER_THREAT: i32 = 1_000_000;
const TIER_FACE_LETHAL: i32 = 800_000;
const TIER_VALUE: i32 = 600_000;

/// What an untapped creature adds ([`threat`]): it can block (CR 509.1).
const UNTAPPED: i32 = 6;

/// What each evasion keyword adds ([`threat`]).
const FLYING: i32 = 16;
const DEATHTOUCH: i32 = 12;
const FIRST_STRIKE: i32 = 8;
const VIGILANCE: i32 = 6;
const REACH: i32 = 4;

/// One option's standing: its score, and whether it belongs to the deciding
/// seat (R1's only fact).
#[derive(Clone, Copy, Debug)]
struct Rank {
    score: i32,
    ours: bool,
}

impl Rank {
    /// An option the view cannot read (R4): the lowest rank, not ours.
    const UNREAD: Rank = Rank {
        score: 0,
        ours: false,
    };
}

/// The threat of an opposing creature (R3): power and remaining toughness
/// (CR 208.1), a bonus for an untapped one (CR 509.1), and one per evasion
/// keyword. Bare power would rank a dying 4/1 above a healthy 3/3.
fn threat(c: &Creature) -> i32 {
    let mut v =
        i32::from(c.power) * 3 + (i32::from(c.toughness) - i32::from(c.damage)).saturating_mul(2);
    if c.status & status::TAPPED == 0 {
        v = v.saturating_add(UNTAPPED);
    }
    if c.keywords & kw::FLYING != 0 {
        v = v.saturating_add(FLYING);
    }
    if c.keywords & kw::DEATHTOUCH != 0 {
        v = v.saturating_add(DEATHTOUCH);
    }
    if c.keywords & (kw::FIRST_STRIKE | kw::DOUBLE_STRIKE) != 0 {
        v = v.saturating_add(FIRST_STRIKE);
    }
    if c.keywords & kw::VIGILANCE != 0 {
        v = v.saturating_add(VIGILANCE);
    }
    if c.keywords & kw::REACH != 0 {
        v = v.saturating_add(REACH);
    }
    v
}

/// Whether the opposing creature `c` may kill this seat this round: it is
/// untapped and can attack, and one swing deals lethal combat damage to the
/// seat's current life (CR 119.1, 509.1). A life total the view does not
/// give reads as no provable threat, never as lethal.
fn may_kill_me(v: &SeatView<'_>, c: &Creature) -> bool {
    c.power > 0 && c.status & status::TAPPED == 0 && i32::from(c.power) >= v.seat_facts(0).life
}

/// One listed option's rank, from the board fill ([`Board::target`]).
fn rank(v: &SeatView<'_>, b: &Board, n: Named) -> Rank {
    match n {
        Named::Seat(0) => Rank {
            score: 0,
            ours: true,
        },
        Named::Seat(r) => {
            // R2': a face the readable damage makes lethal is the win line;
            // any other face ranks neutrally, below every board creature.
            let lethal = b.dmg > 0 && v.seat_facts(r).life <= b.dmg;
            Rank {
                score: if lethal { TIER_FACE_LETHAL } else { 0 },
                ours: false,
            }
        }
        Named::Object(at) => {
            if b.is_own(at) {
                // R1: the seat's own, read here so an all-own decision ranks
                // its own board (R3) instead of falling back to list order.
                return Rank {
                    score: b.row(at).map_or(0, |c| threat(&c)),
                    ours: true,
                };
            }
            // R4: not a battlefield creature the fill holds is a 0 score:
            // an opposing artifact or land, or a card in a zone the fill
            // does not keep.
            let Some(c) = b.row(at) else {
                return Rank::UNREAD;
            };
            Rank {
                score: hit(v, b, &c),
                ours: false,
            }
        }
        _ => Rank::UNREAD,
    }
}

/// An opposing creature's score: R2''s tiers over the plain threat.
fn hit(v: &SeatView<'_>, b: &Board, c: &Creature) -> i32 {
    let t = threat(c);
    let remaining = i32::from(c.toughness) - i32::from(c.damage);
    if b.dmg > 0 && remaining <= b.dmg {
        if may_kill_me(v, c) {
            return TIER_THREAT.saturating_add(t);
        }
        // R2': the most powerful creature the damage kills, over a face it
        // does not reach and over a creature it cannot kill.
        return TIER_VALUE.saturating_add(t);
    }
    t
}

/// The listed target R1 to R7 pick, or `None` when the list holds no option
/// the rules read. R8: a card chosen again and again this turn (`aims`) goes
/// behind every other listed target, but never for one of the seat's own (R1).
pub(super) fn choose(
    v: &SeatView<'_>,
    p: &Pending<'_>,
    b: &Board,
    aims: &mut Aims,
    next_seat: bool,
) -> Option<usize> {
    aims.turn(v.turn());
    let o = v.options(p).ok()?;
    let (top, mut i) = best(v, b, &o, next_seat, |_| true)?;
    if aims.tired(v, o.get(i)?.target)
        && let Some((other, j)) = best(v, b, &o, next_seat, |n| !aims.tired(v, n))
        && (top.ours || !other.ours)
    {
        i = j;
    }
    aims.note(v, o.get(i)?.target);
    Some(i)
}

/// The best listed target among those `open` lets through (R1 to R7).
fn best(
    v: &SeatView<'_>,
    b: &Board,
    o: &Options<'_, '_>,
    next_seat: bool,
    open: impl Fn(Named) -> bool,
) -> Option<(Rank, usize)> {
    let mut best: Option<(Rank, usize)> = None;
    let mut best_own: Option<(Rank, usize)> = None;
    for (i, a) in o.iter().enumerate() {
        if a.class != gx_core::legal::class::CHOOSE || !open(a.target) {
            continue;
        }
        let r = rank(v, b, a.target);
        // R7: only a strictly better score moves the pick, so a tie keeps the
        // lowest listed index, except that of two tied players the one nearer
        // in turn order goes first (unless `next_seat` is off: `hbot-v1`).
        let slot = if r.ours { &mut best_own } else { &mut best };
        let nearer = |at: usize| match (a.target, o.get(at).map(|x| x.target)) {
            (Named::Seat(new), Some(Named::Seat(old))) => next_seat && new < old,
            _ => false,
        };
        if slot.is_none_or(|(x, at)| r.score > x.score || (r.score == x.score && nearer(at))) {
            *slot = Some((r, i));
        }
    }
    // R1: an opposing option is never passed over for one of the seat's own.
    best.or(best_own)
}
