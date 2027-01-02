//! `gx-state::facts`: the registry of the facts word and the seat facts record (D-ARCH1).
//!
//! Design: [01-store-identity-zones.md](../../../docs/hld/01-store-identity-zones.md)
//! ("Facts word and seat facts"); layouts `docs/hld/layouts/01-slot-facts.toml`
//! and `01-seat-facts.toml`. This module is the only allocator of facts fields
//! and of their designation ids: a new per-object fact of 8 bits or less takes
//! the next free bits of the word's reserve and the next id after the last
//! entry of [`id`]; a new per-seat fact takes reserve bytes of the seat record.
//! `Designate` / `Undesignate` write the designations of both
//! (`event/emit/facts.rs`); the exceptions are [`NO_ID`]'s, which own no
//! designation id: [`CAST_BY_OTHER`], written as the permanent enters, and
//! [`MARK_SRC`], the trigger-record sweep's engine hint, which the
//! trigger-record fold writes (08 "Lifetimes").

use crate::store::d01_store_identity_zones::SeatFacts;

/// A field of the facts word: `width` bits at bit `shift`, and whether a move
/// from the stack to the battlefield keeps it (CR 400.7 gives a new object;
/// a resolving permanent spell's own facts are the one carry).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Field {
    /// Lowest bit.
    pub shift: u8,
    /// Width in bits (at most 16).
    pub width: u8,
    /// Carried from the stack to the battlefield.
    pub carry: bool,
}

impl Field {
    /// The field's bits in place.
    pub const fn mask(self) -> u64 {
        ((1u64 << self.width) - 1) << self.shift
    }

    /// The largest value the field holds.
    pub const fn max(self) -> u64 {
        (1u64 << self.width) - 1
    }
}

const fn field(shift: u8, width: u8, carry: bool) -> Field {
    Field {
        shift,
        width,
        carry,
    }
}

/// Whether the word `w` says that the alternative cost `cost` was paid ([`ALT`]'s values are
/// `gx_prog::casting::alt`, CR 118.9, 601.2b): not only that some alternative cost was. It is the
/// one test of that question; a copy of the spell, the permanent it becomes and what is held of
/// one that left keep the word (CR 707.10, 400.7, 608.2h), and what a permanent copies does not
/// change it (CR 707.2).
#[inline]
pub fn cast_for(w: u64, cost: u64) -> bool {
    let paid = get(w, ALT);
    // Engine point (CR 118.9): wrong, any alternative cost is the one asked for.
    paid == cost || paid != 0 && crate::mutant::on("alt-paid-any-cost")
}

/// Where the word `w` says its spell was cast from ([`ZONE`]), as "you cast it from your hand" asks:
/// 0 for never cast, the zone code + 1, or [`OTHER_HAND`] for the hand of a player other than "you".
/// A card in a hand is its owner's (CR 108.3, 402.1), so `owner`, asked only of a hand, says whose it
/// was. It is the one test of that question (CR 109.5, 601.2a).
#[inline]
pub fn cast_from(w: u64, you: u8, owner: impl FnOnce() -> Option<u8>) -> u64 {
    let from = get(w, ZONE);
    if from == HAND && anothers_hand(owner(), you) {
        return OTHER_HAND;
    }
    from
}

/// Whether the hand that a card of `owner` is in, or was cast from, is another player's than `you` (CR 108.3, 402.1);
/// not where nothing says whose the card is.
#[inline]
pub fn anothers_hand(owner: Option<u8>, you: u8) -> bool {
    // Engine point (CR 109.5): wrong, any player's hand is yours.
    owner.is_some_and(|o| o != you) && !crate::mutant::on("cast-from-any-hand-is-yours")
}

/// [`ZONE`]'s value of a spell cast from a hand (`gx_core::exec::zone_code::HAND` + 1).
pub const HAND: u64 = 2;
/// [`cast_from`] of a spell cast from another player's hand: past every value of [`ZONE`], never held.
pub const OTHER_HAND: u64 = 8;

/// The value of field `f` in word `w`.
pub const fn get(w: u64, f: Field) -> u64 {
    (w >> f.shift) & f.max()
}

/// `w` with field `f` set to `v` (bits of `v` above the width are dropped).
pub const fn put(w: u64, f: Field, v: u64) -> u64 {
    (w & !f.mask()) | ((v << f.shift) & f.mask())
}

