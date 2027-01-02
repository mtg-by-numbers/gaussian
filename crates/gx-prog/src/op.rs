//! `gx-prog::op`: the op set and its 8-byte encoding.
//!
//! Design: [02-ir-program-filters.md, "Op catalogue"](../../../docs/hld/02-ir-program-filters.md#op-catalogue); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! - [`Opcode`] and the op table [`TABLE`] (name, operand slots, read facets as
//!   a `u64` facet set, chars fields, emitted kinds as a `u128` kind mask);
//! - [`Instr`] and [`Arg`]: typed operands, [`Instr::encode`] and
//!   [`Instr::decode`] over the generated 8-byte [`Op`](d02_ir_program_filters::Op);
//! - [`disassemble`], [`parse_line`] and [`assemble`]: one line of text per op.
//!
//! Nothing here allocates (`tests/op_alloc.rs`).

mod amount;
pub mod choose;
mod code;
mod enc;
mod sets;
mod text;

pub use amount::{AMOUNTS, NOT_AMOUNTS, amount_operand};
pub use choose::{choose_hand, choose_objs, choose_option, search_look};
pub use code::{
    COUNT, DEFERRED, FREE, Mode, OpGroup, OpInfo, Opcode, ROWS, Slot, TABLE, is_deferred,
};
pub use enc::{
    Arg, CTX_SLOTS, Ctx, DecodeError, EncodeError, FOLLOW_SOURCE_EXILE, FOLLOW_SOURCE_GRAVE,
    FOLLOW_SUBJECT, Instr, REGS, key_operand, next_attack, zone_operand,
};
pub use sets::{RANDOM_ORDER, SetAccess, set_regs};
pub use text::{AsmError, AsmErrorKind, DisError, assemble, disassemble, parse_line};

/// The spec tables from `docs/hld/spec/` (tools/gen/events.py): store facets,
/// chars fields and 03's event kinds, with the numbers `gx-state::event` uses.
/// The crate graph (00-overview) gives `gx-prog` no `gx-state` edge, so the op
/// table reads the same generated tables rather than the crate.
pub mod spec {
    include!(env!("GX_GEN_EVENTS"));
}

// Program records from docs/hld/layouts/02-*.toml (tools/gen/layouts.py);
// generated at build time, never committed.
include!(env!("GX_GEN_LAYOUTS"));

/// `BASE_PT`'s index that asks no size: 0 while `obj` is still the object it was, phased out or not
/// (CR 702.26d), and dead once it has left (CR 400.7).
pub const BASE_PT_HAS_NOT_LEFT: u16 = 2;

/// `TAP`'s `b`: the permanent's controller taps it, not the routine's (CR 701.26a): "that player
/// taps an untapped creature they control".
pub const TAPPED_BY_ITS_CONTROLLER: u16 = 1;

/// The second operand of `REGENERATE` that makes no shield: the permanent can't be regenerated this turn
/// (CR 701.19c). A shield's duration code is far below.
pub const CANT_REGENERATE: u16 = 0x100;
/// Bit of the cause operand of `MOVE` and `MOVE_SET`: every player sees which card it is that moves (one
/// named out of a revealed hand, the top card), so in a library who knew it still does (CR 401.2, 701.20a),
/// and in a hand all of them know it (400.2).
pub const SHOWN_MOVE: u16 = 1 << 10;

/// Bit of the cause operand of a `MOVE_SET` to the bottom in a random order: the cards' owner looked at them
/// and took some unseen, so they alone know one that goes there alone (CR 701.20e, 401.2).
pub const OWNER_SAW_MOVE: u16 = 1 << 11;

/// Bit of the cause operand of `MOVE_SET`: a member the move put into another public zone than the one it names
/// stays in the set (CR 400.7j, 614.6): the card exiled instead of being put into a graveyard is the "it" of the
/// next sentence.
pub const FOUND_IN_PUBLIC: u16 = 1 << 12;

/// Bit of the cause operand of `MOVE_SET`: of a melded or merged permanent the set gathers one card, one that went
/// where the move was going, and not a commander put into the command zone (CR 713.8e, 731.3, 903.9c). For a set whose
/// members are only counted: the other cards are in no register.
pub const ONE_FOR_EACH: u16 = 1 << 13;
const _: () =
    assert!((FOUND_IN_PUBLIC | ONE_FOR_EACH) & (0x3FF | SHOWN_MOVE | OWNER_SAW_MOVE) == 0);

