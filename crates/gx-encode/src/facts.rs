//! `gx-encode::facts`: the printed facts of a card face, as one table a
//! policy reads (HB1b).
//!
//! Design: [26-policies.md](../../../docs/hld/26-policies.md) (proposal
//! §3.2 Q2, the default-policy port); the reads are [`Program`]'s own
//! (`face`, `spell`, `ability`, `flex_pips`), so the table is compiled card
//! data and never the card text.
//!
//! A heuristic bot asks questions its seat view cannot answer in one read:
//! the printed mana value, the coloured pips of the cost, whether the face
//! is a creature, a land, an instant or a basic, what a spell does
//! ([`kind::COUNTER`], [`kind::REMOVAL`], [`kind::TRICK`]), what a mana
//! ability produces, and — per activated ability — its mana cost, whether it
//! is a mana ability, its loyalty change, and whether it attaches or grants.
//! [`CardFacts::build`] reads all of it once, at construction; every read
//! afterwards is an index and a copy.
//!
//! The table is card data, not an observation: it says what the card prints,
//! never what an object is now (that is `chars`, and the [`crate::SeatView`]).
//! A policy reaches it only for an object its view knows
//! ([`crate::SeatView::facts_of`]): the fence.
//!
//! An effect class is set only from a shape this module classifies. A shape
//! it does not classify reads 0 — no class — never a guess: a bot that
//! believes a wrong "removal" is worse than a bot that does not know.

use gx_core::control::activate::MAX_ABILITIES;
use gx_prog::filter::{SUBTYPE_CELLS, Subtypes};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Ctx, Instr, Opcode};
use gx_prog::part::{self, Does, Takes, from};
use gx_prog::spell::{Ability, FlexPip, Leg, On, Spell, Timing, leg};
use gx_prog::subtype_kinds::ty;
use gx_state::event::mana;
use gx_view::act_sets::{given_ability, own_count};
use gx_view::ce::part::{Program, zone_bit};
use gx_view::chars::{kw, printed_face};
use gx_view::sba_cand::counter;
use gx_view::sba_cand::ty::BASIC;

/// Maximum triggered abilities scanned per face in [`CardFacts::build`].
const MAX_TRIGGERS: u8 = 16;

/// Activated abilities one [`FaceFacts`] holds; the program lets a face have up to [`MAX_ABILITIES`].
pub const ABILITIES: usize = 8;

/// What a face's spell is, one bit per class.
///
/// Each bit names the IR shape that sets it; a shape this module does not
/// classify leaves its bit 0.
pub mod kind {
    /// The printed face is a creature (its card-type bit, CR 205.2a).
    pub const CREATURE: u8 = 1;
    /// The printed face is an instant (its card-type bit, CR 205.2a).
    pub const INSTANT: u8 = 1 << 1;
    /// The printed face has keyword flash (CR 702.8a).
    pub const FLASH: u8 = 1 << 2;
    /// The printed face has the supertype basic (CR 205.4a): a basic land.
    pub const BASIC: u8 = 1 << 3;
    /// The spell's effect routine holds a `COUNTER` op (CR 701.5a): it
    /// counters a spell on the stack.
    pub const COUNTER: u8 = 1 << 4;
    /// The spell is an instant with an `ADD_EFFECT` continuous effect and a
    /// target that may be a creature (CR 611.2, 613.4): a combat trick. Its
    /// P/T size is not carried.
    pub const TRICK: u8 = 1 << 5;
    /// The spell's effect routine holds a `DESTROY`, `EXILE` or `DEAL_DAMAGE`
    /// op (CR 701.8, 406.2, 120.3): it can take a permanent off the
    /// battlefield, or damage it.
    pub const REMOVAL: u8 = 1 << 6;
    /// The printed face is a land (its card-type bit, CR 205.2a).
    pub const LAND: u8 = 1 << 7;
}