/// Kinds of the store's LKI spill pool (`layouts/06-lki-spill.toml`), which
/// shares `ChSpill`'s kind numbering with [`chars_spill_kind`] (06-layers
/// "LKI spill pool"): the two registries name no code in common, so a code
/// read out of either pool has one meaning.
pub mod lki_spill_kind {
    /// The facts word of an object that left with one: `count` 4 and
    /// `items` the word's four little-endian u16 words (`Lki.chars_copy`
    /// names the entry through its `spill` field, `id + 1`).
    pub const FACTS: u8 = 0;
    /// Counter cells of an object that left with counters (CR 122.2, 608.2h):
    /// `count` cells (at most 3) in `items`, each a `kind 8 | n 24` word of the
    /// slot's own form, low u16 first. Chained after a `FACTS` entry; kind 1
    /// belongs to the derived pool's `GRANTED_TRIGGER`.
    pub const COUNTERS: u8 = 2;
    /// A spell that left the stack, as an ability that copies it needs it
    /// (CR 608.2h, 707.10): `count` words (at most 3) of a run in `items`, two
    /// u16 each, low first. The run is word 0 `X 16 | cast flags 16`, word 1
    /// `routine 16 | cast-as 6 | targets 5 | choices 5`, then the choice words, then the
    /// target words, as the spell last held them. Chained after the other
    /// entries, at most 8 of them. Kind 3 belongs to the derived pool's
    /// `GRANTED_PROTECTION` and 4 to `GRANTED_LANDWALK`.
    pub const SPELL: u8 = 5;
    /// The objects that were attached to an object that left (CR 608.2h,
    /// 113.7a): `count` object references (at most 3) in `items`, two u16
    /// each, low first, each an `ObjRef` word (slot 16 | incarnation 16) as
    /// the object had them before the batch. Chained after the other
    /// entries, at most 2 of them.
    pub const ATTACHED: u8 = 6;
    /// The attacking creatures that a departed blocker was blocking as it left
    /// (CR 509.1h, 509.2, 608.2h): `count` object references (at most 3) in
    /// `items`, two u16 each, low first, each an `ObjRef` word as the combat
    /// table held them before the batch. Chained after the other entries, at
    /// most 2 of them.
    pub const BLOCKING: u8 = 7;
    /// The creatures that were blocking a departed attacker as it left (CR 509.1g, 603.10a,
    /// 608.2h): the form of [`BLOCKING`], as many entries as there is room for. Kinds 8 to 10 belong to the derived
    /// pool's [`chars_spill_kind`](super::chars_spill_kind).
    pub const BLOCKED_BY: u8 = 11;
    /// What the image of an activated ability that left the stack has beyond a spell's (CR 608.2h, 707.10):
    /// `count` 5 words in `items`, its source's `ObjRef` word and its event amount, low u16 first, then its
    /// `pile` word, which names the row of what its cost paid. Its image's row holds that row and its source's.
    /// Chained before its `SPELL` entries.
    pub const ABILITY: u8 = 12;
    /// The stickers on an object as it left (CR 123.4, 608.2h): `count` words (at most 3) in `items`, each the card
    /// id of a sheet in the low 16 bits and the sticker's number on it above, low u16 first, as many entries as it
    /// takes. Written only in a game with an ability that counts stickers. Kinds 13 to 15 belong to the derived pool.
    pub const STICKERS: u8 = 16;
}

/// Kinds of the derived `chars` spill pool (`layouts/06-ch-spill.toml`, 06
/// "Granted abilities"): the codes a `ChEntry`'s `spill` chain holds. They
/// share [`lki_spill_kind`]'s numbering and name no code in common with it.
pub mod chars_spill_kind {
    /// A chain entry holding the routines of abilities the object has been
    /// granted in layer 6 (CR 113.10, 613.1f): `count` routines in `items`,
    /// oldest grant first.
    pub const GRANTED_TRIGGER: u8 = 1;
    /// A chain entry holding the protection filter ids the object has been
    /// granted in layer 6 (CR 702.16a, 613.1f): `count` ids in `items`,
    /// oldest grant first. Kind 2 belongs to the store pool's `COUNTERS`.
    pub const GRANTED_PROTECTION: u8 = 3;
    /// A chain entry holding the landwalk bytes the object has been granted in
    /// layer 6 (CR 702.14a, 702.14b, 613.1f): `count` bytes in `items`, oldest
    /// grant first.
    pub const GRANTED_LANDWALK: u8 = 4;
    /// A chain entry holding protection grants whose quality reads the granting
    /// permanent's entry choice (CR 607.2d, 702.16a, 613.1f): pairs of u16
    /// words in `items`, oldest grant first (`filter_id | ((col + 1) << 8)`
    /// then `chosen_type`). Kinds 5 to 7 belong to [`lki_spill_kind`].
    pub const GRANTED_PROTECTION_CHOSEN: u8 = 8;
    /// A chain entry holding once-each-turn triggered abilities granted in
    /// layer 6 (CR 113.2c, 602.5c, 613.1f): pairs of u16 words in `items`,
    /// oldest grant first (`routine` then the granting effect's low 13
    /// timestamp bits).
    pub const GRANTED_ONCE_TRIGGER: u8 = 9;
    /// A chain entry holding triggered abilities granted in layer 6 whose text names the object
    /// that gave them (CR 113.10, 201.5a): pairs of u16 words in `items`, oldest grant first
    /// (`routine` then that object's slot).
    pub const GRANTED_NAMED_TRIGGER: u8 = 10;
    /// A chain entry holding the colour bytes of "hexproof from [quality]" the object has been
    /// granted in layer 6 (CR 702.11d, 613.1f), as `Program::hexproof_from` has them, oldest grant
    /// first; bit 8 where the object did not have its printed ones as the grant came, bits 9 to 13 one
    /// card type, its bit number plus one.
    pub const GRANTED_HEXPROOF: u8 = 14;
    /// Not a grant: the object's base power and toughness (CR 208.4b), two words, where they are
    /// not what its copied face prints. Only for a program with a filter that asks. Kinds 11 and
    /// 12 belong to [`lki_spill_kind`].
    pub const BASE_SIZE: u8 = 13;
}