/// The choice-slot immediate of `CHOOSE_VALUE` that offers `n` options is
/// `OPTION_BASE + n` (CR 608.2d, 700.2; `gx-core::control::choose::option`);
/// immediate 0 chooses a card name.
pub const OPTION_BASE: u16 = 0x100;
/// The choice-slot immediate of `CHOOSE_VALUE` that chooses a creature type
/// (CR 608.2d, 205.3m): the answer is the subtype id, kept on the resolving
/// spell or ability as its chosen type (CR 607.2;
/// `gx-core::control::choose::chosen`).
pub const CHOICE_TYPE: u16 = 1;
/// [`CHOICE_TYPE`] without the type whose subtype id the destination register holds: "choose a
/// creature type other than Wall" (CR 608.2d).
pub const CHOICE_TYPE_EXCEPT: u16 = 2;
/// The choice-slot immediate of `CHOOSE_VALUE` for one number from a lowest to a highest (CR 107.1,
/// 608.2d): the destination register holds [`number_range`], and the answer is the number itself.
pub const CHOICE_NUMBER: u16 = 3;
/// The largest number a question offers, of units to pay (`gx-core` `exec::pay`) or of a [`CHOICE_NUMBER`] choice:
/// the question counts its options, one more, in a byte. A player who could name more is offered no more.
pub const ANY_MOST: u8 = 250;
/// The largest number a [`CHOICE_NUMBER`] choice with a printed lowest above 0 offers, and the largest that can be
/// its lowest: the question keeps what it leaves out as a mask. From 0 it offers up to [`ANY_MOST`].
pub const NUMBER_MOST: u8 = 31;
/// See [`NUMBER_MOST`].
pub const NUMBER_LOWEST: u8 = 8;

/// The word a [`CHOICE_NUMBER`] choice from `lo` to `hi` reads; `None` for a range it can't pose.
pub const fn number_range(lo: u8, hi: u8) -> Option<u16> {
    let most = if lo == 0 { ANY_MOST } else { NUMBER_MOST };
    if lo < hi && lo <= NUMBER_LOWEST && hi <= most {
        Some(u16::from_le_bytes([lo, hi]))
    } else {
        None
    }
}
/// The choice-slot immediates `CHOICE_COUNTER + r` of `CHOOSE_VALUE` choose a kind among the
/// counters on the object or player in register `r` (CR 122.1, 608.2d): the answer is the
/// counter id. One kind is taken without a question and none leaves 0.
pub const CHOICE_COUNTER: u16 = 0x10;
/// The choice-slot immediates `CHOICE_NEXT_COUNTER + r` of `CHOOSE_VALUE` ask nothing: the destination, a counter
/// id or 0, becomes the next higher id of a kind that is on the object or player in register `r`, 0 past the
/// last (CR 122.1). A choice of how many of each kind goes over them so.
pub const CHOICE_NEXT_COUNTER: u16 = 0x20;
/// The high byte `COUNT_IN + r` of a `MOVE_COUNTERS` word: as many counters as register `r` holds move, none for
/// 0 (CR 122.5).
pub const COUNT_IN: u16 = 0xF0;
/// The counter operands `COUNTER_IN + r` of `ADD_COUNTERS`, `REMOVE_COUNTERS`, `COUNT_COUNTERS` and
/// `MOVE_COUNTERS` (there the low byte): the kind is the one register `r` holds, and with none
/// there nothing happens. Past every counter id and below the filters' "any kind".
pub const COUNTER_IN: u16 = 0xF0;
/// The choice-slot immediates `CHOICE_NAME + r` of `CHOOSE_VALUE` choose a card name rule `r` of
/// `chosen::NAME_RULES` allows (CR 201.4a; `choose::name_choice`). Rule 0, any name, is immediate 0.
pub const CHOICE_NAME: u16 = 0x80;
// Each block of choice-slot immediates ends before the next begins.
const _: () = assert!(
    CHOICE_NUMBER < CHOICE_COUNTER
        && CHOICE_COUNTER + enc::REGS <= CHOICE_NEXT_COUNTER
        && CHOICE_NEXT_COUNTER + enc::REGS <= CHOICE_NAME
        && COUNT_IN + enc::REGS <= 0x100
        && CHOICE_NAME + crate::chosen::NAME_RULES.len() as u16 <= OPTION_BASE
        && COUNTER_IN + enc::REGS <= filter_any()
);
/// The filters' "any kind", as a counter operand.
const fn filter_any() -> u16 {
    crate::filter::atom::ANY_COUNTER as u16
}