/// Compiled-IR functional effect bits on a card face (`rows/3`).
///
/// Bits 0..7 mirror [`kind`]; bits 8..23 classify compiled IR opcodes,
/// triggers, statics, and printed keywords without text heuristics.
pub mod effect {
    /// Mirrors [`super::kind::CREATURE`] (bit 0).
    pub const CREATURE: u32 = 1 << 0;
    /// Mirrors [`super::kind::INSTANT`] (bit 1).
    pub const INSTANT: u32 = 1 << 1;
    /// Mirrors [`super::kind::FLASH`] (bit 2).
    pub const FLASH: u32 = 1 << 2;
    /// Mirrors [`super::kind::BASIC`] (bit 3).
    pub const BASIC: u32 = 1 << 3;
    /// Mirrors [`super::kind::COUNTER`] (bit 4).
    pub const COUNTER: u32 = 1 << 4;
    /// Mirrors [`super::kind::TRICK`] (bit 5).
    pub const TRICK: u32 = 1 << 5;
    /// Mirrors [`super::kind::REMOVAL`] (bit 6).
    pub const REMOVAL: u32 = 1 << 6;
    /// Mirrors [`super::kind::LAND`] (bit 7).
    pub const LAND: u32 = 1 << 7;
    /// `Opcode::Draw` in spell, activated ability, or trigger (bit 8).
    pub const DRAW: u32 = 1 << 8;
    /// Non-land mana producer (`AddMana` / mana ability) or land ramp
    /// (`Search` + `PutOntoBattlefield`) (bit 9).
    pub const RAMP: u32 = 1 << 9;
    /// Board wipe: `ForEachObj` combined with `Destroy` / `DestroyNoRegen` /
    /// `Exile` / `DealDamage` / `Sacrifice` (bit 10).
    pub const WIPE: u32 = 1 << 10;
    /// `Opcode::Search` (bit 11).
    pub const TUTOR: u32 = 1 << 11;
    /// `Opcode::CreateToken`, `Opcode::CreateTokenCopy`, or
    /// `Opcode::CreateTokenCopyTapped` (bit 12).
    pub const TOKEN: u32 = 1 << 12;
    /// `Opcode::GainLife` (bit 13).
    pub const LIFE_GAIN: u32 = 1 << 13;
    /// `Opcode::LoseLife`, or damage targeting players / `ForEachSeat` (bit 14).
    pub const LIFE_DRAIN: u32 = 1 << 14;
    /// `+1/+1` counters (`AddCounters`) or creature-buffing `AddEffect` (bit 15).
    pub const BUFF_PUMP: u32 = 1 << 15;
    /// `Opcode::Discard` or `Opcode::Mill` (bit 16).
    pub const DISCARD_MILL: u32 = 1 << 16;
    /// Graveyard recursion (`Move` / `PutOntoBattlefield` / `Cast` with a
    /// graveyard target) (bit 17).
    pub const RECURSION: u32 = 1 << 17;
    /// `Opcode::AddTurn` or `Opcode::AddStep` (bit 18).
    pub const EXTRA_TURN_COMBAT: u32 = 1 << 18;
    /// At least one triggered ability (`Program::trigger(card, face, 0).is_some()`) (bit 19).
    pub const HAS_TRIGGER: u32 = 1 << 19;
    /// At least one ETB trigger (`On::Enter`) (bit 20).
    pub const HAS_ETB: u32 = 1 << 20;
    /// At least one non-mana activated ability (bit 21).
    pub const HAS_ACTIVATED: u32 = 1 << 21;
    /// At least one static ability (`!Program::statics(card, face).is_empty()`) (bit 22).
    pub const HAS_STATIC: u32 = 1 << 22;
    /// Printed hexproof, shroud, ward, or indestructible (bit 23).
    pub const PROTECTION_HEX: u32 = 1 << 23;
}

pub mod ability_effect;

/// What a mana ability's `ADD_MANA` words add, one bit per type: W, U, B, R,
/// G, C (CR 106.1, in pip order).
pub mod produce {
    /// White.
    pub const W: u8 = 1;
    /// Blue.
    pub const U: u8 = 1 << 1;
    /// Black.
    pub const B: u8 = 1 << 2;
    /// Red.
    pub const R: u8 = 1 << 3;
    /// Green.
    pub const G: u8 = 1 << 4;
    /// Colourless (CR 106.1).
    pub const C: u8 = 1 << 5;
    /// The five colours, W to G.
    pub const COLOURS: u8 = W | U | B | R | G;
}

/// What an activation costs besides the mana of its cost, its loyalty and what it only taps or shows
/// (CR 118.3, 602.2b). An amount the card does not fix reads [`u8::MAX`] when it is all there is, and
/// the least that may be announced when it is an X.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Spent {
    /// Hybrid and Phyrexian symbols, which the fixed mana lanes do not hold (CR 107.4e).
    pub mana: u8,
    /// Life (CR 119.4).
    pub life: u8,
    /// Energy counters (CR 107.14).
    pub energy: u8,
    /// Counters removed from or put on something, and an exert or an unattach (CR 122.8, 701.43a).
    pub counters: u8,
    /// Permanents and cards in hand, the source apart, that leave their zone (CR 701.21a, 701.9a).
    pub objects: u8,
    /// Whether each of those has to be a land.
    pub lands: bool,
    /// Cards that leave a graveyard (CR 406.2).
    pub yard: u8,
    /// The source leaves its zone.
    pub source: bool,
}