/// u16 words a staged payload carries a facts word in: the word
/// little-endian, low word first.
pub const WORDS: usize = 4;

/// The four u16 words of `w` ([`WORDS`]).
pub const fn to_words(w: u64) -> [u16; WORDS] {
    let b = w.to_le_bytes();
    [
        u16::from_le_bytes([b[0], b[1]]),
        u16::from_le_bytes([b[2], b[3]]),
        u16::from_le_bytes([b[4], b[5]]),
        u16::from_le_bytes([b[6], b[7]]),
    ]
}

/// The word [`to_words`] wrote, from the four words at the start of `w`.
pub fn from_words(w: &[u16]) -> Option<u64> {
    let mut b = [0u8; 8];
    let src = w.get(..WORDS)?;
    for (pair, x) in b.as_chunks_mut::<2>().0.iter_mut().zip(src) {
        *pair = x.to_le_bytes();
    }
    Some(u64::from_le_bytes(b))
}

// The containers tile bits 0 to 63 (`tests/facts_registry.rs`).

/// Bits 0-4: alternative cost id, 0 none.
pub const ALT: Field = field(0, 5, true);
/// Bits 5-7: 0 put, else the cast-from zone code + 1.
pub const ZONE: Field = field(5, 3, true);
/// Bits 8-15: option flags of a spell.
pub const OPT: Field = field(8, 8, true);
/// Bits 16-21: colours of mana spent (W U B R G) and one adamant bit.
pub const SPENT: Field = field(16, 6, true);
/// Bits 22-23: [`OWN_FLASH`] and [`CAST_BY_OTHER`], carried with the spell's bits.
pub const SPENT_RESERVE: Field = field(22, 2, true);
/// Bits 24-27: seat + 1.
pub const REF_SEAT: Field = field(24, 4, true);
/// Bits 28-31: echo due for seat + 1.
pub const ECHO_SEAT: Field = field(28, 4, false);
/// Bits 32-47: designations of a permanent.
pub const DESIG: Field = field(32, 16, false);
/// Bits 48-63: free, carved field by field by later briefs.
pub const RESERVE: Field = field(48, 16, false);

/// Bit 48: a trigger record names this slot as its source (08 "Lifetimes").
/// A hint for the record sweep of a zone move and a cast: set when a record
/// naming the slot is written, cleared by the object's zone move (not
/// carried), never cleared by a sweep and never relied on to be exact.
/// Engine bookkeeping, not a designation: no view reads it, and the canonical
/// blob masks it out.
pub const MARK_SRC: Field = field(48, 1, false);

/// Bits 49-52, two meanings by zone. On a permanent: the player this creature was declared to attack in the
/// current combat, seat + 1 (0: none, or it was declared against a
/// planeswalker or a battle). `Designate` sets it with the declaration; a
/// reselect, a removal from combat and the end of combat keep it (CR 508.7a,
/// 506.4), and `Undesignate` clears it as the next combat begins. Not
/// carried: a new object never attacked (CR 400.7). On an ability on the stack: the
/// defending player it names, seat + 1 (CR 508.5), 0 none; `TriggerPut` or `Designate` writes
/// it, a move of the attack corrects it (CR 508.7a), and a copy keeps it (CR 707.10).
pub const ATTACKED_SEAT: Field = field(49, 4, false);

/// Bit 53: this permanent entered the battlefield this turn (CR 400.7, 403.4).
/// Not carried: a zone move clears it; cleared when the next turn begins and
/// preserved in the LKI facts spill on departure.
pub const ENTERED_THIS_TURN: Field = field(53, 1, false);

/// Bit 54: this permanent was dealt damage this turn, regardless of whether
/// damage remains marked on it (CR 120.3, 120.3d, 701.15a). Not carried;
/// cleared on zone move and when the next turn begins; preserved in LKI spill.
pub const WAS_DEALT_DAMAGE_THIS_TURN: Field = field(54, 1, false);

/// Bit 55: this permanent was declared as an attacker this turn (CR 508.4,
/// 508.6). Not carried; cleared on zone move and when the next turn begins;
/// preserved in LKI spill.
pub const ATTACKED_THIS_TURN: Field = field(55, 1, false);

/// Bit 56: this permanent dealt damage this turn (CR 120.2a, 120.3). Not
/// carried; cleared on zone move and when the next turn begins; preserved in
/// LKI spill.
pub const DEALT_DAMAGE_THIS_TURN: Field = field(56, 1, false);

/// Bit 57: an ability of this permanent was activated this turn (CR 700.10),
/// whether or not it still has that ability or its activator is still in the
/// game. Set by `Designate` as the ability goes on the stack, for a program
/// that reads it. Not carried; cleared on zone move and when the next turn
/// begins; preserved in LKI spill. Owner decision 12-15 (#4971).
pub const ACTIVATED_THIS_TURN: Field = field(57, 1, false);

/// Bits 58-60: splice on a spell (CR 702.47a, 702.47b; `05-cast-resolve.md`,
/// "Splice"): `0` not yet asked, `1` asked with none spliced, `1 + k` (`2..=7`)
/// for `k` spliced cards. Not carried and in no copy mask, so a copy and a
/// permanent have none (CR 707.2, 400.7).
pub const SPLICED: Field = field(58, 3, false);