/// The register a counter operand names its kind by ([`COUNTER_IN`]); `None` for a kind itself.
pub const fn counter_in(id: u16) -> Option<u8> {
    if id >= COUNTER_IN && id < COUNTER_IN + enc::REGS {
        Some((id - COUNTER_IN) as u8)
    } else {
        None
    }
}

/// Where the counter immediate of `ADD_COUNTERS` says who puts the counters (CR 122.6):
/// `0` for the ability's controller, `1 + r` for the seat held in register `r`.
pub const COUNTER_PUTTER_SHIFT: u16 = 12;

/// Mask of the counter kind and flags below [`COUNTER_PUTTER_SHIFT`].
pub const COUNTER_KIND_MASK: u16 = (1 << COUNTER_PUTTER_SHIFT) - 1;

const _: () = assert!(0x401 <= COUNTER_KIND_MASK && COUNTER_IN + enc::REGS <= COUNTER_KIND_MASK);

/// The register holding the putting seat of an `ADD_COUNTERS` counter operand (`None` for the
/// ability's controller).
pub const fn counter_putter(imm: u16) -> Option<u8> {
    let p = imm >> COUNTER_PUTTER_SHIFT;
    if p >= 1 && p <= enc::REGS {
        Some((p - 1) as u8)
    } else {
        None
    }
}
/// The most options a `CHOOSE_VALUE` option choice offers: the card types a card can have are nine (CR 205.2a).
pub const OPTION_MAX: u16 = 9;
/// A flag of the option immediate: a seat that has left is not asked and the
/// answer stays 0, where otherwise its choice passes to a live seat (CR 800.4g).
pub const OPTION_LIVE: u16 = 0x200;
/// A flag of the immediate of a one-pick option choice (in a multi-pick these bits are its `max`):
/// option `i` is to draw `i` cards, so one that the chooser may not draw is not offered (CR 121.2b,
/// 121.3).
pub const OPTION_DRAWS: u16 = 0x800;
/// Where the immediate of a one-pick option choice says that it is a vote for a word (in a multi-pick these bits are
/// its `max`): 1 + the register that holds the votes for option 0 so far, those for option `i` `i` registers on, and 0
/// for no vote (CR 701.38b). Who votes is told of them (CR 101.4b).
pub const OPTION_VOTES: u16 = 12;

const _: () =
    assert!((OPTION_DRAWS | OPTION_LIVE | choose_option::MULTI | OPTION_BASE) >> OPTION_VOTES == 0);
// No bit of a one-pick choice, nor the mark of a multi-pick, whose `max` the bit would be part of.
const _: () = assert!(OPTION_DRAWS & (OPTION_BASE | OPTION_LIVE | choose_option::MULTI | 0xF) == 0);
/// Where the chooser operand of a one-pick option choice holds the options that can't be done (CR
/// 608.2d): bit `OPTION_BARRED + i` for option `i`, above the seat. They are not listed, and with
/// one option left or none nothing is asked.
pub const OPTION_BARRED: u32 = 8;

/// Whether `ops` add one mana of a type that the permanent tapped for mana produced (CR 106.12a), and do nothing else:
/// they start from the types in `ctx.event_b`, a bit for each, which no other routine reads.
pub fn adds_of_tap(ops: &[d02_ir_program_filters::Op]) -> bool {
    ops.first()
        .and_then(|o| Instr::decode(*o).ok())
        .is_some_and(|i| i.args.contains(&Arg::Ctx(Ctx::EventB)))
}
/// How many options, from the first, can be left out, and the most that a choice of several has: a frame holds one
/// byte of them.
pub const OPTION_BARS: u16 = 8;
/// `EXCHANGE_LIFE`'s third operand, where the second is a permanent (CR 701.12g).
pub mod life_for {
    const TOUGHNESS: u16 = 0x10;