/// One activated ability's facts (CR 602.1).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct AbilityFacts {
    /// Its mana cost's total (`Pips` lanes summed): the mana value a bot
    /// pays, `{X}` reading 0.
    pub cost: u8,
    /// The program's mana-ability bit (CR 605.1a).
    pub mana: bool,
    /// Its loyalty cost (CR 606.2): positive for `+N`, negative for `-N`,
    /// 0 for an ability that is not a loyalty ability.
    pub loyalty: i8,
    /// Its effect routine holds an `ATTACH_TO` op (CR 701.3a): equip,
    /// fortify, or an aura's attach — the ability attaches the source.
    pub attach: bool,
    /// Its effect routine holds an `ADD_EFFECT` op (CR 611.2): the ability
    /// grants a pump, a keyword or a control change.
    pub grant: bool,
    /// [`ability_effect`] bits describing the ability's compiled IR effects and costs.
    pub effects: u16,
    /// Its routine id: what an `Activate` frame names it by.
    pub routine: u16,
    /// The cost part that taps creatures for total power, and that power
    /// (CR 702.122a crew, 702.171a saddle); `None` for an ability without one.
    pub crew: Option<(u8, u16)>,
    /// The tapping of [`Self::crew`] makes a vehicle a creature or saddles a mount, and is no other
    /// ability's cost (CR 702.122a, 702.171a).
    pub rides: bool,
    /// The rest of its cost.
    pub spent: Spent,
    /// Its effect moves its own source away and puts nothing onto the battlefield.
    pub leaves: bool,
}

impl AbilityFacts {
    /// No ability: the empty cell of [`FaceFacts::abilities`].
    pub const NONE: AbilityFacts = AbilityFacts {
        cost: 0,
        mana: false,
        loyalty: 0,
        attach: false,
        grant: false,
        effects: 0,
        routine: 0,
        crew: None,
        rides: false,
        spent: Spent {
            mana: 0,
            life: 0,
            energy: 0,
            counters: 0,
            objects: 0,
            lands: false,
            yard: 0,
            source: false,
        },
        leaves: false,
    };

    /// Whether every bit of `mask` is set in [`Self::effects`].
    pub const fn has_effect(&self, mask: u16) -> bool {
        self.effects & mask == mask
    }
}

/// What one card face prints, as a policy reads it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FaceFacts {
    /// The printed mana value (CR 202.3).
    pub mv: u8,
    /// The printed cost's coloured pips, W U B R G (CR 202.1): a hybrid or
    /// Phyrexian symbol counts in each of its colours, so a pip reads "this
    /// colour could pay it" (CR 107.4e, 107.4f).
    pub pips: [u8; 5],
    /// 1 when the printed cost has `{X}` (CR 107.3), else 0.
    pub x: u8,
    /// [`kind`] bits.
    pub kind: u8,
    /// [`effect`] bits (bits 0..7 mirror [`Self::kind`]; bits 8..23 are the
    /// 16 compiled-IR functional effect tags for `rows/3`).
    pub effects: u32,
    /// The printed subtypes' ids (CR 205.3), 0 in an empty cell.
    pub subtypes: Subtypes,
    /// The printed power (CR 208.1), 0 for a face with no P/T box.
    pub power: i16,
    /// The printed toughness (CR 208.1), 0 for a face with no P/T box.
    pub toughness: i16,
    /// What the face's mana abilities produce, [`produce`] bits (CR 605.1a,
    /// 106.1): the union over its constant `ADD_MANA` words.
    pub produces: u8,
    /// A mana ability adds mana of the colour its source's controller chose
    /// as it entered (the `CHOSEN` mana type, CR 607.2): a colour no
    /// per-card table can name.
    pub produces_any: bool,
    /// The constant damage of a `DEAL_DAMAGE` op in a spell whose target may
    /// be a player, the most such op names (CR 120.3): the damage a removal
    /// spell can put on a face. 0 when no op adds a constant to a player.
    pub face_damage: i16,
    /// Its activated abilities, in printed order, the first [`ABILITIES`].
    pub abilities: [AbilityFacts; ABILITIES],
    /// How many of [`Self::abilities`] are set.
    pub n_abilities: u8,
    /// How many activated abilities the face prints, those past [`ABILITIES`] too: the number the
    /// first ability given by an effect has (CR 113.10a).
    pub activated: u8,
    /// The face whose abilities an object with this face up has (CR 719.5, 702.103b).
    pub ability_face: u8,
    /// The face lists more abilities than [`ABILITIES`].
    pub more: bool,
}

impl FaceFacts {
    /// The empty row: no printed fact at all, and the start of a built row.
    pub const NONE: FaceFacts = FaceFacts {
        mv: 0,
        pips: [0; 5],
        x: 0,
        kind: 0,
        effects: 0,
        subtypes: [0; SUBTYPE_CELLS],
        power: 0,
        toughness: 0,
        produces: 0,
        produces_any: false,
        face_damage: 0,
        abilities: [AbilityFacts::NONE; ABILITIES],
        n_abilities: 0,
        activated: 0,
        ability_face: 0,
        more: false,
    };