/// Bits 61-63: a card put into this graveyard from another zone this turn
/// (CR 400.7, 404.1, 500.4, 514.2; owner decision 12-16): `0` not this turn,
/// [`arrived::BATTLEFIELD`] (`1`) from the battlefield, [`arrived::LIBRARY`]
/// (`2`) from a library, [`arrived::OTHER`] (`3`) from any other zone; bit 63
/// ([`arrived::BY_KEYWORD`]) with `2` for a milled card and with `3` for a discarded
/// one. Written by `Designate` (`id::ARRIVED`, `At::Graveyard`) from `gx-core` and
/// cleared at turn start, both only when the program reads arrivals; not carried and
/// cleared by any zone move.
pub const ARRIVED: Field = field(61, 3, false);

/// Values of [`ARRIVED`] (facts word bits 61-63, designation id 53).
pub mod arrived {
    /// Not put into this graveyard this turn.
    pub const NONE: u8 = 0;
    /// Put into this graveyard from the battlefield this turn.
    pub const BATTLEFIELD: u8 = 1;
    /// Put into this graveyard from a library this turn.
    pub const LIBRARY: u8 = 2;
    /// Put into this graveyard from any other zone this turn.
    pub const OTHER: u8 = 3;
    /// The two bits that say which zone it came from.
    pub const FROM: u8 = 3;
    /// The bit of a card that was milled or discarded.
    pub const BY_KEYWORD: u8 = 4;
    /// Milled this turn (CR 701.17a), so [`LIBRARY`] too.
    pub const MILLED: u8 = LIBRARY | BY_KEYWORD;
    /// Discarded this turn (CR 701.9a), so [`OTHER`] too. With madness (702.35a) it comes from
    /// exile, and it was discarded all the same.
    pub const DISCARDED: u8 = OTHER | BY_KEYWORD;
}

/// Bits 53-57: the five per-object this-turn history flags together, in the
/// same bit order as `gx_prog::filter::turn_history` (bits 0..=4). The folds
/// of the events that make them write them, in no write-set (`emit::history`).
pub const TURN_HISTORY: Field = field(53, 5, false);

/// The `Candidate::turn_history` byte of facts word `w`:
/// [`TURN_HISTORY`] in the order of `gx_prog::filter::turn_history`.
#[inline]
pub const fn turn_history_byte(w: u64) -> u8 {
    get(w, TURN_HISTORY) as u8
}

/// The bits a stack-to-battlefield move keeps: bits 0 to 27.
pub const CARRY_MASK: u64 = 0x0FFF_FFFF;

/// The bits a copy of a stack object takes (CR 707.10): the choices made
/// casting the original, the alternative cost id, the option flags, the
/// referenced seat, how many cards are spliced on (CR 702.47a) and the
/// defending player an ability names. Not the cast-from `zone` nor the colours `spent`: a copy is
/// not cast and no mana was spent on it (CR 707.10).
pub const COPY_MASK: u64 =
    ALT.mask() | OPT.mask() | REF_SEAT.mask() | ATTACKED_SEAT.mask() | SPLICED.mask();

/// The values of [`ALT`] that say how a spell was cast, not which cost was paid (`gx_prog::casting::alt` names
/// them all). A copy of the spell isn't cast (CR 707.10), so it doesn't have them ([`copied`]).
pub mod cast_by {
    /// It was cast for an alternative cost that no keyword names.
    pub const PLAIN: u64 = 1;
    /// It was cast with an escape ability (CR 702.138b).
    pub const ESCAPE: u64 = 14;
    /// It was a foretold card before it was cast (CR 702.143c).
    pub const FORETELL: u64 = 16;
    /// It was cast by its own permission, for its mana cost (CR 601.3).
    pub const OWN_YARD: u64 = 17;
}

/// What a copy of a spell or an ability with the word `w` has of it (CR 707.10): the decisions and the costs
/// paid ([`COPY_MASK`]), without how it was cast. The escape or foretell cost was an alternative cost all the same.
#[inline]
pub fn copied(w: u64) -> u64 {
    // Engine point (CR 707.10): wrong, a copy was cast by the spell's own permission too.
    let own = OWN_FLASH.mask() * u64::from(crate::mutant::on("copy-was-cast-by-own-flash"));
    let kept = w & (COPY_MASK | own);
    let to = match get(w, ALT) {
        // Engine point (CR 707.10, 702.138b): wrong, a copy was cast as the spell was.
        _ if crate::mutant::on("copy-was-cast-too") => return kept,
        cast_by::ESCAPE | cast_by::FORETELL => cast_by::PLAIN,
        cast_by::OWN_YARD => 0,
        _ => return kept,
    };
    kept & !ALT.mask() | to << ALT.shift
}

// Single bits of `opt` (carried) and `desig` (not carried).

