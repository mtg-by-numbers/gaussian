//! The row types of the [`Board`](super::Board) tables (HB2): one row per kept
//! object, each a `Copy` value so a table is a fixed array.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`).

use gx_compile::layout::types::PLANESWALKER;
use gx_encode::facts::{ABILITIES, AbilityFacts};
use gx_encode::view::Place;

/// One battlefield permanent that prints an activated ability, as the
/// ability stage reads it (CR 602.1).
#[derive(Clone, Copy, Debug)]
pub(in crate::hbot) struct Source {
    /// Its position in [`SeatView::objects`], so an activation option finds it.
    pub at: u16,
    /// Its controller, relative to the viewer (0 the seat; CR 109.5).
    pub controller: u8,
    /// Its card types after layer 4 (CR 613.1d).
    pub types: u16,
    /// Its keywords after layer 6 (CR 613.1f): the A1 grant read.
    pub keywords: u64,
    /// Its power and toughness after layer 7 (CR 613.4), for the A8 read.
    pub size: (i16, i16),
    /// Its loyalty counters (CR 306.5c), 0 for a permanent that is not a
    /// planeswalker: the walker's whole loyalty, the A7 bands' yardstick. Read
    /// from the object's inline counter cells, where a planeswalker's loyalty
    /// always sits (a spent loyalty counter would spill past the three).
    pub loyalty: u32,
    /// The position of the permanent it is attached to, if any (CR 301.5).
    pub attached: Option<u16>,
    /// A1: [`Source::attached`] names a creature the seat controls.
    pub bearer_own: bool,
    /// A1: a creature now though its card is none: a vehicle crewed already
    /// (CR 702.122a, 301.7).
    pub animated: bool,
    /// It came under its controller's control this turn and has no haste (CR 302.6).
    pub sick: bool,
    /// Its printed abilities' facts, in printed order (CR 602.1).
    pub ab: [AbilityFacts; ABILITIES],
    /// How many of [`Source::ab`] are set.
    pub n_ab: u8,
}

impl Source {
    /// The empty row: no ability of any kind.
    pub const NONE: Source = Source {
        at: 0,
        controller: 0,
        types: 0,
        keywords: 0,
        size: (0, 0),
        loyalty: 0,
        attached: None,
        bearer_own: false,
        animated: false,
        sick: false,
        ab: [AbilityFacts::NONE; ABILITIES],
        n_ab: 0,
    };

    /// Whether it is a planeswalker (CR 306.1): every one of its abilities is
    /// a loyalty ability (CR 306.5d), so A7 ranks it.
    pub fn walker(&self) -> bool {
        self.types & PLANESWALKER != 0
    }

    /// Its loyalty cost this ability prints (CR 606.2), or 0 when it is not a
    /// loyalty ability.
    pub fn loyalty_cost(&self, ability: u8) -> i8 {
        if !self.walker() {
            return 0;
        }
        self.ab.get(usize::from(ability)).map_or(0, |a| a.loyalty)
    }

    /// A7: the most negative loyalty cost this walker prints, its ultimate
    /// (CR 606.2): the printed band rule needs no other fact.
    pub fn ultimate(&self) -> i8 {
        self.ab[..usize::from(self.n_ab)]
            .iter()
            .map(|a| a.loyalty)
            .min()
            .unwrap_or(0)
    }
}

/// The known cards a cast may be offered from, the cast stage's candidates:
/// the seat's hand (at most [`HAND_CARDS`]), its command zone, its own
/// graveyard (a flashback or yard permission, CR 702.34a, 601.3) and its own
/// cards in exile (an Adventure, CR 716.3d). A hundred-card deck's graveyard
/// plus its exile fits.
pub(in crate::hbot) const CAST_CARDS: usize = 160;

/// One hand card's printed facts, read once by the priority fill.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::hbot) struct Card {
    /// Its position in [`SeatView::objects`], so a play-land option finds it.
    pub at: u16,
    /// The printed mana value (CR 202.3); 0 for a land.
    pub mv: u8,
    /// The printed cost's coloured pips, W U B R G (CR 202.1).
    pub pips: [u8; 5],
    /// [`gx_encode::facts::kind`] bits of the printed face.
    pub kind: u8,
    /// What its mana abilities produce, [`produce`] bits (CR 605.1a).
    pub produces: u8,
    /// A mana ability adds a colour its controller chooses (CR 607.2).
    pub any_mana: bool,
}

impl Card {
    /// The empty row: no pips, no production, not a basic.
    pub const NONE: Card = Card {
        at: 0,
        mv: 0,
        pips: [0; 5],
        kind: 0,
        produces: 0,
        any_mana: false,
    };
}

/// One battlefield permanent that produces mana, as a colour bitmask.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::hbot) struct Producer {
    /// The colours it produces, [`produce::COLOURS`] bits.
    pub colours: u8,
    /// It can be tapped for a colour its controller chooses.
    pub any: bool,
}

/// One card a cast may be offered from, its printed facts and where it sits.
#[derive(Clone, Copy, Debug)]
pub(in crate::hbot) struct CastCard {
    /// Its position in [`SeatView::objects`], the action's subject.
    pub at: u16,
    /// The printed mana value (CR 202.3).
    pub mv: u8,
    /// The printed power (CR 208.1), 0 for a face with no P/T box.
    pub power: i16,
    /// [`gx_encode::facts::kind`] bits of the printed face.
    pub kind: u8,
    /// Its zone: the hand, the command zone, its owner's graveyard or exile.
    pub place: Place,
    /// Its mana value now, as `chars` derives it (CR 202.3, layer 0), the
    /// number `heuristic-v0`'s instant rule reads.
    pub mana_value: u8,
    /// Its card types now (`chars::types`), likewise.
    pub types: u16,
}

impl CastCard {
    /// The empty row: a card of no zone the fill keeps.
    pub const NONE: CastCard = CastCard {
        at: 0,
        mv: 0,
        power: 0,
        kind: 0,
        place: Place::Battlefield,
        mana_value: 0,
        types: 0,
    };
}

/// One battlefield creature, the combat fill (HB5).
///
/// The census is the only walk the combat stages take over the battlefield;
/// every attacker and blocker read after it is an array walk.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::hbot) struct Creature {
    /// Its position in [`SeatView::objects`], so an attack option finds it.
    pub at: u16,
    /// Its controller, relative to the viewer.
    pub controller: u8,
    /// Its public status bits.
    pub status: u16,
    /// Its power after layer 7.
    pub power: i16,
    /// Its toughness after layer 7.
    pub toughness: i16,
    /// Marked damage.
    pub damage: u16,
    /// Its keywords after layer 6 (`gx_view::chars::kw`).
    pub keywords: u64,
    /// Whether it is a commander (CR 903.3), for the commander clock.
    pub commander: bool,
    /// A rule makes it assign combat damage by its toughness (CR 510.1c).
    pub by_toughness: bool,
}