    /// The register that says whether the exchange was made, and which size takes part.
    pub const fn pack(done: u8, toughness: bool) -> u16 {
        done as u16 & 15 | if toughness { TOUGHNESS } else { 0 }
    }

    /// What [`pack`] put together.
    pub const fn unpack(how: u16) -> (u8, bool) {
        ((how & 15) as u8, how & TOUGHNESS != 0)
    }
}
/// `SET_FACE`'s third operand when the routine asks whether a transform, convert or flip
/// can happen (CR 608.2c, 608.2d, 701.27, 701.28): the probe bit set and the low four bits
/// naming the destination register (1 if it would turn, 0 otherwise; no event is staged).
pub mod face_can {
    const PROBE: u16 = 0x10;
    const TURN_UP: u16 = 0x20;
    const CARD: u16 = 0x40;

    /// Packs destination register `dst` into a `SET_FACE` probe operand.
    pub const fn pack(dst: u8) -> u16 {
        PROBE | (dst as u16 & 15)
    }

    /// The destination register if `c` is a probe operand, else `None`.
    pub const fn unpack(c: u16) -> Option<u8> {
        if c & PROBE != 0 {
            Some((c & 15) as u8)
        } else {
            None
        }
    }

    /// Packs destination register `dst` into a `SET_FACE` probe operand asking whether the
    /// permanent can be turned face up (CR 701.40g, 701.58g, 708.8): one that is face down and
    /// not an instant or sorcery card; a spell card is revealed by the probe.
    pub const fn pack_turn_up(dst: u8) -> u16 {
        TURN_UP | (dst as u16 & 15)
    }

    /// Packs destination register `dst` into a `SET_FACE` probe operand asking whether the card
    /// that represents the face-down permanent is a creature card (CR 701.20a, 708.2a).
    pub const fn pack_creature_card(dst: u8) -> u16 {
        pack_turn_up(dst) | CARD
    }

    /// Whether the turn-up probe operand `c` is the creature-card test.
    pub const fn asks_card(c: u16) -> bool {
        c & CARD != 0
    }

    /// The destination register of the probe operand `c` of either kind, else `None`.
    pub const fn dest(c: u16) -> Option<u8> {
        match unpack(c) {
            None => unpack_turn_up(c),
            d => d,
        }
    }

    /// The destination register if `c` is a turn-up probe operand, else `None`.
    pub const fn unpack_turn_up(c: u16) -> Option<u8> {
        if c & TURN_UP != 0 {
            Some((c & 15) as u8)
        } else {
            None
        }
    }
}
/// `SHIELD`'s `form` operand (02 "Op catalogue"; CR 615.7): `0x00..=0x7F` stages
/// a body row (definition index on the creating routine); `SHIELD_PLAIN` (`0x80`)
/// stages a plain prevention shield row (`flags = 0`, `rider = 0`);
/// `SHIELD_ONCE_SOURCE` (`0x81`) and `SHIELD_ONCE_SOURCE_ANY` (`0x82`) stage a
/// `ONCE` all-damage shield row keyed to chosen source `b` (`0x81`: fixed
/// recipient `a`; `0x82`: any recipient).
pub const SHIELD_PLAIN: u16 = 0x80;
/// In the `form` of a body row, above its definition index: its first use ends it (CR 615.8).
pub const SHIELD_BODY_ONCE: u16 = 1 << 10;
/// Beside [`SHIELD_BODY_ONCE`]: the row covers the next `b` damage, so 0 makes none (CR 615.7).
pub const SHIELD_BODY_COUNTED: u16 = 1 << 11;
/// In the `form` of a body row: what it keeps is a damage source that was chosen, which may stand for an object
/// that is gone (CR 609.7a).
pub const SHIELD_BODY_CHOSEN: u16 = 1 << 14;
/// In the `form` of a body row: what it keeps is what the text that follows it is about, not whom it protects
/// (CR 615.5, 800.4a).
pub const SHIELD_BODY_FOR_TEXT: u16 = 1 << 15;
/// Where the `form` of a body row holds the code of what ends it, two bits: the shield row's own
/// `expires` code (07-shield.toml; CR 611.2a).
const SHIELD_BODY_ENDS: u32 = 12;

