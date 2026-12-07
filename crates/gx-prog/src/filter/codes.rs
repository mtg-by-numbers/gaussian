//! `gx-prog::filter::codes`: the `GET` `prop` codes and the `FOR_EACH_SEAT`
//! `filter` codes, kept out of `filter.rs` so the record has room.

/// `GET`'s `prop` codes (02 "Op catalogue"): the residual atom kinds, then
/// an object's controller and owner as a seat.
pub mod prop {
    pub use crate::filter::atom::{MANA_VALUE, POWER, TOUGHNESS};
    /// Its controller after layer 2 (CR 108.4, 613.1b).
    pub const CONTROLLER: u8 = 4;
    /// Its owner (CR 108.3).
    pub const OWNER: u8 = 5;
    /// A seat's life total (CR 119.1); the operand is a seat.
    pub const LIFE: u8 = 6;
    /// Total times a spell (or permanent it became) was kicked (CR 702.33d, 702.33e).
    pub const KICKS: u8 = 7;
    /// 1 if kicked with its first kicker cost, else 0 (CR 702.33f).
    pub const KICK_0: u8 = 8;
    /// 1 if kicked with its second kicker cost, else 0 (CR 702.33f).
    pub const KICK_1: u8 = 9;
    /// The object this permanent is attached to now (CR 301.5, 303.4): live
    /// only, with no last-known fallback when unattached or departed.
    pub const ATTACHED: u8 = 10;
    /// 1 if the object's spell had its gift promised, else 0 (CR 702.174b).
    pub const GIFT_PROMISED: u8 = 11;
    /// The gifted seat (the facts word's `ref_seat` less 1), `SEAT_NONE` when
    /// none (CR 702.174a).
    pub const GIFTED: u8 = 12;
    /// The mana symbols of the colours in the mask the operand's high byte
    /// holds, among the object's mana cost (CR 700.5, devotion).
    pub const PIPS: u8 = 13;
    /// The seat or planeswalker the object attacks now, nothing for a battle
    /// or a non-attacker (CR 120.3, 506.3, 508.1b, 608.2b).
    pub const ATTACKED: u8 = 14;
    /// 1 if the seat the operand names holds the monarch designation, else 0
    /// (CR 726.2, 726.3): no monarch at all reads 0 for every seat.
    pub const MONARCH: u8 = 15;
    /// 1 if the seat the operand names declared an attacker this turn, else
    /// 0 (CR 508.1, 508.4: "if you attacked this turn"; a creature put onto
    /// the battlefield attacking does not count). Read from the combat
    /// header's `attacked_seats`, cleared as each turn begins.
    pub const ATTACKED_THIS_TURN: u8 = 16;
    /// 1 if the object's spell was cast for its alternative cost (the
    /// `facts` word's `ALT` is not 0), else 0 (CR 118.9, 702.74a); a departed
    /// object reads its held word.
    pub const ALT_PAID: u8 = 17;
    /// How many of the five colours the object is (CR 105.2, 202.2): 0 for
    /// a colourless object (CR 105.2c); a departed object reads its held
    /// characteristics (CR 608.2h).
    pub const COLOR_COUNT: u8 = 18;
    /// The defending player of the attacking object (CR 506.2, 508.1b): the
    /// seat it attacks, the controller of the planeswalker it attacks or the
    /// protector of the battle it attacks; nothing for a non-attacker.
    pub const DEFENDING: u8 = 19;
    /// 1 if the object has the renowned designation (the `facts` word's
    /// `RENOWNED` is not 0), else 0 (CR 702.112b); a departed object reads
    /// its held word.
    pub const RENOWNED: u8 = 20;
}

/// `FOR_EACH_SEAT`'s `filter` codes: which seats the loop visits, in turn
/// order from the active seat (CR 101.4).
pub mod seats {
    /// Every seat still in the game (CR 102.1).
    pub const ALL: u16 = 0;
    /// Every opponent of the ability's controller (CR 102.2, 102.3).
    pub const OPPONENTS: u16 = 1;
}