/// Gift promised (bit 8).
pub const GIFT: Field = field(8, 1, true);
/// Bargain paid (bit 9).
pub const BARGAINED: Field = field(9, 1, true);
/// Evidence collected (bit 10).
pub const EVIDENCE: Field = field(10, 1, true);
/// Casualty paid (bit 11).
pub const CASUALTY: Field = field(11, 1, true);
/// Offspring paid (bit 12).
pub const OFFSPRING: Field = field(12, 1, true);
/// Buyback paid (bit 13).
pub const BUYBACK: Field = field(13, 1, true);
/// The effect that let this spell be cast exiles it instead of putting it into a graveyard
/// (bit 14; CR 614.1a). Of the spell alone: the permanent it becomes does not have it (CR 400.7).
pub const INTO_EXILE: Field = field(14, 1, true);
/// Cast by its own permission to be cast as though it had flash, when nothing else allowed it (bit 22; CR 601.3, 702.8a):
/// in [`SPENT_RESERVE`], so carried with the spell's bits and in no copy, which isn't cast (CR 707.10).
pub const OWN_FLASH: Field = field(22, 1, true);
/// Bit 23: this permanent was cast by a player other than the controller it entered the
/// battlefield under (CR 601.2a, 603.4, 112.2); carried in [`SPENT_RESERVE`], not in `COPY_MASK`.
pub const CAST_BY_OTHER: Field = field(23, 1, true);

/// Encoded `Candidate::was_cast` byte from facts word `w`:
/// `0` = not cast, `1` = cast by another player, `2` = cast by the controller it entered under.
#[inline]
pub fn was_cast_code(w: u64) -> u8 {
    if get(w, ZONE) == 0 {
        0
    } else if get(w, CAST_BY_OTHER) != 0 {
        // Engine point (CR 601.2a, 603.4): wrong, cast by another reads as not cast.
        if crate::mutant::on("cast-by-other-reads-uncast") {
            0
        } else {
            1
        }
    } else {
        2
    }
}
/// Monstrous (bit 32).
pub const MONSTROUS: Field = field(32, 1, false);
/// Renowned (bit 33).
pub const RENOWNED: Field = field(33, 1, false);
/// Suspected (bit 34; CR 701.60a). The menace and the block rule are a continuous effect's
/// parts; the bit is what a filter and last known information read.
pub const SUSPECTED: Field = field(34, 1, false);
/// Unearthed (bit 35).
pub const UNEARTHED: Field = field(35, 1, false);
/// Echo asked (bit 36).
pub const ECHO_ASKED: Field = field(36, 1, false);
/// Exhaust ability 0 used (bit 37).
pub const EXHAUSTED_0: Field = field(37, 1, false);
/// Exhaust ability 1 used (bit 38).
pub const EXHAUSTED_1: Field = field(38, 1, false);
/// Tribute paid (bit 39).
pub const TRIBUTE_PAID: Field = field(39, 1, false);
/// Door 0 unlocked (bit 40).
pub const DOOR_0: Field = field(40, 1, false);
/// Door 1 unlocked (bit 41).
pub const DOOR_1: Field = field(41, 1, false);

/// How many doors the word `w` says are unlocked: two of a Room with both (CR 709.5, 709.5c).
pub fn open_doors(w: u64) -> u32 {
    let open = u32::from(get(w, DOOR_0) != 0) + u32::from(get(w, DOOR_1) != 0);
    // Engine point (CR 709.5, wrong): a Room with both doors unlocked has one.
    if crate::mutant::on("doors-count-rooms") {
        return open.min(1);
    }
    open
}

/// Phased out indirectly, with its host (bit 42; CR 702.26g).
pub const PHASED_INDIRECT: Field = field(42, 1, false);
/// Prepared (bit 43; CR 723.3a).
pub const PREPARED: Field = field(43, 1, false);
/// Phases in after the departed controller's turn would have begun (bit 44;
/// CR 702.26n).
pub const PHASE_IN_AFTER_LEAVER: Field = field(44, 1, false);
/// Saddled (bit 45; CR 702.171b): a designation until the cleanup step ends
/// "until end of turn" effects (CR 514.2) or the permanent leaves the
/// battlefield (CR 400.7). Not carried, not copiable.
pub const SADDLED: Field = field(45, 1, false);
/// Its base controller has had this phased-out permanent since their turn
/// began (bit 46; CR 302.6, 702.26d): what gave another player control ended
/// while it was out. Set as that turn begins, cleared once the permanent is
/// phased in and control has followed (`gx-core::control::follow::while_out`).
/// Not carried.
pub const HELD_WHILE_OUT: Field = field(46, 1, false);

/// Made by the card's own embalm ability (CR 702.128a): a token the ability's
/// own copy made, read as it enters and not copiable.
pub const EMBALMED: Field = field(47, 1, false);
/// Harnessed (bit 15; CR 701.64b): a designation until the permanent leaves the battlefield, not copiable. The bit
/// lies among a spell's option flags and is carried with them, but `Designate` writes it on a permanent alone
/// ([`At::Battlefield`]), so no spell has one to carry and a zone move clears it (CR 400.7).
pub const HARNESSED: Field = field(15, 1, true);
/// The fields with no designation id: emit writes them itself, as a move is made.
pub const NO_ID: &[Field] = &[CAST_BY_OTHER, MARK_SRC];

/// The bits no fact has yet, by container. A new fact takes its bits from here, in the same change:
/// [`OBJECT`], [`NO_ID`] and this list hold each bit of the word once. None is left.
pub const FREE: &[Field] = &[];