/// The body row `form` that ends as the code `ends` says (2: no clock ends it, "for the rest of the
/// game"); `None` for a form that is no body row, and for no such code.
pub const fn with_body_ends(form: u16, ends: u8) -> Option<u16> {
    if form & 0xFF >= SHIELD_PLAIN || ends > 3 {
        return None;
    }
    Some(form & !(3 << SHIELD_BODY_ENDS) | (ends as u16) << SHIELD_BODY_ENDS)
}

/// `form` of a body row that keeps a chosen damage source ([`SHIELD_BODY_CHOSEN`]); `None` for any other form,
/// where the bit is a property of the source.
pub const fn with_body_chosen(form: u16) -> Option<u16> {
    if form & 0xFF >= SHIELD_PLAIN {
        return None;
    }
    Some(form | SHIELD_BODY_CHOSEN)
}

/// The first of the three registers that [`with_body_chosen_reg`] names.
const SHIELD_BODY_REG: u8 = REGS as u8 - 3;

/// `form` of a body row that keeps the chosen damage source in register `reg` in place of its maker, beside the
/// object that it keeps (CR 609.7a); `None` for any other form, and for a register below the last three.
pub const fn with_body_chosen_reg(form: u16, reg: u8) -> Option<u16> {
    if form & 0xFF >= SHIELD_PLAIN || reg < SHIELD_BODY_REG || reg as u16 >= REGS {
        return None;
    }
    Some(form & !(3 << 8) | ((reg - SHIELD_BODY_REG + 1) as u16) << 8)
}

/// The register that [`with_body_chosen_reg`] put into `form`.
pub const fn body_chosen_reg(form: u16) -> Option<u8> {
    let k = (form >> 8 & 3) as u8;
    if form & 0xFF >= SHIELD_PLAIN || k == 0 {
        return None;
    }
    Some(SHIELD_BODY_REG + k - 1)
}

/// The code of what ends the body row of `form`; `None` where [`with_body_ends`] writes none. In a
/// form of a chosen source the same bits are properties of that source ([`SHIELD_PROPS_SHIFT`]).
pub const fn body_ends(form: u16) -> Option<u8> {
    let ends = (form >> SHIELD_BODY_ENDS & 3) as u8;
    if form & 0xFF >= SHIELD_PLAIN {
        None
    } else {
        Some(ends)
    }
}

/// No form with source properties or a destination in its high byte is a body row's.
const _: () = {
    let mut form = 0u16;
    while form <= 0xFF {
        assert!(!(once_source(form) || redirect_dest(form)) || body_ends(form).is_none());
        form += 1;
    }
};