    /// Its activated abilities that are set, in printed order.
    pub fn abilities(&self) -> &[AbilityFacts] {
        let n = usize::from(self.n_abilities);
        self.abilities.get(..n).unwrap_or(&self.abilities)
    }

    /// Whether every bit of `k` is set.
    pub const fn has(&self, k: u8) -> bool {
        self.kind & k == k
    }

    /// Whether every bit of `e` is set in [`Self::effects`].
    pub const fn has_effect(&self, e: u32) -> bool {
        self.effects & e == e
    }
}

mod cardlib;

use cardlib::CardLibRef;
pub use cardlib::{CARDLIB_DIM, CardLib, global_cardlib_checked};

/// Every card face's facts, built once (`CardFacts::build`) and read-only
/// afterwards; a policy may share one table among its bots.
///
/// Card ids are the program's, 1 to `cards` (0 names no card). `index[i]` is
/// card `i`'s first row and `index[i + 1]` one past its last, so
/// [`CardFacts::get`] is two loads and a bounds test.
#[derive(Clone, Debug)]
pub struct CardFacts {
    rows: Vec<FaceFacts>,
    index: Vec<u32>,
    /// Each card's [`card_key`] by card id (index 0 unused); empty when the
    /// program's owner gave none ([`CardFacts::with_keys`]).
    keys: Vec<i32>,
    /// Sorted `(card_key, card_id)` index for `O(log N)` lookup ([`CardFacts::get_by_key`]).
    key_index: Vec<(i32, u16)>,
    /// Per-card frozen library vector indexed by card id (index 0 zeros),
    /// populated by [`CardFacts::with_cardlib`] or `GX_CARDLIB` in [`CardFacts::with_keys`].
    cardlib: Vec<[u8; CARDLIB_DIM]>,
    /// Every ability the program serves by its routine, in routine order ([`CardFacts::given`]).
    given: Vec<(u16, AbilityFacts)>,
    /// Optional shared/static full [`CardLib`] for `rows/4` key lookups (zero copy).
    cardlib_table: Option<CardLibRef>,
    /// Frozen card library basis hash (`0` when absent).
    cardlib_hash: u64,
}

/// A card's key: the same number in every program, for encoders that name
/// cards to a net (`rows/4`). A program's card ids are dense over its own
/// decks, so they mean nothing to another program.
///
/// FNV-1a 64 over the Oracle id's bytes, its high half folded onto its low,
/// cut to 31 bits; never 0, which names no card.
pub fn card_key(oracle_id: &str) -> i32 {
    let h = oracle_id.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    (((h ^ (h >> 32)) & 0x7fff_ffff) as i32).max(1)
}

impl CardFacts {
    /// Gives each card its key: `keys[i]` is card `i + 1`'s ([`card_key`]).
    /// Refused unless there is one for each card, none is below 1, and all are unique.
    pub fn with_keys(self, keys: &[i32]) -> Result<CardFacts, &'static str> {
        self.attach_keys(keys, false)
    }

    /// Whether the cards have keys.
    pub fn has_keys(&self) -> bool {
        !self.keys.is_empty()
    }

    /// Card `card`'s key; 0 for id 0, an id the table does not hold (a
    /// token's face) and a table with no keys.
    pub fn key(&self, card: u16) -> i32 {
        self.keys.get(usize::from(card)).copied().unwrap_or(0)
    }

    /// Reads every face of every card of `p` (ids 1 to `cards`). This is the
    /// only method that allocates: `rows`, `index` and `given` once each.
    pub fn build(p: &dyn Program, cards: u16) -> CardFacts {
        let mut rows: Vec<FaceFacts> = Vec::with_capacity(usize::from(cards) + 1);
        let mut index: Vec<u32> = Vec::with_capacity(usize::from(cards) + 2);
        index.push(0);
        for card in 0..=cards {
            if card != 0 {
                for face in 0..faces_of(p.layout(card)) {
                    rows.push(face_facts(p, card, face));
                }
            }
            index.push(rows.len() as u32);
        }
        let given = (1..=u16::MAX)
            .filter_map(|r| {
                given_ability(p, r).map(|ab| (r, one_ability(&ab, scan_routine(&ab.effect, false))))
            })
            .collect();
        CardFacts {
            rows,
            index,
            given,
            keys: Vec::new(),
            key_index: Vec::new(),
            cardlib: Vec::new(),
            cardlib_table: None,
            cardlib_hash: 0,
        }
    }

    /// The facts of face `face` of card `card`, or `None` for an id the
    /// table does not hold and for a face its card's layout does not have.
    pub fn get(&self, card: u16, face: u8) -> Option<&FaceFacts> {
        let i = usize::from(card);
        let at = self.index.get(i)?.checked_add(u32::from(face))?;
        if at >= *self.index.get(i + 1)? {
            return None;
        }
        self.rows.get(at as usize)
    }

    /// The facts of the activated ability with routine `routine`, which an effect can give any
    /// object (CR 113.10); `None` for a trigger's. Cost: a binary search.
    pub fn given(&self, routine: u16) -> Option<&AbilityFacts> {
        let i = self.given.binary_search_by_key(&routine, |g| g.0).ok()?;
        self.given.get(i).map(|g| &g.1)
    }

    /// Cards the table covers (ids 1 to this).
    pub fn cards(&self) -> u16 {
        let n = self.index.len().saturating_sub(2);
        u16::try_from(n).unwrap_or(u16::MAX)
    }

    /// Rows built, one per face the program's layouts have.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether the table has no row.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