/// Designation ids this registry owns, appended after `PROTECTOR = 11`
/// (`event::designation` re-exports them). A new fact takes the id after the largest
/// one here, never one found by search.
pub mod id {
    /// A permanent is monstrous (battlefield, flag).
    pub const MONSTROUS: u8 = 12;
    /// A permanent is renowned (battlefield, flag).
    pub const RENOWNED: u8 = 13;
    /// A permanent is suspected (battlefield, flag; CR 701.60a).
    pub const SUSPECTED: u8 = 14;
    /// A permanent was unearthed (battlefield, flag).
    pub const UNEARTHED: u8 = 15;
    /// Echo was asked this upkeep (battlefield, flag).
    pub const ECHO_ASKED: u8 = 16;
    /// Exhaust ability 0 was used (battlefield, flag).
    pub const EXHAUSTED_0: u8 = 17;
    /// Exhaust ability 1 was used (battlefield, flag).
    pub const EXHAUSTED_1: u8 = 18;
    /// Tribute was paid (battlefield, flag).
    pub const TRIBUTE_PAID: u8 = 19;
    /// Door 0 is unlocked (battlefield, flag).
    pub const DOOR_0: u8 = 20;
    /// Door 1 is unlocked (battlefield, flag).
    pub const DOOR_1: u8 = 21;
    /// A permanent phased out because its host phased out (battlefield, flag;
    /// CR 702.26g). Cleared when it phases in, never carried.
    pub const PHASED_INDIRECT: u8 = 41;
    /// The gift was promised (stack, flag).
    pub const GIFT: u8 = 22;
    /// Bargain was paid (stack, flag).
    pub const BARGAINED: u8 = 23;
    /// Evidence was collected (stack, flag).
    pub const EVIDENCE: u8 = 24;
    /// Casualty was paid (stack, flag).
    pub const CASUALTY: u8 = 25;
    /// Offspring was paid (stack, flag).
    pub const OFFSPRING: u8 = 26;
    /// Buyback was paid (stack, flag).
    pub const BUYBACK: u8 = 27;
    /// The alternative cost id, 1 to 31 (stack, value).
    pub const ALT_COST: u8 = 28;
    /// The zone the spell was cast from + 1, 1 to 7 (stack, value).
    pub const CAST_FROM: u8 = 29;
    /// Colours of mana spent and adamant, 1 to 63 (stack, value).
    pub const SPENT: u8 = 30;
    /// A seat + 1, 1 to N (stack or battlefield, value).
    pub const REF_SEAT: u8 = 31;
    /// Echo due for seat + 1, 1 to N (battlefield, value).
    pub const ECHO_SEAT: u8 = 32;
    /// Seat fact: turns taken.
    pub const TURNS_TAKEN: u8 = 33;
    /// Seat fact: the ring-bearer's slot + 1.
    pub const RING_BEARER: u8 = 34;
    /// Seat fact: the ring's level.
    pub const RING_LEVEL: u8 = 35;
    /// Seat fact: the current room.
    pub const ROOM: u8 = 36;
    /// Seat fact: the dungeon's card id.
    pub const DUNGEON: u8 = 37;
    /// Seat fact: dungeons completed.
    pub const DUNGEONS_DONE: u8 = 38;
    /// Whether seat fact `id` is a kind of counter (CR 122.1), written by `AddCounters` and
    /// `RemoveCounters` alone, never as a mark.
    pub const fn is_counter(id: u8) -> bool {
        matches!(id, EXPERIENCE | TICKETS)
    }
    /// Seat fact: experience counters.
    pub const EXPERIENCE: u8 = 39;
    /// Seat fact: ticket counters.
    pub const TICKETS: u8 = 40;
    /// Seat fact: the starting life total (CR 103.4, 119.1).
    pub const START_LIFE: u8 = 42;
    /// Prepared (CR 723.3a).
    pub const PREPARED: u8 = 43;
    /// Phases in after a departed controller's turn would have begun (CR 702.26n).
    pub const PHASE_IN_AFTER_LEAVER: u8 = 44;
    /// The player this creature was declared to attack this combat, or the defending
    /// player an ability on the stack names, seat + 1, 1 to N (stack or battlefield, value;
    /// CR 508.5, 508.7a, 506.4).
    pub const ATTACKED_SEAT: u8 = 45;
    /// This permanent entered the battlefield this turn (battlefield, flag;
    /// CR 400.7, 403.4).
    pub const ENTERED_THIS_TURN: u8 = 46;
    /// This permanent was dealt damage this turn (battlefield, flag; CR 120.3,
    /// 120.3d, 701.15a).
    pub const WAS_DEALT_DAMAGE_THIS_TURN: u8 = 47;
    /// This permanent was declared as an attacker this turn (battlefield,
    /// flag; CR 508.4, 508.6).
    pub const ATTACKED_THIS_TURN: u8 = 48;
    /// This permanent dealt damage this turn (battlefield, flag; CR 120.2a,
    /// 120.3).
    pub const DEALT_DAMAGE_THIS_TURN: u8 = 49;
    /// An ability of this permanent was activated this turn (battlefield,
    /// flag; CR 700.10).
    pub const ACTIVATED_THIS_TURN: u8 = 50;
    /// Seat fact: seat + 1 of the player who controls this seat's turn now
    /// (CR 724.1, 724.9).
    pub const CONTROLLED_BY: u8 = 51;
    /// The spell's splice state, 1 to 7 (stack, value; CR 702.47b).
    pub const SPLICED: u8 = 52;
    /// This card was put into this graveyard this turn, 1 to 3 (graveyard,
    /// value: 1 battlefield, 2 library, 3 other; CR 400.7, 514.2).
    pub const ARRIVED: u8 = 53;
    /// This permanent is saddled (battlefield, flag; CR 702.171b).
    pub const SADDLED: u8 = 54;
    /// The base controller of this phased-out permanent has had it since their
    /// turn began (battlefield, flag; CR 302.6, 702.26d).
    pub const HELD_WHILE_OUT: u8 = 55;
    /// This spell is exiled instead of being put into a graveyard (stack, flag; CR 614.1a).
    pub const INTO_EXILE: u8 = 56;
    /// This spell was cast by its own permission as though it had flash, when nothing else allowed it (stack, flag; CR
    /// 601.3, 702.8a).
    pub const OWN_FLASH: u8 = 57;
    /// This token was made by the card's own embalm ability (battlefield, flag; CR 702.128a).
    pub const EMBALMED: u8 = 58;
    /// This permanent is harnessed (battlefield, flag; CR 701.64b).
    pub const HARNESSED: u8 = 59;
}