/// `SHIELD`'s recipient `a` for a row that keeps no one object or player: no seat's
/// departure ends it (CR 611.2a, 800.4a). `gx_state::event::SEAT_NONE`, held equal in gx-core.
pub const SHIELD_NO_RECIPIENT: u16 = 15;
/// `SHIELD` form: single-event (`ONCE`) chosen-source shield for fixed recipient `a` (CR 615.6, 615.8).
pub const SHIELD_ONCE_SOURCE: u16 = 0x81;
/// `SHIELD` form: single-event (`ONCE`) chosen-source shield for any recipient (CR 615.6, 615.8).
pub const SHIELD_ONCE_SOURCE_ANY: u16 = 0x82;
/// `SHIELD` form: a plain shield row whose damage is dealt to the creating
/// permanent instead of the recipient (CR 614.9; its `rider` holds the redirect routine).
pub const SHIELD_REDIRECT_THIS: u16 = 0x90;
/// `SHIELD` form: a plain shield row whose damage is dealt to the creating
/// effect's controller instead (CR 614.9).
pub const SHIELD_REDIRECT_YOU: u16 = 0x91;
/// `SHIELD` form: `SHIELD_ONCE_SOURCE` that redirects to the controller (CR 614.9).
pub const SHIELD_ONCE_SOURCE_YOU: u16 = 0x92;
/// `SHIELD` form: `SHIELD_ONCE_SOURCE_ANY` that redirects to the controller (CR 614.9).
pub const SHIELD_ONCE_SOURCE_ANY_YOU: u16 = 0x93;
/// `SHIELD` form: single-event (`ONCE`) step-skip shield for seat `a` ending at
/// cleanup (CR 500.11, 614.10, 514.2); `b` holds `1 + step_id` (1 untap, 2 upkeep, 3 draw).
pub const SHIELD_SKIP_STEP_THIS_TURN: u16 = 0x94;
/// `SHIELD` form: `SHIELD_ONCE_SOURCE` whose controller gains the life prevented (CR 615.5).
pub const SHIELD_ONCE_SOURCE_GAIN: u16 = 0x95;
/// `SHIELD` form: `SHIELD_ONCE_SOURCE_ANY` whose controller gains the life prevented (CR 615.5).
pub const SHIELD_ONCE_SOURCE_ANY_GAIN: u16 = 0x96;
/// `SHIELD` form: `SHIELD_ONCE_SOURCE` whose controller exiles as many cards from the top of their library (CR 615.5).
pub const SHIELD_ONCE_SOURCE_EXILE: u16 = 0x97;
/// `SHIELD` form: `SHIELD_ONCE_SOURCE_ANY` whose controller exiles as many cards from the top of their library (CR 615.5).
pub const SHIELD_ONCE_SOURCE_ANY_EXILE: u16 = 0x98;
/// `SHIELD` form: `SHIELD_ONCE_SOURCE` that redirects to the source's controller (CR 614.9).
pub const SHIELD_ONCE_SOURCE_BACK: u16 = 0x99;
/// `SHIELD` form: `SHIELD_ONCE_SOURCE_ANY` that redirects to the source's controller (CR 614.9).
pub const SHIELD_ONCE_SOURCE_ANY_BACK: u16 = 0x9A;
/// `SHIELD` form: plain redirect shield whose destination (object or seat) sits in register
/// `form >> SHIELD_PROPS_SHIFT` (CR 614.9, 615.7).
pub const SHIELD_REDIRECT_DEST: u16 = 0x9B;
/// `SHIELD` form: all-turn chosen-source prevention shield for fixed recipient `a` (CR 615.1, 615.6).
pub const SHIELD_ALL_SOURCE: u16 = 0x9D;
/// `SHIELD` form: all-turn chosen-source prevention shield for any recipient (CR 615.1, 615.6).
pub const SHIELD_ALL_SOURCE_ANY: u16 = 0x9E;

/// Whether `form` stages a shield row keyed to one chosen source of damage.
pub const fn once_source(form: u16) -> bool {
    matches!(
        form & 0xFF,
        SHIELD_ONCE_SOURCE
            | SHIELD_ONCE_SOURCE_ANY
            | SHIELD_ONCE_SOURCE_YOU
            | SHIELD_ONCE_SOURCE_ANY_YOU
            | SHIELD_ONCE_SOURCE_GAIN
            ..=SHIELD_ONCE_SOURCE_ANY_BACK | SHIELD_ALL_SOURCE | SHIELD_ALL_SOURCE_ANY
    )
}

/// Whether a [`once_source`] `form` lasts all turn rather than one event (CR 615.1).
pub const fn all_turn_source(form: u16) -> bool {
    matches!(form & 0xFF, SHIELD_ALL_SOURCE | SHIELD_ALL_SOURCE_ANY)
}

/// Whether `form` stages a redirect shield to the destination in `form >> SHIELD_PROPS_SHIFT`.
pub const fn redirect_dest(form: u16) -> bool {
    form & 0xFF == SHIELD_REDIRECT_DEST
}

/// Whether a [`once_source`] `form` covers damage to any recipient.
pub const fn once_source_any(form: u16) -> bool {
    matches!(
        form & 0xFF,
        SHIELD_ONCE_SOURCE_ANY
            | SHIELD_ONCE_SOURCE_ANY_YOU
            | SHIELD_ONCE_SOURCE_ANY_GAIN
            | SHIELD_ONCE_SOURCE_ANY_EXILE
            | SHIELD_ONCE_SOURCE_ANY_BACK
            | SHIELD_ALL_SOURCE_ANY
    )
}