/// The faces of a card of layout `layout`, starting at 0 in face order:
/// matches [`crate::templates::faces_of_layout`] across single-face, two-face
/// (`MODAL`, `ADVENTURE`, `OMEN`, `PROTOTYPE`, `BESTOW`, `TRANSFORMING`,
/// `FLIP`, `MELD`), and three-face (`SPLIT`, `ROOM`) layouts.
const fn faces_of(layout: u8) -> u8 {
    crate::templates::faces_of_layout(layout)
}

/// One face's row: the printed face, its spell's class, its mana, and its
/// activated abilities.
fn face_facts(p: &dyn Program, card: u16, face: u8) -> FaceFacts {
    let f = p.face(card, face);
    let spell = p.spell(card, face);
    let mut out = FaceFacts {
        mv: f.mana_value,
        subtypes: p.subtypes(card, face),
        power: f.power,
        toughness: f.toughness,
        ..FaceFacts::NONE
    };
    if f.types & ty::CREATURE != 0 {
        out.kind |= kind::CREATURE;
    }
    if f.types & ty::INSTANT != 0 {
        out.kind |= kind::INSTANT;
    }
    if f.types & ty::LAND != 0 {
        out.kind |= kind::LAND;
    }
    if f.supertypes & BASIC != 0 {
        out.kind |= kind::BASIC;
    }
    if f.keywords & kw::FLASH != 0 {
        out.kind |= kind::FLASH;
    }
    if f.keywords & (kw::HEXPROOF | kw::SHROUD | kw::WARD | kw::INDESTRUCTIBLE) != 0 {
        out.effects |= effect::PROTECTION_HEX;
    }
    let is_land = f.types & ty::LAND != 0;
    if let Some(s) = spell {
        out.pips = pips(&s, p.flex_pips(card, face));
        out.x = u8::from(s.x != 0);
        spell_classes(&s, &mut out);
        out.effects |= scan_routine(&s, is_land);
    }
    abilities(p, card, face, is_land, &mut out);
    triggers(p, card, face, is_land, &mut out);
    if !p.statics(card, face).is_empty() {
        out.effects |= effect::HAS_STATIC;
    }
    out.effects |= u32::from(out.kind);
    out
}

/// The printed cost's coloured pips (CR 202.1): the fixed W U B R G lanes,
/// plus one in each colour a hybrid or Phyrexian symbol could be paid with.
fn pips(s: &Spell<'_>, flex: &[FlexPip]) -> [u8; 5] {
    let mut out = [0u8; 5];
    for (p, lane) in out.iter_mut().zip(s.cost.iter()) {
        *p = *lane;
    }
    for f in flex {
        let m = f.colour_mask();
        for (i, p) in out.iter_mut().enumerate() {
            if m & (1 << i) != 0 {
                *p = p.saturating_add(1);
            }
        }
    }
    out
}

/// Sets the spell's [`kind`] bits and [`FaceFacts::face_damage`] from its
/// effect routine's ops (CR 608.2c): the shapes this module classifies.
fn spell_classes(s: &Spell<'_>, out: &mut FaceFacts) {
    let creature = s.targets.iter().any(|t| t.types & ty::CREATURE != 0);
    let player = s.targets.iter().any(|t| t.players);
    for &op in s.ops {
        if op.is(Opcode::Counter) {
            out.kind |= kind::COUNTER;
        }
        let removal = [
            Opcode::Destroy,
            Opcode::DestroyNoRegen,
            Opcode::Exile,
            Opcode::DealDamage,
        ];
        if removal.iter().any(|&r| op.is(r)) {
            out.kind |= kind::REMOVAL;
        }
        // The damage operand (CR 120.3) is the op's third: a constant, else
        // the routine computes it and the face reads 0.
        if op.is(Opcode::DealDamage)
            && player
            && let Some(n) = constant(op, s.consts)
        {
            out.face_damage = out.face_damage.max(n);
        }
        if op.is(Opcode::AddEffect) && s.timing == Timing::Instant && creature {
            out.kind |= kind::TRICK;
        }
    }
}