/// The zone an object must be in for an entry's designation.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum At {
    /// On the stack.
    Stack,
    /// On the battlefield.
    Battlefield,
    /// On the stack or the battlefield.
    StackOrBattlefield,
    /// In any seat's graveyard.
    Graveyard,
}

/// One designation of an object: its id, its field, whether the event's
/// value is written (else the field is a flag set to 1) and where it applies.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Entry {
    /// The designation id (`id`).
    pub id: u8,
    /// The field written.
    pub field: Field,
    /// Whether the event's value is written; else a flag.
    pub value: bool,
    /// Where the object must be.
    pub at: At,
}

const fn flag(id: u8, field: Field, at: At) -> Entry {
    Entry {
        id,
        field,
        value: false,
        at,
    }
}

const fn val(id: u8, field: Field, at: At) -> Entry {
    Entry {
        id,
        field,
        value: true,
        at,
    }
}

/// Every object designation, in id order (sorted by `id` for the lookup).
pub const OBJECT: &[Entry] = &[
    flag(id::MONSTROUS, MONSTROUS, At::Battlefield),
    flag(id::RENOWNED, RENOWNED, At::Battlefield),
    flag(id::SUSPECTED, SUSPECTED, At::Battlefield),
    flag(id::UNEARTHED, UNEARTHED, At::Battlefield),
    flag(id::ECHO_ASKED, ECHO_ASKED, At::Battlefield),
    flag(id::EXHAUSTED_0, EXHAUSTED_0, At::Battlefield),
    flag(id::EXHAUSTED_1, EXHAUSTED_1, At::Battlefield),
    flag(id::TRIBUTE_PAID, TRIBUTE_PAID, At::Battlefield),
    flag(id::DOOR_0, DOOR_0, At::Battlefield),
    flag(id::DOOR_1, DOOR_1, At::Battlefield),
    flag(id::GIFT, GIFT, At::Stack),
    flag(id::BARGAINED, BARGAINED, At::Stack),
    flag(id::EVIDENCE, EVIDENCE, At::Stack),
    flag(id::CASUALTY, CASUALTY, At::Stack),
    flag(id::OFFSPRING, OFFSPRING, At::Stack),
    flag(id::BUYBACK, BUYBACK, At::Stack),
    val(id::ALT_COST, ALT, At::Stack),
    val(id::CAST_FROM, ZONE, At::Stack),
    val(id::SPENT, SPENT, At::Stack),
    val(id::REF_SEAT, REF_SEAT, At::StackOrBattlefield),
    val(id::ECHO_SEAT, ECHO_SEAT, At::Battlefield),
    flag(id::PHASED_INDIRECT, PHASED_INDIRECT, At::Battlefield),
    flag(id::PREPARED, PREPARED, At::Battlefield),
    flag(
        id::PHASE_IN_AFTER_LEAVER,
        PHASE_IN_AFTER_LEAVER,
        At::Battlefield,
    ),
    val(id::ATTACKED_SEAT, ATTACKED_SEAT, At::StackOrBattlefield),
    flag(id::ENTERED_THIS_TURN, ENTERED_THIS_TURN, At::Battlefield),
    flag(
        id::WAS_DEALT_DAMAGE_THIS_TURN,
        WAS_DEALT_DAMAGE_THIS_TURN,
        At::Battlefield,
    ),
    flag(id::ATTACKED_THIS_TURN, ATTACKED_THIS_TURN, At::Battlefield),
    flag(
        id::DEALT_DAMAGE_THIS_TURN,
        DEALT_DAMAGE_THIS_TURN,
        At::Battlefield,
    ),
    flag(
        id::ACTIVATED_THIS_TURN,
        ACTIVATED_THIS_TURN,
        At::Battlefield,
    ),
    val(id::SPLICED, SPLICED, At::Stack),
    val(id::ARRIVED, ARRIVED, At::Graveyard),
    flag(id::SADDLED, SADDLED, At::Battlefield),
    flag(id::HELD_WHILE_OUT, HELD_WHILE_OUT, At::Battlefield),
    flag(id::INTO_EXILE, INTO_EXILE, At::Stack),
    flag(id::OWN_FLASH, OWN_FLASH, At::Stack),
    flag(id::EMBALMED, EMBALMED, At::Battlefield),
    flag(id::HARNESSED, HARNESSED, At::Battlefield),
];

