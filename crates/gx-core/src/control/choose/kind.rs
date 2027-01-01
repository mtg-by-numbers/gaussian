//! `gx-core::control::choose::kind`: the choice kinds, the low nibble of a
//! `Choose` frame's `ckind` byte.
//!
//! Kinds 0 to 15 are the low nibble; a wider one ([`PILE`]) also fills the `kindx`
//! byte (owner decision 12-15). One constant per family ([`FLOW`], [`LIBRARY`], [`MODAL`], [`DAMAGE`],
//! [`PAY`], [`OBJECT`], [`NAME`], [`TYPE`], [`COLOUR`], [`WORD`], [`SET`],
//! [`PLAYER`]) and the ones the parent file handles itself ([`HAND`],
//! [`PERMANENT`], [`YES_NO`]). A new kind adds its constant here, moves
//! [`LAST`], gets a row in the `family!` table in `choose.rs`, and its own
//! file under `choose/`.

/// Cards in the chooser's hand (CR 514.1, 701.9).
pub const HAND: u8 = 0;

/// A `ckind` bit above the low nibble: an `OBJECT` choice whose candidates are
/// the chooser's own hand (CR 608.2d, 400.3). `CHOOSE_HAND` sets it; routing,
/// size, delivery and redaction stay the `OBJECT` kind's.
pub const HAND_ZONE: u8 = 0x40;

/// A `ckind` bit above the low nibble: an `OBJECT` choice whose candidates are
/// the chooser's own graveyard (CR 608.2d, 400.3). `CHOOSE_HAND` with the
/// graveyard bit of its count word sets it; like [`HAND_ZONE`] it keeps the
/// `OBJECT` kind's routing, size and delivery. (The same bit is `UNLESS` on a
/// `PAY` ask, a kind this one never shares a frame with.)
pub const GRAVE_ZONE: u8 = 0x10;

/// Both zone bits of an `OBJECT` choice: its candidates are the cards of a
/// graveyard or of exile that a set register holds, as the choice is posed
/// ("a creature card from among the cards milled this way", CR 608.2c, 608.2d;
/// "a card exiled with this", CR 607.2a).
/// `CHOOSE_HAND` with the set bit of its count word sets it; the graveyard
/// bit alone is the zone's own cards.
pub const SET_ZONE: u8 = HAND_ZONE | GRAVE_ZONE;

/// An `object::begin` zone word (never a frame's bit): the candidates are the
/// permanents, the spells on the stack and the objects of the command zone, a
/// source of damage (CR 120.7, 609.7a). `CHOOSE_OBJS` with the source count
/// word poses it (`choose/mixed.rs`).
pub const SOURCE_ZONES: u8 = 0x08;

