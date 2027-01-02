//! The fixed-array board `hbot` reads for one decision (HB2).
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`); the shape
//! follows gorge's in-walk board (`dirac/search/hbot/board.go:1-60`), written
//! here against this crate's seat view and printed-facts table.
//!
//! The view lists every object a seat may know, in four fixed zones then the
//! graveyards and the seat's hand. [`Board::priority`] walks that list once
//! and keeps what the priority stages read: the seat's hand cards (their
//! printed pips and land production), the mana in its pool and what its
//! untapped sources can still produce, the known cards a cast may be offered
//! from (the cast stage's candidates), the mana reserve, whether another
//! seat's spell is on the stack, every battlefield permanent that produces
//! mana, and every battlefield permanent that prints an activated ability
//! ([`Source`], HB4's ability stage, with the creature census rule A1's attach
//! tests read). [`Board::combat`] walks it once and keeps the battlefield
//! creatures only ([`Creature`], the census HB5 reads). [`Board::target`]
//! (HB7) walks it once and keeps the creatures, the constant damage the stack
//! names and which positions are the seat's own; [`Board::trigger`] (HB7)
//! walks it once and keeps the worth of each listed `ORDER` code's source.
//! Nothing here allocates; a table that fills up sets [`Board::overflow`] and
//! the caller answers with [`Heuristic`] instead.
//!
//! One fill per decision: a stage reads the table, never the object list, so
//! no stage walks the list once per listed option.
//!
//! [`Heuristic`]: crate::Heuristic

use gx_compile::layout::types::{CREATURE, LAND};
use gx_core::legal::class;
use gx_encode::facts::{FaceFacts, kind, produce};
use gx_encode::view::{Named, Object, Place, PriorityObj, TargetObj};
use gx_encode::{Pending, SeatView};
use gx_state::zone::status;
use gx_view::chars::kw;
use gx_view::sba_cand::counter::LOYALTY;

/// The hand cards the priority fill keeps: a hand is seven cards, and a
/// mulligan or a wheel can push it past ten, never past this in these decks.
pub(super) const HAND_CARDS: usize = 16;

/// The battlefield mana producers the priority fill keeps.
pub(super) const PRODUCERS: usize = 64;

/// The battlefield creatures the combat fill keeps.
pub(super) const CREATURES: usize = 64;

/// The listed `ORDER` codes the trigger-order fill ranks (one trigger each,
/// in list order).
const TRIGGERS: usize = 16;

/// The listed positions the target fill's own-object bitset covers: the
/// eight-seat layout's slot count, the most objects any view lists.
const POSITIONS: usize = gx_state::store::n8::S;

/// The words of [`Board::own`].
const OWN_WORDS: usize = POSITIONS.div_ceil(64);

/// The battlefield permanents that print an activated ability the priority
/// fill keeps (HB4). A board past it sets [`Board::overflow`]: the ability
/// stage answers with [`Heuristic`] rather than guess which sources it holds.
///
/// [`Heuristic`]: crate::Heuristic
pub(super) const SOURCES: usize = 32;

/// The seat's own battlefield creatures the priority fill keeps, by list
/// position: rule A1's two attach tests (is there a creature of the seat's at
/// all, and is the attachment on one). A board past it keeps the first
/// [`OWN_CREATURES`]; a creature the table drops only makes an attachment
/// look unattached to the seat, which declines nothing.
pub(super) const OWN_CREATURES: usize = 32;

mod rows;

pub(super) use rows::{CAST_CARDS, Card, CastCard, Creature, Producer, Source};
/// The fixed arrays one decision reads.
#[derive(Clone, Copy, Debug)]
pub(super) struct Board {
    /// The seat's mana pool, W U B R G (CR 106.4).
    pub pool: [u16; 5],
    /// The mana the seat can produce this turn: its pool plus one from each
    /// untapped battlefield source (CR 605.1a; the proposal's Q3).
    pub producible: u16,
    /// The printed mana value of the cheapest instant-speed card the seat may
    /// cast from its hand or the command zone: the mana reserve (CR 601.2).
    /// 0 when it holds none, which makes the reserve inert.
    pub reserve: u8,
    /// The stack holds a spell another seat controls (CR 405.1): what a
    /// counter needs. A face-down spell is a spell whose card is unknown.
    pub foreign_spell: bool,
    /// The lands the seat controls (the cost rules).
    pub lands: u16,
    /// The seat's hand cards.
    pub hand: [Card; HAND_CARDS],
    /// How many of [`Board::hand`] are set.
    pub n_hand: usize,
    /// The known cards a cast may be offered from, ascending by
    /// [`CastCard::at`].
    pub cast: [CastCard; CAST_CARDS],
    /// How many of [`Board::cast`] are set.
    pub n_cast: usize,
    /// The battlefield's mana producers.
    pub prod: [Producer; PRODUCERS],
    /// How many of [`Board::prod`] are set.
    pub n_prod: usize,
    /// The battlefield's ability sources (HB4).
    pub src: [Source; SOURCES],
    /// How many of [`Board::src`] are set (HB4).
    pub n_src: usize,
    /// The seat's own battlefield creatures, by list position (HB4).
    pub own_cre: [u16; OWN_CREATURES],
    /// How many of [`Board::own_cre`] are set (HB4).
    pub n_own: usize,
    /// The battlefield's creatures (HB5).
    pub cre: [Creature; CREATURES],
    /// How many of [`Board::cre`] are set (HB5).
    pub n_cre: usize,
    /// The constant damage the spell or ability on the stack can put on a
    /// face ([`gx_encode::facts::FaceFacts::face_damage`], CR 120.3), 0 when
    /// the stack names no readable amount (the target fill).
    pub dmg: i32,
    /// The worth of each listed `ORDER` code's source, by option index
    /// ([`Board::trigger`]): `30 + 4 * power` for a creature, else its mana
    /// value (the trigger-order fill).
    pub ord: [i32; TRIGGERS],
    /// How many of [`Board::ord`] are set.
    pub n_ord: usize,
    /// Which listed positions a permanent of the deciding seat's (`at` bit,
    /// target fill): R1's only fact, and the one a non-creature target needs.
    pub own: [u64; OWN_WORDS],
    /// Live word prefix of [`Board::own`] cleared by [`Board::target`].
    pub own_words: usize,
    /// A table filled up: the caller answers with [`Heuristic`] instead.
    ///
    /// [`Heuristic`]: crate::Heuristic
    pub overflow: bool,
}

impl Board {
    /// The empty board: nothing read, nothing overflowed.
    pub const EMPTY: Board = Board {
        pool: [0; 5],
        producible: 0,
        reserve: 0,
        foreign_spell: false,
        lands: 0,
        hand: [Card::NONE; HAND_CARDS],
        n_hand: 0,
        cast: [CastCard::NONE; CAST_CARDS],
        n_cast: 0,
        prod: [Producer {
            colours: 0,
            any: false,
        }; PRODUCERS],
        n_prod: 0,
        src: [Source::NONE; SOURCES],
        n_src: 0,
        own_cre: [0; OWN_CREATURES],
        n_own: 0,
        cre: [Creature {
            at: 0,
            controller: 0,
            status: 0,
            power: 0,
            toughness: 0,
            damage: 0,
            keywords: 0,
            commander: false,
            by_toughness: false,
        }; CREATURES],
        n_cre: 0,
        dmg: 0,
        ord: [0; TRIGGERS],
        n_ord: 0,
        own: [0; OWN_WORDS],
        own_words: 0,
        overflow: false,
    };

    /// Resets the scalar headers and table lengths in-place without zeroing the
    /// fixed-size backing arrays (each table is read only up to its `n_*` length;
    /// `target` clears `own` and `trigger` clears `ord`).
    fn reset(&mut self) {
        self.pool = [0; 5];
        self.producible = 0;
        self.reserve = 0;
        self.foreign_spell = false;
        self.lands = 0;
        self.n_hand = 0;
        self.n_cast = 0;
        self.n_prod = 0;
        self.n_src = 0;
        self.n_own = 0;
        self.n_cre = 0;
        self.dmg = 0;
        self.n_ord = 0;
        self.overflow = false;
    }

    /// The priority fill: the seat's pool and producible mana, its hand cards' printed facts,
    /// the mana reserve, the known cards a cast may be offered from, the
    /// battlefield permanents that produce mana, the stack's foreign-spell
    /// census, and the battlefield permanents that print an activated ability,
    /// with the creature census rules A1 and A7 read, in one pass over
    /// [`SeatView::objects`].
    pub(super) fn priority(&mut self, v: &SeatView<'_>, p: &Pending<'_>, need_sources: bool) {
        self.reset();
        let f = v.seat_facts(0);
        for (cell, &n) in self.pool.iter_mut().zip(f.mana.iter()) {
            *cell = n;
        }
        // The pool, in every type including colourless and any type past the
        // six cells: generic mana pays any generic cost (CR 107.4b).
        self.producible = f
            .mana
            .iter()
            .fold(f.mana_other, |a, &n| a.saturating_add(n));
        v.for_each_priority_obj(|o| match o.place {
            Place::Hand if o.known => {
                let Some(ff) = facts_of_priority(&o, p) else {
                    return;
                };
                self.note_reserve(ff);
                self.note_cast(&o, ff);
                if self.n_hand >= HAND_CARDS {
                    self.overflow = true;
                    return;
                }
                self.hand[self.n_hand] = Card {
                    at: o.at,
                    mv: ff.mv,
                    pips: ff.pips,
                    kind: ff.kind,
                    produces: ff.produces & produce::COLOURS,
                    any_mana: ff.produces_any,
                };
                self.n_hand += 1;
            }
            Place::Command if o.known => {
                let Some(ff) = facts_of_priority(&o, p) else {
                    return;
                };
                self.note_reserve(ff);
                self.note_cast(&o, ff);
            }
            Place::Graveyard if o.known => {
                if let Some(ff) = facts_of_priority(&o, p) {
                    self.note_cast(&o, ff);
                }
            }
            Place::Exile if o.known => {
                if let Some(ff) = facts_of_priority(&o, p) {
                    self.note_cast(&o, ff);
                }
            }
            Place::Battlefield => self.note_battlefield(v, p, &o, need_sources),
            Place::Stack => {
                // CR 405.1: an object on the stack another seat controls.
                // A spell is a card; an ability is a stack object with no
                // card (CR 602.2a, 603.3), and a face-down spell's card is
                // unknown to this seat while it is still a spell
                // (CR 708.2), which its public status says.
                let spell = o.card != 0 || o.status & status::FACE_DOWN != 0;
                if spell && o.controller != 0 {
                    self.foreign_spell = true;
                }
            }
            _ => {}
        });
        // A1: an attachment's bearer is a creature of the seat's when its
        // position is one of the seat's own creatures. Read after the pass,
        // because the bearer may be listed before or after the attachment.
        if need_sources {
            for i in 0..self.n_src {
                let Some(at) = self.src[i].attached else {
                    continue;
                };
                self.src[i].bearer_own = self.own_cre[..self.n_own].contains(&at);
            }
        }
    }

    /// Keeps what the priority fill reads of one battlefield permanent `o`:
    /// the seat's creature census, the mana producers and the sources of an
    /// activated ability.
    fn note_battlefield(
        &mut self,
        v: &SeatView<'_>,
        p: &Pending<'_>,
        o: &PriorityObj,
        need_sources: bool,
    ) {
        self.lands += u16::from(o.controller == 0 && o.types & LAND != 0);
        // The creature census needs no printed facts: a token
        // prints none, and it is still a creature the seat can
        // attach to (CR 111.1, 701.3a).
        if need_sources
            && o.types & CREATURE != 0
            && o.controller == 0
            && let Some(cell) = self.own_cre.get_mut(self.n_own)
        {
            *cell = o.at;
            self.n_own += 1;
        }
        let Some(ff) = facts_of_priority(o, p) else {
            return;
        };
        if ff.produces != 0 || ff.produces_any {
            if o.status & status::TAPPED == 0 {
                // One source taps for one mana (CR 605.1a); a
                // source that can make several colours still
                // makes one.
                self.producible = self.producible.saturating_add(1);
            }
            if self.n_prod >= PRODUCERS {
                self.overflow = true;
            } else {
                self.prod[self.n_prod] = Producer {
                    colours: ff.produces & produce::COLOURS,
                    any: ff.produces_any,
                };
                self.n_prod += 1;
            }
        }
        // Only a permanent with a non-mana ability is a source an
        // activation option can name (CR 602.1): a land's mana
        // abilities are paid by the engine and never listed here.
        if !ff.abilities[..usize::from(ff.n_abilities)]
            .iter()
            .any(|a| !a.mana)
        {
            return;
        }
        if self.n_src >= SOURCES {
            self.overflow = true;
            return;
        }
        // When no ACTIVATE code is listed, `ability::choose` cannot run; keep
        // exact `n_src` overflow tracking while skipping full `object_at`.
        if !need_sources {
            self.n_src += 1;
            return;
        }
        let Some(full) = v.object_at(o.at) else {
            return;
        };
        self.src[self.n_src] = Source {
            at: o.at,
            controller: o.controller,
            types: o.types,
            keywords: full.keywords,
            size: (full.power, full.toughness),
            loyalty: full
                .counters
                .iter()
                .find(|c| c.0 == LOYALTY)
                .map_or(0, |c| c.1),
            attached: full.attached,
            bearer_own: false,
            sick: o.status & status::SICK != 0 && full.keywords & kw::HASTE == 0,
            animated: o.types & CREATURE != 0 && ff.kind & kind::CREATURE == 0,
            ab: ff.abilities,
            n_ab: ff.n_abilities,
        };
        self.n_src += 1;
    }

    /// Keeps `ff`'s mana value as the reserve when `ff` is an instant-speed
    /// card the seat may cast and it is the cheapest one (CR 702.8a; gorge's
    /// `reserve()`).
    fn note_reserve(&mut self, ff: &FaceFacts) {
        let instant_speed = ff.kind & (kind::INSTANT | kind::FLASH) != 0;
        if instant_speed && ff.mv > 0 && (self.reserve == 0 || ff.mv < self.reserve) {
            self.reserve = ff.mv;
        }
    }

    /// Keeps the cast row of `o`, a known card in a zone a cast may be offered
    /// from.
    fn note_cast(&mut self, o: &PriorityObj, ff: &FaceFacts) {
        if self.n_cast >= CAST_CARDS {
            self.overflow = true;
            return;
        }
        self.cast[self.n_cast] = CastCard {
            at: o.at,
            mv: ff.mv,
            power: ff.power,
            kind: ff.kind,
            place: o.place,
            mana_value: o.mana_value,
            types: o.types,
        };
        self.n_cast += 1;
    }

    /// The combat fill: battlefield creatures only, in one pass over
    /// [`SeatView::objects`].
    pub(super) fn combat(&mut self, v: &SeatView<'_>, _p: &Pending<'_>) {
        self.reset();
        v.for_each_in(Place::Battlefield, |o| {
            if o.types & CREATURE != 0 {
                self.push_creature(&o);
            }
        });
    }

    /// The source listed at `at`, if the fill kept it.
    pub(super) fn source_at(&self, at: u16) -> Option<&Source> {
        self.src[..self.n_src].iter().find(|s| s.at == at)
    }

    /// The census row of the creature listed at `at`, its identity for the
    /// combat stages' declared mask.
    pub(super) fn creature_index(&self, at: u16) -> Option<usize> {
        self.cre[..self.n_cre].iter().position(|c| c.at == at)
    }

    /// One battlefield creature into [`Board::cre`], counting an overflow.
    fn push_creature(&mut self, o: &Object) {
        if self.n_cre >= CREATURES {
            self.overflow = true;
            return;
        }
        self.cre[self.n_cre] = Creature {
            at: o.at,
            controller: o.controller,
            status: o.status,
            power: o.power,
            toughness: o.toughness,
            damage: o.damage,
            keywords: o.keywords,
            commander: o.commander,
            by_toughness: o.by_toughness,
        };
        self.n_cre += 1;
    }

    /// The target fill (CR 601.2c): the battlefield creatures the R1 to R7
    /// ranking reads, and the constant damage the spell or ability on the
    /// stack names ([`Board::dmg`], CR 120.3), in one pass over
    /// [`SeatView::for_each_target_obj`]. The stack is read for its printed
    /// amount only: an ability object carries no card, so its amount is 0 and
    /// the plain ranking runs.
    pub(super) fn target(&mut self, v: &SeatView<'_>, p: &Pending<'_>) {
        self.reset();
        let n_words = v.object_count().div_ceil(64).min(OWN_WORDS);
        if let Some(prefix) = self.own.get_mut(..n_words) {
            prefix.fill(0);
        }
        self.own_words = n_words;
        v.for_each_target_obj(|o| match o {
            TargetObj::Creature {
                at,
                controller,
                status,
                power,
                toughness,
                damage,
                keywords,
                commander,
                by_toughness,
            } => {
                if controller == 0 {
                    self.mark_own(at);
                }
                let Some(dst) = self.cre.get_mut(self.n_cre) else {
                    self.overflow = true;
                    return;
                };
                *dst = Creature {
                    at,
                    controller,
                    status,
                    power,
                    toughness,
                    damage,
                    keywords,
                    commander,
                    by_toughness,
                };
                self.n_cre += 1;
            }
            TargetObj::StackCard { at, own, card } => {
                if own {
                    self.mark_own(at);
                }
                if let Some(f) = p.facts.and_then(|ft| ft.get(card, 0)) {
                    self.dmg = self.dmg.max(i32::from(f.face_damage));
                }
            }
            TargetObj::OwnOther { at } => {
                self.mark_own(at);
            }
        });
    }

    /// The trigger-order fill (CR 603.3b): the worth of each listed `ORDER`
    /// code's source, by option index, in one pass over
    /// [`SeatView::objects`].
    pub(super) fn trigger(&mut self, v: &SeatView<'_>, p: &Pending<'_>) {
        self.reset();
        let Ok(opts) = v.options(p) else {
            return;
        };
        let mut at = [u16::MAX; TRIGGERS];
        for (i, a) in opts.iter().enumerate() {
            if a.class != class::ORDER {
                continue;
            }
            if i >= TRIGGERS {
                self.overflow = true;
                return;
            }
            if let Named::Object(pos) = a.subject {
                at[i] = pos;
            }
            self.n_ord = i + 1;
        }
        if self.n_ord == 0 {
            return;
        }
        self.ord[..self.n_ord].fill(0);
        for (i, &want) in at.iter().take(self.n_ord).enumerate() {
            if want != u16::MAX
                && let Some(o) = v.object_at(want)
            {
                self.ord[i] = worth(v, p, &o);
            }
        }
    }

    /// Mark the listed position `at` as the deciding seat's own.
    fn mark_own(&mut self, at: u16) {
        let i = usize::from(at);
        if i < POSITIONS
            && let Some(w) = self.own.get_mut(i / 64)
        {
            *w |= 1 << (i % 64);
        }
    }

    /// Whether the listed position `at` is an object of the deciding seat's.
    pub(super) fn is_own(&self, at: u16) -> bool {
        let i = usize::from(at);
        let w_idx = i / 64;
        w_idx < self.own_words
            && self
                .own
                .get(w_idx)
                .is_some_and(|w| w & (1 << (i % 64)) != 0)
    }

    /// The battlefield creature the fill kept for position `at`.
    pub(super) fn row(&self, at: u16) -> Option<Creature> {
        self.cre[..self.n_cre].iter().find(|c| c.at == at).copied()
    }

    /// The hand row listed `at`, if the fill kept it.
    pub(super) fn hand_at(&self, at: u16) -> Option<Card> {
        self.hand[..self.n_hand]
            .iter()
            .find(|c| c.at == at)
            .copied()
    }

    /// The cast row listed at `at`, if the fill kept it: a binary search of the
    /// table's ascending positions, never a walk per candidate.
    pub(super) fn cast_at(&self, at: u16) -> Option<CastCard> {
        let rows = &self.cast[..self.n_cast];
        rows.binary_search_by_key(&at, |c| c.at)
            .ok()
            .map(|i| rows[i])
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

/// The worth of a trigger's source (gorge's `cardWorth`): `30 + 4 * power`
/// for a creature (CR 208.1), else its mana value (CR 202.3). A source that
/// has left the battlefield reads its printed power, so a dies trigger ranks
/// the creature that died.
pub(super) fn worth(v: &SeatView<'_>, p: &Pending<'_>, o: &Object) -> i32 {
    if o.types & CREATURE == 0 {
        return i32::from(o.mana_value);
    }
    let power = if o.place == Place::Battlefield {
        i32::from(o.power)
    } else {
        v.facts_of(o, p).map_or(0, |f| i32::from(f.power))
    };
    30 + 4 * power
}

#[inline]
fn facts_of_priority<'t>(o: &PriorityObj, p: &Pending<'t>) -> Option<&'t FaceFacts> {
    if !o.known || o.card == 0 {
        return None;
    }
    p.facts?.get(o.card, 0)
}
