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

use gx_compile::layout::types::{CREATURE, PLANESWALKER};
use gx_core::legal::class;
use gx_encode::facts::{ABILITIES, AbilityFacts, FaceFacts, kind, produce};
use gx_encode::view::{Named, Object, Place};
use gx_encode::{Pending, SeatView};
use gx_state::zone::status;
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

/// One battlefield permanent that prints an activated ability, as the
/// ability stage reads it (CR 602.1).
#[derive(Clone, Copy, Debug)]
pub(super) struct Source {
    /// Its position in [`SeatView::objects`], so an activation option finds it.
    pub at: u16,
    /// Its controller, relative to the viewer (0 the seat; CR 109.5).
    pub controller: u8,
    /// Its card types after layer 4 (CR 613.1d).
    pub types: u16,
    /// Its keywords after layer 6 (CR 613.1f): the A1 grant read.
    pub keywords: u64,
    /// Its loyalty counters (CR 306.5c), 0 for a permanent that is not a
    /// planeswalker: the walker's whole loyalty, the A7 bands' yardstick. Read
    /// from the object's inline counter cells, where a planeswalker's loyalty
    /// always sits (a spent loyalty counter would spill past the three).
    pub loyalty: u32,
    /// The position of the permanent it is attached to, if any (CR 301.5).
    pub attached: Option<u16>,
    /// A1: [`Source::attached`] names a creature the seat controls.
    pub bearer_own: bool,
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
        loyalty: 0,
        attached: None,
        bearer_own: false,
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
pub(super) const CAST_CARDS: usize = 160;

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

/// One card a cast may be offered from, its printed facts and where it sits.
#[derive(Clone, Copy, Debug)]
pub(super) struct CastCard {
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
        }; CREATURES],
        n_cre: 0,
        dmg: 0,
        ord: [0; TRIGGERS],
        n_ord: 0,
        own: [0; OWN_WORDS],
        overflow: false,
    };

    /// The priority fill: the seat's pool and producible mana, its hand cards' printed facts,
    /// the mana reserve, the known cards a cast may be offered from, the
    /// battlefield permanents that produce mana, the stack's foreign-spell
    /// census, and the battlefield permanents that print an activated ability,
    /// with the creature census rules A1 and A7 read, in one pass over
    /// [`SeatView::objects`].
    pub(super) fn priority(v: &SeatView<'_>, p: &Pending<'_>) -> Board {
        let mut b = Board::EMPTY;
        let f = v.seat_facts(0);
        for (cell, &n) in b.pool.iter_mut().zip(f.mana.iter()) {
            *cell = n;
        }
        // The pool, in every type including colourless and any type past the
        // six cells: generic mana pays any generic cost (CR 107.4b).
        b.producible = f
            .mana
            .iter()
            .fold(f.mana_other, |a, &n| a.saturating_add(n));
        for o in v.objects() {
            match o.place {
                Place::Hand if o.known => {
                    let Some(ff) = v.facts_of(&o, p) else {
                        continue;
                    };
                    b.note_reserve(ff);
                    b.note_cast(&o, ff);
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
                Place::Command if o.known && o.owner == 0 => {
                    let Some(ff) = v.facts_of(&o, p) else {
                        continue;
                    };
                    b.note_reserve(ff);
                    b.note_cast(&o, ff);
                }
                Place::Graveyard if o.known && o.zone_seat == Some(0) => {
                    if let Some(ff) = v.facts_of(&o, p) {
                        b.note_cast(&o, ff);
                    }
                }
                Place::Exile if o.known && o.owner == 0 => {
                    if let Some(ff) = v.facts_of(&o, p) {
                        b.note_cast(&o, ff);
                    }
                }
                Place::Battlefield => {
                    // The creature census needs no printed facts: a token
                    // prints none, and it is still a creature the seat can
                    // attach to (CR 111.1, 701.3a).
                    if o.types & CREATURE != 0
                        && o.controller == 0
                        && let Some(cell) = b.own_cre.get_mut(b.n_own)
                    {
                        *cell = o.at;
                        b.n_own += 1;
                    }
                    let Some(ff) = v.facts_of(&o, p) else {
                        continue;
                    };
                    if ff.produces != 0 || ff.produces_any {
                        if o.status & status::TAPPED == 0 {
                            // One source taps for one mana (CR 605.1a); a
                            // source that can make several colours still
                            // makes one.
                            b.producible = b.producible.saturating_add(1);
                        }
                        if b.n_prod >= PRODUCERS {
                            b.overflow = true;
                        } else {
                            b.prod[b.n_prod] = Producer {
                                colours: ff.produces & produce::COLOURS,
                                any: ff.produces_any,
                            };
                            b.n_prod += 1;
                        }
                    }
                    // Only a permanent with a non-mana ability is a source an
                    // activation option can name (CR 602.1): a land's mana
                    // abilities are paid by the engine and never listed here.
                    if !ff.abilities[..usize::from(ff.n_abilities)]
                        .iter()
                        .any(|a| !a.mana)
                    {
                        continue;
                    }
                    if b.n_src >= SOURCES {
                        b.overflow = true;
                        continue;
                    }
                    b.src[b.n_src] = Source {
                        at: o.at,
                        controller: o.controller,
                        types: o.types,
                        keywords: o.keywords,
                        loyalty: o
                            .counters
                            .iter()
                            .find(|c| c.0 == LOYALTY)
                            .map_or(0, |c| c.1),
                        attached: o.attached,
                        bearer_own: false,
                        ab: ff.abilities,
                        n_ab: ff.n_abilities,
                    };
                    b.n_src += 1;
                }
                Place::Stack => {
                    // CR 405.1: an object on the stack another seat controls.
                    // A spell is a card; an ability is a stack object with no
                    // card (CR 602.2a, 603.3), and a face-down spell's card is
                    // unknown to this seat while it is still a spell
                    // (CR 708.2), which its public status says.
                    let spell = o.card != 0 || o.status & status::FACE_DOWN != 0;
                    if spell && o.controller != 0 {
                        b.foreign_spell = true;
                    }
                }
                _ => {}
            }
        }
        // A1: an attachment's bearer is a creature of the seat's when its
        // position is one of the seat's own creatures. Read after the pass,
        // because the bearer may be listed before or after the attachment.
        for i in 0..b.n_src {
            let Some(at) = b.src[i].attached else {
                continue;
            };
            b.src[i].bearer_own = b.own_cre[..b.n_own].contains(&at);
        }
        b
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
    fn note_cast(&mut self, o: &Object, ff: &FaceFacts) {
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
    pub(super) fn combat(v: &SeatView<'_>, _p: &Pending<'_>) -> Board {
        let mut b = Board::EMPTY;
        for o in v.objects() {
            if o.place != Place::Battlefield || o.types & CREATURE == 0 {
                continue;
            }
            b.push_creature(&o);
        }
        b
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
        };
        self.n_cre += 1;
    }

    /// The target fill (CR 601.2c): the battlefield creatures the R1 to R7
    /// ranking reads, and the constant damage the spell or ability on the
    /// stack names ([`Board::dmg`], CR 120.3), in one pass over
    /// [`SeatView::objects`]. The stack is read for its printed amount only:
    /// an ability object carries no card, so its amount is 0 (`None` from
    /// [`SeatView::facts_of`]) and the plain ranking runs.
    pub(super) fn target(v: &SeatView<'_>, p: &Pending<'_>) -> Board {
        let mut b = Board::EMPTY;
        for o in v.objects() {
            if o.controller == 0 {
                b.mark_own(o.at);
            }
            match o.place {
                Place::Battlefield if o.types & CREATURE != 0 => b.push_creature(&o),
                Place::Stack => {
                    if let Some(f) = v.facts_of(&o, p) {
                        b.dmg = b.dmg.max(i32::from(f.face_damage));
                    }
                }
                _ => {}
            }
        }
        b
    }

    /// The trigger-order fill (CR 603.3b): the worth of each listed `ORDER`
    /// code's source, by option index, in one pass over
    /// [`SeatView::objects`].
    pub(super) fn trigger(v: &SeatView<'_>, p: &Pending<'_>) -> Board {
        let mut b = Board::EMPTY;
        let Ok(opts) = v.options(p) else {
            return b;
        };
        let mut at = [u16::MAX; TRIGGERS];
        for (i, a) in opts.iter().enumerate() {
            if a.class != class::ORDER {
                continue;
            }
            if i >= TRIGGERS {
                b.overflow = true;
                return b;
            }
            if let Named::Object(pos) = a.subject {
                at[i] = pos;
            }
            b.n_ord = i + 1;
        }
        if b.n_ord == 0 {
            return b;
        }
        for (pos, o) in v.objects().enumerate() {
            let pos = pos as u16;
            for (i, &want) in at.iter().take(b.n_ord).enumerate() {
                if want == pos {
                    b.ord[i] = worth(v, p, &o);
                }
            }
        }
        b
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
        i < POSITIONS
            && self
                .own
                .get(i / 64)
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
fn worth(v: &SeatView<'_>, p: &Pending<'_>, o: &Object) -> i32 {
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
