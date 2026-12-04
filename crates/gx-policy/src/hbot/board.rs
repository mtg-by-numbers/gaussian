//! The fixed-array board `hbot` reads for one decision (HB2).
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`); the shape
//! follows gorge's in-walk board (`dirac/search/hbot/board.go:1-60`), written
//! here against this crate's seat view and printed-facts table.
//!
//! The view lists every object a seat may know, in four fixed zones then the
//! graveyards and the seat's hand. [`Board::priority`] walks that list once
//! and keeps what the priority stages read: the seat's hand cards (their
//! printed pips and land production), the mana in its pool, and every
//! battlefield permanent that produces mana. [`Board::combat`] walks it once
//! and keeps the battlefield creatures only ([`Creature`], the census HB5
//! reads). Nothing here allocates; a table that fills up sets
//! [`Board::overflow`] and the caller answers with [`Heuristic`] instead.
//!
//! [`Heuristic`]: crate::Heuristic

use gx_compile::layout::types::CREATURE;
use gx_encode::facts::produce;
use gx_encode::view::Place;
use gx_encode::{Pending, SeatView};

/// The hand cards the priority fill keeps: a hand is seven cards, and a
/// mulligan or a wheel can push it past ten, never past this in these decks.
pub(super) const HAND_CARDS: usize = 16;

/// The battlefield mana producers the priority fill keeps.
pub(super) const PRODUCERS: usize = 64;

/// The battlefield creatures the combat fill keeps.
pub(super) const CREATURES: usize = 64;

/// One hand card's printed facts, read once by the priority fill.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Card {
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
pub(super) struct Producer {
    /// The colours it produces, [`produce::COLOURS`] bits.
    pub colours: u8,
    /// It can be tapped for a colour its controller chooses.
    pub any: bool,
}

/// One battlefield creature, the combat fill (HB5).
///
/// The census is the only walk the combat stages take over the battlefield;
/// every attacker and blocker read after it is an array walk.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Creature {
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
}

/// The fixed arrays one decision reads.
#[derive(Clone, Copy, Debug)]
pub(super) struct Board {
    /// The seat's mana pool, W U B R G (CR 106.4).
    pub pool: [u16; 5],
    /// The seat's hand cards.
    pub hand: [Card; HAND_CARDS],
    /// How many of [`Board::hand`] are set.
    pub n_hand: usize,
    /// The battlefield's mana producers.
    pub prod: [Producer; PRODUCERS],
    /// How many of [`Board::prod`] are set.
    pub n_prod: usize,
    /// The battlefield's creatures (HB5).
    pub cre: [Creature; CREATURES],
    /// How many of [`Board::cre`] are set (HB5).
    pub n_cre: usize,
    /// A table filled up: the caller answers with [`Heuristic`] instead.
    ///
    /// [`Heuristic`]: crate::Heuristic
    pub overflow: bool,
}

impl Board {
    /// The empty board: nothing read, nothing overflowed.
    pub const EMPTY: Board = Board {
        pool: [0; 5],
        hand: [Card::NONE; HAND_CARDS],
        n_hand: 0,
        prod: [Producer {
            colours: 0,
            any: false,
        }; PRODUCERS],
        n_prod: 0,
        cre: [Creature {
            at: 0,
            controller: 0,
            status: 0,
            power: 0,
            toughness: 0,
            damage: 0,
            keywords: 0,
            commander: false,
        }; CREATURES],
        n_cre: 0,
        overflow: false,
    };

    /// The priority fill: the seat's pool, its hand cards' printed facts, and
    /// the battlefield permanents that produce mana, in one pass over
    /// [`SeatView::objects`].
    pub(super) fn priority(v: &SeatView<'_>, p: &Pending<'_>) -> Board {
        let mut b = Board::EMPTY;
        let f = v.seat_facts(0);
        for (cell, &n) in b.pool.iter_mut().zip(f.mana.iter()) {
            *cell = n;
        }
        for o in v.objects() {
            match o.place {
                Place::Hand if o.known => {
                    let Some(ff) = v.facts_of(&o, p) else {
                        continue;
                    };
                    if b.n_hand >= HAND_CARDS {
                        b.overflow = true;
                        continue;
                    }
                    b.hand[b.n_hand] = Card {
                        at: o.at,
                        mv: ff.mv,
                        pips: ff.pips,
                        kind: ff.kind,
                        produces: ff.produces & produce::COLOURS,
                        any_mana: ff.produces_any,
                    };
                    b.n_hand += 1;
                }
                Place::Battlefield => {
                    let Some(ff) = v.facts_of(&o, p) else {
                        continue;
                    };
                    if ff.produces == 0 && !ff.produces_any {
                        continue;
                    }
                    if b.n_prod >= PRODUCERS {
                        b.overflow = true;
                        continue;
                    }
                    b.prod[b.n_prod] = Producer {
                        colours: ff.produces & produce::COLOURS,
                        any: ff.produces_any,
                    };
                    b.n_prod += 1;
                }
                _ => {}
            }
        }
        b
    }

    /// The combat fill: battlefield creatures only, in one pass over
    /// [`SeatView::objects`].
    pub(super) fn combat(v: &SeatView<'_>, _p: &Pending<'_>) -> Board {
        let mut b = Board::EMPTY;
        for o in v.objects() {
            if o.place != Place::Battlefield || o.types & CREATURE == 0 {
                continue;
            }
            if b.n_cre >= CREATURES {
                b.overflow = true;
                continue;
            }
            b.cre[b.n_cre] = Creature {
                at: o.at,
                controller: o.controller,
                status: o.status,
                power: o.power,
                toughness: o.toughness,
                damage: o.damage,
                keywords: o.keywords,
                commander: o.commander,
            };
            b.n_cre += 1;
        }
        b
    }

    /// The census row of the creature listed at `at`, its identity for the
    /// combat stages' declared mask.
    pub(super) fn creature_index(&self, at: u16) -> Option<usize> {
        self.cre[..self.n_cre].iter().position(|c| c.at == at)
    }

    /// The hand row listed at `at`, if the fill kept it.
    pub(super) fn hand_at(&self, at: u16) -> Option<Card> {
        self.hand[..self.n_hand]
            .iter()
            .find(|c| c.at == at)
            .copied()
    }

    /// The hand's colour need, per colour: the pips of the known hand cards
    /// with a mana value (a land adds none, CR 202.3) less what the seat
    /// already has, the pool plus the battlefield's production. Never below
    /// zero.
    pub(super) fn unmet(&self) -> [u16; 5] {
        let mut need = [0u16; 5];
        for c in &self.hand[..self.n_hand] {
            if c.mv == 0 {
                continue;
            }
            for (k, &n) in c.pips.iter().enumerate() {
                if let Some(cell) = need.get_mut(k) {
                    *cell = cell.saturating_add(u16::from(n));
                }
            }
        }
        let mut avail = self.pool;
        for p in &self.prod[..self.n_prod] {
            for (k, cell) in avail.iter_mut().enumerate() {
                if p.any || p.colours & (1 << k) != 0 {
                    *cell = cell.saturating_add(1);
                }
            }
        }
        core::array::from_fn(|k| need.get(k).copied().unwrap_or(0).saturating_sub(avail[k]))
    }
}