/// The number operand `op` carries as a constant (an immediate, or a
/// constant-pool word), when it is one.
fn constant(op: gx_prog::op::d02_ir_program_filters::Op, consts: &[u32]) -> Option<i16> {
    match Instr::decode(op).ok()?.args.get(2)? {
        Arg::Imm(v) => Some(*v as i16),
        Arg::Const(k) => consts.get(*k as usize).and_then(|&v| i16::try_from(v).ok()),
        _ => None,
    }
}

/// Scans a compiled routine's opcodes and targets for [`effect`] bits.
fn scan_routine(s: &Spell<'_>, is_land: bool) -> u32 {
    let targets_player = s.targets.iter().any(|t| t.players);
    let targets_creature = s.targets.iter().any(|t| t.types & ty::CREATURE != 0);
    let targets_gy = s.targets.iter().any(|t| t.zones & zone_bit::GRAVEYARD != 0);
    let pump_ok = targets_creature || s.targets.is_empty();

    let mut bits = 0u32;
    let mut seen = Seen::default();
    for &op in s.ops {
        bits |= op_bits(op, is_land, pump_ok);
        seen.note(op);
    }

    if seen.for_each_obj && seen.wipe_op {
        bits |= effect::WIPE;
    }
    if seen.search && seen.put_bf {
        bits |= effect::RAMP;
    }
    if seen.damage && (targets_player || seen.for_each_seat) {
        bits |= effect::LIFE_DRAIN;
    }
    if seen.move_or_cast && targets_gy {
        bits |= effect::RECURSION;
    }
    bits
}

/// The op kinds `scan_routine` combines across a routine's ops.
#[derive(Default)]
struct Seen {
    for_each_obj: bool,
    for_each_seat: bool,
    wipe_op: bool,
    search: bool,
    put_bf: bool,
    move_or_cast: bool,
    damage: bool,
}

impl Seen {
    fn note(&mut self, op: Op) {
        let damage = op.is(Opcode::DealDamage)
            || op.is(Opcode::DealDamageUnpreventable)
            || op.is(Opcode::DealDamageExcess);
        let removal = op.is(Opcode::Destroy)
            || op.is(Opcode::DestroyNoRegen)
            || op.is(Opcode::Exile)
            || op.is(Opcode::Sacrifice);
        let put_bf = op.is(Opcode::PutOntoBattlefield);
        self.for_each_obj |= op.is(Opcode::ForEachObj);
        self.for_each_seat |= op.is(Opcode::ForEachSeat);
        self.wipe_op |= removal || damage;
        self.damage |= damage;
        self.search |= op.is(Opcode::Search);
        self.put_bf |= put_bf;
        self.move_or_cast |=
            put_bf || op.is(Opcode::Move) || op.is(Opcode::Cast) || op.is(Opcode::Permit);
    }
}

/// The effect bits one op sets on its own.
fn op_bits(op: Op, is_land: bool, pump_ok: bool) -> u32 {
    let table: [(bool, u32); 10] = [
        (op.is(Opcode::Draw), effect::DRAW),
        (op.is(Opcode::AddMana) && !is_land, effect::RAMP),
        (op.is(Opcode::Search), effect::TUTOR),
        (
            op.is(Opcode::CreateToken)
                || op.is(Opcode::CreateTokenCopy)
                || op.is(Opcode::CreateTokenCopyTapped),
            effect::TOKEN,
        ),
        (op.is(Opcode::GainLife), effect::LIFE_GAIN),
        (op.is(Opcode::LoseLife), effect::LIFE_DRAIN),
        (
            op.is(Opcode::AddCounters) && is_plus_one_counter(op),
            effect::BUFF_PUMP,
        ),
        (op.is(Opcode::AddEffect) && pump_ok, effect::BUFF_PUMP),
        (
            op.is(Opcode::Discard) || op.is(Opcode::Mill),
            effect::DISCARD_MILL,
        ),
        (
            op.is(Opcode::AddTurn) || op.is(Opcode::AddStep),
            effect::EXTRA_TURN_COMBAT,
        ),
    ];
    table
        .iter()
        .filter(|(hit, _)| *hit)
        .fold(0, |acc, (_, bit)| acc | bit)
}

/// Whether an `ADD_COUNTERS` op adds `+1/+1` counters (operand 1 == `counter::PLUS_ONE`).
fn is_plus_one_counter(op: Op) -> bool {
    matches!(
        Instr::decode(op).ok().and_then(|i| i.args.get(1).copied()),
        Some(Arg::Imm(v)) if v == u16::from(counter::PLUS_ONE)
    )
}