/// Whether `ops` copy a stack object (`Program::has_spell_copy`, CR 707.10).
pub fn copies_spell(ops: &[d02_ir_program_filters::Op]) -> bool {
    let of = |op: &d02_ir_program_filters::Op| {
        op.is(Opcode::CopyStackObject)
            || op.is(Opcode::CopyStackObjectSame)
            || op.is(Opcode::CopyStackObjectTo)
            || op.is(Opcode::CopyStackObjectFor)
            || op.is(Opcode::CopyStackObjectExcept)
    };
    ops.iter().any(of)
}

/// Whether `ops` count stickers (`Program::counts_stickers`, CR 123.4).
pub fn counts_stickers(ops: &[d02_ir_program_filters::Op]) -> bool {
    ops.iter().any(|op| op.is(Opcode::CountStickers))
}

/// Whether `ops` have their source keep a choice, link exiled cards to it or read them (`Program::links_cards`, CR 607.2a). The
/// link that the `DELAY` after it takes back ([`crate::delayed::LINK`]) is none.
pub fn links_cards(ops: &[d02_ir_program_filters::Op]) -> bool {
    let kept = |op: &d02_ir_program_filters::Op| {
        let to = Instr::decode(*op).map(|i| i.args[1]);
        op.is(Opcode::Link) && to != Ok(Arg::Imm(u16::from(crate::delayed::LINK)))
    };
    (ops.iter()).any(|op| op.is(Opcode::LinkedSet) || op.is(Opcode::Hideaway) || kept(op))
        || crate::chosen::keeps(ops)
}

/// Whether `ops` make a shield of a source of damage a player chooses (CR 609.7a).
pub fn picks_source(ops: &[d02_ir_program_filters::Op]) -> bool {
    ops.iter().any(|op| {
        op.is(Opcode::Shield)
            && Instr::decode(*op).is_ok_and(|i| matches!(i.args[2], Arg::Imm(k) if once_source(k)))
    })
}

/// The durations of an effect that follow the source of the ability that makes it (CR 611.2b), a bit each.
pub mod while_kind {
    /// For as long as the source remains tapped.
    pub const TAPPED: u8 = 1;
    /// For as long as the ability's controller controls the source.
    pub const CONTROLLED: u8 = 2;
    /// For as long as the source stays on the battlefield and phased in (CR 702.26f).
    pub const PHASED_IN: u8 = 4;

    /// The bit of `ADD_EFFECT`'s duration code `dur` (`ce::dur`), 0 for any other duration.
    #[must_use]
    pub const fn of(dur: u8) -> u8 {
        match dur {
            4 => CONTROLLED,
            8 => TAPPED,
            14 => CONTROLLED | TAPPED,
            10 => PHASED_IN,
            _ => 0,
        }
    }
}

/// The [`while_kind`] bits of the effects `ops` make (CR 611.2b).
pub fn while_source(ops: &[d02_ir_program_filters::Op]) -> u8 {
    ops.iter()
        .filter(|op| op.is(Opcode::AddEffect))
        .filter_map(|op| Instr::decode(*op).ok())
        .fold(0, |m, i| match i.args[2] {
            Arg::Imm(k) => m | while_kind::of((k & 0xFF) as u8),
            _ => m,
        })
}

/// A chosen-source `SHIELD` form carries, from this bit up, the properties of
/// the source the shield rechecks as damage would be dealt (CR 615.9,
/// 609.7b): the bits below; none set means no property. A source with any one
/// of them passes. The row keeps them in its source filter at the same bit.
pub const SHIELD_PROPS_SHIFT: u32 = 8;
/// Property bits 0 to 4: the colours, in WUBRG order (CR 105.2).
pub const SHIELD_PROP_COLOURS: u8 = 0x1F;
/// Property: an artifact.
pub const SHIELD_PROP_ARTIFACT: u8 = 0x20;
/// Property: a land.
pub const SHIELD_PROP_LAND: u8 = 0x40;
/// Form only: the colour the creating permanent chose as it entered, which
/// `SHIELD` turns into its colour bit (CR 607.2); never in a row.
pub const SHIELD_PROP_CHOSEN: u8 = 0x80;