/// Permanents the chooser controls (CR 701.21).
pub const PERMANENT: u8 = 1;
/// Yes or no (an optional action, "you may").
pub const YES_NO: u8 = 2;
/// A choice the flow family poses inside a resolution ("you may",
/// `CHOOSE_MAY`, CR 608.2d): `exec::choice` routes the op's
/// `ExecError::Choose` on it, and the frame's handlers are in
/// `choose/flow.rs`.
pub const FLOW: u8 = 3;
/// A choice the library family poses (cards found by a search, a scry
/// or surveil split; CR 701.23, 701.22): routed by `exec::choice`,
/// handled in `choose/library.rs`.
pub const LIBRARY: u8 = 4;
/// A choice the modal family poses (a mode, CR 700.2a): routed by
/// `exec::choice`, handled in `choose/modal.rs`.
pub const MODAL: u8 = 5;
/// An amount of combat damage for one recipient (CR 510.1c, 702.19b):
/// handled in `choose/damage.rs`, over `combat::assign`.
pub const DAMAGE: u8 = 6;
/// A choice the pay family poses while an instruction makes a payment
/// (CR 118.1, 608.2c): routed by `exec::choice`, handled in
/// `choose/pay.rs`.
pub const PAY: u8 = 7;
/// Objects `CHOOSE_OBJ` poses (CR 701.21, 101.4): each chooser picks
/// one permanent it controls among the candidates the filter marked;
/// with [`APNAP`](super::APNAP) every live seat chooses in turn.
/// Handled in `choose/object.rs`.
pub const OBJECT: u8 = 8;
/// A card name `CHOOSE_VALUE` poses (CR 201.4 bounded approximation,
/// CR 101.3): one `CHOOSE | idx` per entry of `Program::choosable_names()`,
/// delivered as the name id into a `Resolve` register. Handled in
/// `choose/name.rs`.
pub const NAME: u8 = 9;
/// A creature type as an entering permanent's controller chooses it
/// (CR 614.1c, 614.12, 205.3m): one `CHOOSE | id` per creature-type
/// subtype id of the program, ascending. Posed by the `Replace` frame's
/// entry stage; handled in `choose/chosen.rs`.
pub const TYPE: u8 = 10;
/// A colour as an entering permanent's controller chooses it (CR 614.1c,
/// 614.12, 105.1): `CHOOSE | 0..4` for W U B R G. Handled in
/// `choose/chosen.rs`.
pub const COLOUR: u8 = 11;
/// A word as an entering permanent's controller chooses it (CR 614.1c,
/// 614.12b, 607.2f): `CHOOSE | 0..1`, the index of the word in its face's
/// choice. Handled in `choose/chosen.rs`.
pub const WORD: u8 = 14;
/// One card among the members of set register `reg` of the destination
/// `Resolve` frame (CR 608.2g): `CAST` with `cast_flag::ONE` poses it when
/// the register holds two or more castable candidates, and the pick replaces
/// that register. Handled in `choose/set.rs`.
pub const SET: u8 = 12;
/// One of `n` options a resolving instruction offers (CR 608.2d, 700.2):
/// `CHOOSE_VALUE dst, #(OPTION_BASE + n), seat` poses `CHOOSE | 0..n`, option
/// `i` being the `i`-th instruction list of the card's text, and delivers the
/// index into register `dst`. The count is the decision's `count`. Handled in
/// `choose/option.rs`.
pub const OPTION: u8 = 13;
/// The player a departed chooser's choice passes to (CR 800.4g): the
/// resolving spell's controller picks a live seat for a single-chooser
/// `Choose` frame whose chooser left the game, and that seat makes the
/// original choice. `CHOOSE | seat` per candidate, one pick, no `DONE`.
/// Handled in `choose/player.rs`; posed by [`super::run`], never by an op.
/// The last of the sixteen the low nibble of `ckind` holds ([`WORD`] is 14).
pub const PLAYER: u8 = 15;
/// Any number of the objects of set register `reg` of the destination `Resolve`
/// frame, in whatever zone they are, as one pile (CR 700.3): "separate those
/// permanents into two piles". The first kind past the nibble (every bit of
/// `ckind` is used), so the frame keeps it in its `kindx` byte and its `ckind`
/// nibble holds [`host`], the kind it is routed as. Handled in `choose/set.rs`;
/// the pick is the pile (a set, never an object, CR 700.3b) and replaces the
/// register, the objects stay where they are (CR 700.3c).
pub const PILE: u8 = 16;

/// The question whether the first card drawn in a turn is revealed as it is drawn, for its miracle (CR 702.94a)
/// or for the rule of a permanent (CR 121.2): past the
/// nibble as [`PILE`] is, and routed as a [`FLOW`] question. Pushed by `act` right after the draw,
/// never by an op; the answer goes to no other frame. Handled in `choose/miracle.rs`.
pub const MIRACLE: u8 = 17;

/// The last kind: [`push`](super::push) refuses any past it.
pub const LAST: u8 = MIRACLE;

/// The kind a frame of kind `k` is routed as: `k` itself (flag bits and all)
/// below 16, the family a wide kind borrows its candidates and delivery from
/// ([`PILE`] is a [`SET`], [`MIRACLE`] a [`FLOW`]).
pub const fn host(k: u8) -> u8 {
    match k {
        PILE => SET,
        MIRACLE => FLOW,
        _ => k,
    }
}