/// Reads the face's activated abilities into `out`, and what the mana ones
/// produce.
fn abilities(p: &dyn Program, card: u16, face: u8, is_land: bool, out: &mut FaceFacts) {
    for i in 0..MAX_ABILITIES {
        let Some(ab) = p.ability(card, face, i) else {
            break;
        };
        let eff = scan_routine(&ab.effect, is_land);
        out.effects |= eff;
        if ab.mana {
            mana_words(&ab, out);
            if !is_land {
                out.effects |= effect::RAMP;
            }
        } else {
            out.effects |= effect::HAS_ACTIVATED;
        }
        if let Some(cell) = out.abilities.get_mut(usize::from(i)) {
            *cell = one_ability(&ab, eff);
            out.n_abilities = i + 1;
        }
    }
    out.activated = own_count(p, card, face);
    out.ability_face = printed_face(p, card, face);
    out.more = usize::from(out.activated) > ABILITIES;
}

/// Scans the face's triggered abilities for `HAS_TRIGGER`, `HAS_ETB`, and
/// compiled-IR effect bits.
fn triggers(p: &dyn Program, card: u16, face: u8, is_land: bool, out: &mut FaceFacts) {
    for i in 0..MAX_TRIGGERS {
        let Some(tr) = p.trigger(card, face, i) else {
            break;
        };
        out.effects |= effect::HAS_TRIGGER;
        if matches!(tr.on, On::Enter) {
            out.effects |= effect::HAS_ETB;
        }
        out.effects |= scan_routine(&tr.effect, is_land);
    }
}

/// One activated ability's facts (CR 602.1, 606.2, 118.3).
fn one_ability(ab: &Ability<'_>, routine_eff: u32) -> AbilityFacts {
    let mut out = AbilityFacts {
        cost: ab.cost.iter().fold(0u8, |n, &p| n.saturating_add(p)),
        mana: ab.mana,
        routine: ab.effect.routine,
        crew: (0u8..)
            .zip(ab.costs)
            .find(|(_, l)| gx_prog::spell_legs::taps_power(l.kind))
            .map(|(i, l)| (i, l.n)),
        ..AbilityFacts::NONE
    };
    if ab.tap || out.crew.is_some() {
        out.effects |= ability_effect::TAP_COST;
    }
    if !ab.effect.targets.is_empty() {
        out.effects |= ability_effect::TARGET;
    }
    if ab.mana || (routine_eff & effect::RAMP != 0) {
        out.effects |= ability_effect::RAMP;
    }
    if routine_eff & effect::DRAW != 0 {
        out.effects |= ability_effect::DRAW;
    }
    if routine_eff & effect::TOKEN != 0 {
        out.effects |= ability_effect::TOKEN;
    }
    if routine_eff & effect::BUFF_PUMP != 0 {
        out.effects |= ability_effect::BUFF;
    }
    if routine_eff & effect::RECURSION != 0 {
        out.effects |= ability_effect::RECURSION;
    }
    cost_legs(ab, &mut out);
    out.leaves = ab.effect.ops.iter().any(|&op| takes_source(op))
        && !ab
            .effect
            .ops
            .iter()
            .any(|op| op.is(Opcode::PutOntoBattlefield));
    for &op in ab.effect.ops {
        if op.is(Opcode::AttachTo) {
            out.attach = true;
        }
        if op.is(Opcode::AddEffect) {
            out.grant = true;
            out.effects |= ability_effect::BUFF;
        }
        if op.is(Opcode::Destroy)
            || op.is(Opcode::DestroyNoRegen)
            || op.is(Opcode::Exile)
            || op.is(Opcode::DealDamage)
            || op.is(Opcode::DealDamageUnpreventable)
            || op.is(Opcode::DealDamageExcess)
        {
            out.effects |= ability_effect::REMOVAL;
        }
    }
    out
}

/// Whether `op` takes the ability's own source out of its zone (CR 400.7).
fn takes_source(op: Op) -> bool {
    let moves = [Opcode::Move, Opcode::Sacrifice, Opcode::Exile];
    moves.iter().any(|&m| op.is(m))
        && Instr::decode(op).is_ok_and(|i| i.args[0] == Arg::Ctx(Ctx::Source))
}

