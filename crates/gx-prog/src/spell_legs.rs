//! `gx-prog::spell_legs`: the leg kinds numbered past
//! [`crate::spell::leg`]'s, kept here because that file is at its line cap.
//! The recording sacrifice legs ([`SACRIFICE_POWER`] and its siblings) record
//! the sacrificed object's power, toughness or mana value as the ability's X
//! (CR 400.7j); a leg that may take the source lets it pay for itself unless
//! its filter excludes it (CR 109.2). The self-move legs
//! ([`MOVE_SELF`], [`MOVE_SELF_EXILE`]) take the ability's own source away as
//! the cost is paid (CR 118.3, 602.2b), so its effect reads the source's
//! last-known information (CR 608.2h).

/// [`crate::spell::leg::SACRIFICE_OTHER_POWER`] that may take the source (CR 400.7j).
pub const SACRIFICE_POWER: u8 = 24;
/// [`SACRIFICE_POWER`] recording toughness instead (CR 400.7j, 208.1).
pub const SACRIFICE_TOUGHNESS: u8 = 25;
/// [`crate::spell::leg::SACRIFICE_OTHER_POWER`] recording toughness instead.
pub const SACRIFICE_OTHER_TOUGHNESS: u8 = 26;
/// [`SACRIFICE_POWER`] recording mana value instead (CR 202.3).
pub const SACRIFICE_MANA_VALUE: u8 = 27;
/// [`crate::spell::leg::MOVE`] of the ability's own source: it returns to its
/// owner's hand as the cost is paid (CR 118.3, 602.2b, 400.3). One object and
/// no filter, so no `Choose` decision; the source is gone before the ability
/// resolves, which reads its last-known information (CR 608.2h).
pub const MOVE_SELF: u8 = 28;
/// [`MOVE_SELF`], to exile (CR 118.3, 406.2).
pub const MOVE_SELF_EXILE: u8 = 29;
/// `{Q}` (CR 107.6): untap the ability's own source as the cost is paid. Unpayable
/// while the source is untapped (CR 602.2b, 118.3), and a summoning-sick creature
/// without haste cannot pay it (CR 302.6). No decision is posed.
pub const UNTAP_SELF: u8 = 31;
/// Exile `n` cards from the activator's own graveyard as a cost (CR 118.3,
/// 602.2b, 406.2): one `Choose` decision per card, each a card of that
/// graveyard that passes the filter, whoever controls nothing (a card in a
/// graveyard has no controller); the ability's own source is no candidate when
/// the cost also takes it away.
pub const EXILE_FROM_GRAVEYARD: u8 = 30;
