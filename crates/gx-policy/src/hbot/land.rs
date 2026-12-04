//! The land drop of `hbot` (HB2): ports gorge's `chooseLand` ranking
//! (`bots/botpolicy/cast.go:1373-1404`, rules L1 to L4) to this crate's seat
//! view and printed-facts table.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`); the rules
//! are tabled in [`super`].
//!
//! | Rule | Tie-break | Reason | CR |
//! |---|---|---|---|
//! | L1 | the land whose production covers the most of the hand's unmet colour need | the drop that feeds the largest colour gap unlocks the most castable cards | 305.1 |
//! | L2 | a basic wins | a basic unconditionally produces its colour and never enters tapped | 305.6 |
//! | L3 | fewer distinct colours wins | spend the least flexible source first and keep the flexible one in hand | 305.1 |
//! | L4 | the lowest listed index | no rule distinguishes them, and nothing here draws | 117.3d |
//!
//! The need is the printed pips of the known hand cards with a mana value
//! (CR 202.3) less what the seat already has: its pool plus every battlefield
//! permanent that produces mana (gorge's `availableColours`, not lands only).
//! A candidate's coverage is the number of unmet colours its production fills
//! ([`gx_encode::facts::produce`] is a colour set, so a dual fills two gaps
//! where a basic fills one); a source that adds a colour its controller
//! chooses covers every unmet colour.
//!
//! Two cases are out of reach of the seat view's facts: the printed-facts
//! table has no "enters and sacrifices" fact, so gorge's
//! never-a-land-that-will-not-stay clause is skipped (such a land is ranked
//! on its production like any other), and
//! [`SeatView::facts_of`](gx_encode::SeatView::facts_of) reads the card's
//! printed front face, so a play-land that names a back face (a modal
//! double-faced card) is ranked by the front face. The brief names no
//! follow-up for either.
//!
//! The pick is a pure function of the listed options and the board: no draw,
//! so L4 is the lowest index.

use gx_core::legal::operand::{Action, decode};
use gx_encode::facts::kind;
use gx_encode::view::Named;
use gx_encode::{Pending, SeatView};

use super::board::{Board, Card};

/// One candidate land's ranking key.
#[derive(Clone, Copy, Debug)]
struct Key {
    /// L1: how much of the hand's unmet colour need it covers.
    cover: u16,
    /// L2: the printed face is a basic.
    basic: bool,
    /// L3: how many distinct colours it produces.
    flex: u8,
}

impl Key {
    /// The key of the candidate `c` against the unmet need `unmet`.
    fn of(c: &Card, unmet: &[u16; 5]) -> Key {
        let mut cover = 0u16;
        for (k, &gap) in unmet.iter().enumerate() {
            if gap == 0 {
                continue;
            }
            if c.any_mana || c.produces & (1 << k) != 0 {
                cover = cover.saturating_add(1);
            }
        }
        let flex = if c.any_mana {
            5
        } else {
            u8::try_from(c.produces.count_ones()).unwrap_or(5)
        };
        Key {
            cover,
            basic: c.kind & kind::BASIC != 0,
            flex,
        }
    }

    /// Whether this key outranks `other`; a tie is kept by the earlier index.
    fn better(self, other: Key) -> bool {
        self.cover > other.cover
            || (self.cover == other.cover && self.basic && !other.basic)
            || (self.cover == other.cover && self.basic == other.basic && self.flex < other.flex)
    }
}

/// The listed play-land the L1 to L4 ranking picks, or `None` when the list
/// has none.
pub(super) fn choose(v: &SeatView<'_>, p: &Pending<'_>, b: &Board) -> Option<usize> {
    let o = v.options(p).ok()?;
    let unmet = b.unmet();
    let mut best: Option<(Key, usize)> = None;
    for (i, a) in o.iter().enumerate() {
        if !matches!(
            decode(p.codes.get(i).copied().unwrap_or(0)),
            Action::PlayLand { .. }
        ) {
            continue;
        }
        let Named::Object(at) = a.subject else {
            continue;
        };
        // A candidate the fill did not keep (a card outside the hand) reads
        // as no production, as gorge reads a zero-facts card; a table
        // overflow answers with the fallback before this ranking runs.
        let c = b.hand_at(at).unwrap_or(Card::NONE);
        let key = Key::of(&c, &unmet);
        if best.is_none_or(|(x, _)| key.better(x)) {
            best = Some((key, i));
        }
    }
    best.map(|(_, i)| i)
}