/// Adds cost part `l` to `out`. The match has no arm for "the rest", so a new way to pay does not
/// compile before someone says what it costs, and a new kind of a known way is counted by its entry.
fn spend(l: &Leg, out: &mut Spent) {
    let part = part::of(l.kind);
    let n = match part.takes {
        Takes::PickX => gx_prog::spell_legs::least_x(l),
        Takes::All => u8::MAX,
        Takes::Pick | Takes::Group if part.gives() => u8::try_from(l.picks()).unwrap_or(u8::MAX),
        Takes::Nobody
        | Takes::Source
        | Takes::Host
        | Takes::Pick
        | Takes::Sum
        | Takes::Group
        | Takes::Random => u8::try_from(l.n).unwrap_or(u8::MAX),
    };
    // A part that names a kind of counter keeps the number in its low byte.
    let low = match part.takes {
        Takes::PickX => n,
        _ if gx_prog::spell_legs::takes_all_counters(l) => u8::MAX,
        _ if l.kind == gx_prog::spell_legs::REMOVE_COUNTERS_SELF_X => {
            gx_prog::spell_legs::least_x(l)
        }
        _ => l.n as u8,
    };
    let add = |to: &mut u8, n: u8| *to = to.saturating_add(n);
    match part.does {
        // No one can pay it.
        Does::Unknown => add(&mut out.objects, u8::MAX),
        Does::Nothing | Does::Test | Does::Mark => {}
        // In `AbilityFacts::loyalty`.
        Does::Loyalty => {}
        // It is back at the next untap step, or never left.
        Does::Tap | Does::Untap | Does::Show => {}
        Does::Mana => add(&mut out.mana, u8::from(l.kind == leg::FLEX_PIP)),
        Does::Life => add(
            &mut out.life,
            match l.kind {
                gx_prog::spell_legs::LIFE_HALF => u8::MAX,
                // One for each colour of an identity (CR 903.4): five at most.
                leg::LIFE_IDENTITY => 5,
                _ => n,
            },
        ),
        Does::Energy => add(&mut out.energy, n),
        Does::Exert | Does::Unattach => add(&mut out.counters, 1),
        Does::Put | Does::Take => add(&mut out.counters, low),
        Does::Give if part.gives_source() => out.source = true,
        Does::Give if part.draws(from::YARD) => add(&mut out.yard, n),
        Does::Give => {
            out.lands |= asks_land(l);
            add(&mut out.objects, n);
        }
    }
}

/// Whether every object that passes the filter of `l` is a land.
fn asks_land(l: &Leg) -> bool {
    let land = u128::from(ty::LAND) << gx_prog::filter::sig::TYPES;
    let clauses = l.filter.clauses.get(..usize::from(l.filter.n));
    clauses.is_some_and(|c| {
        !c.is_empty() && c.iter().all(|c| c.mask & land != 0 && c.want & land != 0)
    })
}

/// What the legs of the ability's cost say (CR 118.3, 606.4).
fn cost_legs(ab: &Ability<'_>, out: &mut AbilityFacts) {
    for leg in ab.costs {
        spend(leg, &mut out.spent);
        out.rides |=
            leg.kind == leg::TAP_POWER || leg.kind == gx_prog::spell_legs::TAP_POWER_SADDLE;
        let n = i8::try_from(leg.n).unwrap_or(i8::MAX);
        match leg.kind {
            leg::LOYALTY_ADD => out.loyalty = out.loyalty.saturating_add(n),
            leg::LOYALTY_REMOVE => out.loyalty = out.loyalty.saturating_sub(n),
            leg::TAP_UNTAPPED => out.effects |= ability_effect::TAP_COST,
            leg::SACRIFICE_SELF
            | leg::SACRIFICE
            | leg::SACRIFICE_OTHER
            | leg::SACRIFICE_OTHER_POWER
            | gx_prog::spell_legs::SACRIFICE_ALL => out.effects |= ability_effect::SAC_COST,
            leg::LIFE | leg::LIFE_IDENTITY => out.effects |= ability_effect::LIFE_COST,
            leg::X_MANA => out.effects |= ability_effect::X_COST,
            _ => {}
        }
    }
}

/// Unions a mana ability's constant `ADD_MANA` words into the face's
/// [`FaceFacts::produces`] (CR 106.1, 106.3): a word of the chosen colour
/// sets [`FaceFacts::produces_any`], a word of no type adds nothing
/// (CR 106.5).
fn mana_words(ab: &Ability<'_>, out: &mut FaceFacts) {
    for &op in ab.effect.ops {
        if !op.is(Opcode::AddMana) {
            continue;
        }
        let Some(w) = word(op, ab.effect.consts) else {
            continue;
        };
        let t = mana::ty(mana::key_of(w));
        if t == mana::CHOSEN {
            out.produces_any = true;
        } else if usize::from(t) < mana::TYPES {
            out.produces |= 1 << t;
        }
    }
}

/// The mana word an `ADD_MANA` op adds when its amount is a constant or an
/// immediate (a register amount is not known before the ability runs).
fn word(op: gx_prog::op::d02_ir_program_filters::Op, consts: &[u32]) -> Option<u32> {
    match Instr::decode(op).ok()?.args.get(1)? {
        Arg::Const(k) => consts.get(*k as usize).copied(),
        Arg::Imm(v) => Some(u32::from(*v)),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