/// The object entry of designation `id`.
pub fn object_entry(id: u8) -> Option<&'static Entry> {
    OBJECT.iter().find(|e| e.id == id)
}

impl Entry {
    /// The largest value a `Designate` of this entry writes at `n` seats:
    /// the field's range, and for a seat field the seat count.
    pub const fn max_value(&self, n: usize) -> u64 {
        let m = self.field.max();
        if self.field.shift == REF_SEAT.shift
            || self.field.shift == ECHO_SEAT.shift
            || self.field.shift == ATTACKED_SEAT.shift
        {
            if (n as u64) < m { n as u64 } else { m }
        } else {
            m
        }
    }
}

/// A field of the seat facts record: its id, byte offset and width.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SeatField {
    /// The designation id (`id`).
    pub id: u8,
    /// Byte offset in the 16-byte record.
    pub offset: u8,
    /// Width in bytes (1 or 2).
    pub bytes: u8,
}

const fn sf(id: u8, offset: u8, bytes: u8) -> SeatField {
    SeatField { id, offset, bytes }
}

/// Every seat fact.
pub const SEAT: &[SeatField] = &[
    sf(id::TURNS_TAKEN, 0, 2),
    sf(id::RING_BEARER, 2, 2),
    sf(id::RING_LEVEL, 4, 1),
    sf(id::ROOM, 5, 1),
    sf(id::DUNGEON, 6, 2),
    sf(id::DUNGEONS_DONE, 8, 1),
    sf(id::START_LIFE, 9, 1),
    sf(id::EXPERIENCE, 10, 2),
    sf(id::TICKETS, 12, 2),
    sf(id::CONTROLLED_BY, 14, 1),
];

/// The record's reserve bytes as (offset, length): `reserve`.
pub const SEAT_RESERVE: &[(u8, u8)] = &[(15, 1)];

/// The seat entry of designation `id`.
pub fn seat_entry(id: u8) -> Option<&'static SeatField> {
    SEAT.iter().find(|e| e.id == id)
}

/// Bytes of one seat facts record.
pub const SEAT_BYTES: usize = SeatFacts::SIZE;

/// A seat facts record as little-endian bytes in layout order (the journal's
/// prior bytes and the wire form).
pub const fn seat_facts_to_bytes(s: &SeatFacts) -> [u8; SEAT_BYTES] {
    let mut b = [0u8; SEAT_BYTES];
    let (t, r, e, k) = (
        s.turns_taken.to_le_bytes(),
        s.ring_bearer.to_le_bytes(),
        s.dungeon.to_le_bytes(),
        s.experience.to_le_bytes(),
    );
    b[0] = t[0];
    b[1] = t[1];
    b[2] = r[0];
    b[3] = r[1];
    b[4] = s.ring_level;
    b[5] = s.room;
    b[6] = e[0];
    b[7] = e[1];
    b[8] = s.dungeons_done;
    b[9] = s.start_life;
    b[10] = k[0];
    b[11] = k[1];
    let i = s.tickets.to_le_bytes();
    b[12] = i[0];
    b[13] = i[1];
    b[14] = s.ctl_by;
    b[15] = s.reserve;
    b
}

/// The inverse of [`seat_facts_to_bytes`].
pub const fn seat_facts_from_bytes(b: &[u8; SEAT_BYTES]) -> SeatFacts {
    SeatFacts {
        turns_taken: u16::from_le_bytes([b[0], b[1]]),
        ring_bearer: u16::from_le_bytes([b[2], b[3]]),
        ring_level: b[4],
        room: b[5],
        dungeon: u16::from_le_bytes([b[6], b[7]]),
        dungeons_done: b[8],
        start_life: b[9],
        experience: u16::from_le_bytes([b[10], b[11]]),
        tickets: u16::from_le_bytes([b[12], b[13]]),
        ctl_by: b[14],
        reserve: b[15],
    }
}

#[cfg(test)]
mod tests {
    use super::{chars_spill_kind, lki_spill_kind};

    /// The two pools share `ChSpill`'s numbering, so a code the derived pool
    /// writes must not read as the store pool's kind, or the other way round.
    #[test]
    fn the_two_spill_kind_registries_name_no_code_in_common() {
        let chars = [
            chars_spill_kind::GRANTED_TRIGGER,
            chars_spill_kind::GRANTED_PROTECTION,
            chars_spill_kind::GRANTED_LANDWALK,
            chars_spill_kind::GRANTED_PROTECTION_CHOSEN,
            chars_spill_kind::GRANTED_ONCE_TRIGGER,
            chars_spill_kind::GRANTED_NAMED_TRIGGER,
            chars_spill_kind::BASE_SIZE,
        ];
        let lki = [
            lki_spill_kind::FACTS,
            lki_spill_kind::COUNTERS,
            lki_spill_kind::SPELL,
            lki_spill_kind::ATTACHED,
            lki_spill_kind::BLOCKING,
            lki_spill_kind::ABILITY,
            lki_spill_kind::BLOCKED_BY,
            lki_spill_kind::STICKERS,
        ];
        assert!(
            chars.iter().all(|c| !lki.contains(c)),
            "{chars:?} and {lki:?} collide"
        );
    }
}
