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
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::spell::{Ability, FlexPip, Spell, Timing, leg};
use gx_prog::subtype_kinds::ty;
use gx_state::event::mana;
use gx_view::ce::part::{Program, layout};
use gx_view::chars::kw;
use gx_view::sba_cand::ty::BASIC;

/// Activated abilities one [`FaceFacts`] holds (the program caps a face's
/// abilities at [`MAX_ABILITIES`]).
pub const ABILITIES: usize = MAX_ABILITIES as usize;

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
}

impl AbilityFacts {
    /// No ability: the empty cell of [`FaceFacts::abilities`].
    pub const NONE: AbilityFacts = AbilityFacts {
        cost: 0,
        mana: false,
        loyalty: 0,
        attach: false,
        grant: false,
    };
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
        power: 0,
        toughness: 0,
        produces: 0,
        produces_any: false,
        face_damage: 0,
        abilities: [AbilityFacts::NONE; ABILITIES],
        n_abilities: 0,
        more: false,
    };

    /// Whether every bit of `k` is set.
    pub const fn has(&self, k: u8) -> bool {
        self.kind & k == k
    }
}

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
}

impl CardFacts {
    /// Reads every face of every card of `p` (ids 1 to `cards`). This is the
    /// only method that allocates: `rows` once, `index` once.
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
        CardFacts { rows, index }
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

/// The faces of a card of layout `layout`, starting at 0 in face order: the
/// same faces `gx-core`'s cast listing offers (`control::cast::faces`).
/// A face whose layout has more than one is read only at 0 unless the layout
/// casts face 1 (a modal double-faced card, an Adventure's inset, a
/// Prototype's, a bestowed Aura) or splits (both halves, CR 709.4).
const fn faces_of(layout: u8) -> u8 {
    match layout {
        layout::SPLIT => 3,
        layout::MODAL | layout::ADVENTURE | layout::PROTOTYPE | layout::BESTOW => 2,
        _ => 1,
    }
}

/// One face's row: the printed face, its spell's class, its mana, and its
/// activated abilities.
fn face_facts(p: &dyn Program, card: u16, face: u8) -> FaceFacts {
    let f = p.face(card, face);
    let spell = p.spell(card, face);
    let mut out = FaceFacts {
        mv: f.mana_value,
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
    if let Some(s) = spell {
        out.pips = pips(&s, p.flex_pips(card, face));
        out.x = u8::from(s.x);
        spell_classes(&s, &mut out);
    }
    abilities(p, card, face, &mut out);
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
        let c = op.opcode;
        if c == Opcode::Counter as u8 {
            out.kind |= kind::COUNTER;
        }
        let removal = [
            Opcode::Destroy,
            Opcode::DestroyNoRegen,
            Opcode::Exile,
            Opcode::DealDamage,
        ];
        if removal.iter().any(|&r| c == r as u8) {
            out.kind |= kind::REMOVAL;
        }
        // The damage operand (CR 120.3) is the op's third: a constant, else
        // the routine computes it and the face reads 0.
        if c == Opcode::DealDamage as u8
            && player
            && let Some(n) = constant(op, s.consts)
        {
            out.face_damage = out.face_damage.max(n);
        }
        if c == Opcode::AddEffect as u8 && s.timing == Timing::Instant && creature {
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

/// Reads the face's activated abilities into `out`, and what the mana ones
/// produce.
fn abilities(p: &dyn Program, card: u16, face: u8, out: &mut FaceFacts) {
    for i in 0..MAX_ABILITIES {
        let Some(ab) = p.ability(card, face, i) else {
            break;
        };
        if let Some(cell) = out.abilities.get_mut(usize::from(i)) {
            *cell = one_ability(&ab);
            out.n_abilities = i + 1;
        }
        if ab.mana {
            mana_words(&ab, out);
        }
    }
    out.more = p.ability(card, face, MAX_ABILITIES).is_some();
}

/// One activated ability's facts (CR 602.1, 606.2, 118.3).
fn one_ability(ab: &Ability<'_>) -> AbilityFacts {
    let mut out = AbilityFacts {
        cost: ab.cost.iter().fold(0u8, |n, &p| n.saturating_add(p)),
        mana: ab.mana,
        ..AbilityFacts::NONE
    };
    for leg in ab.costs {
        let n = i8::try_from(leg.n).unwrap_or(i8::MAX);
        match leg.kind {
            leg::LOYALTY_ADD => out.loyalty = out.loyalty.saturating_add(n),
            leg::LOYALTY_REMOVE => out.loyalty = out.loyalty.saturating_sub(n),
            _ => {}
        }
    }
    for &op in ab.effect.ops {
        if op.opcode == Opcode::AttachTo as u8 {
            out.attach = true;
        }
        if op.opcode == Opcode::AddEffect as u8 {
            out.grant = true;
        }
    }
    out
}

/// Unions a mana ability's constant `ADD_MANA` words into the face's
/// [`FaceFacts::produces`] (CR 106.1, 106.3): a word of the chosen colour
/// sets [`FaceFacts::produces_any`], a word of no type adds nothing
/// (CR 106.5).
fn mana_words(ab: &Ability<'_>, out: &mut FaceFacts) {
    for &op in ab.effect.ops {
        if op.opcode != Opcode::AddMana as u8 {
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
