//! `gx-state::event::emit::act_kind`: action ids carried in `EventKind::Act`'s
//! `cause` byte (03 catalogue).

/// A player manifested dread (CR 701.62b).
pub const MANIFEST_DREAD: u8 = 1;
/// The Ring tempted a player (CR 701.54d).
pub const RING_TEMPTS: u8 = 2;
/// Every blocker is declared (CR 509.1, 509.3e, 509.3g): one `Act` per
/// live attacking row, `a` the attacker's `ObjRef`, `c` the number of
/// creatures blocking it, `seat` the active seat, and `flags` bit 0 set
/// when the row is marked blocked (CR 509.1h), so 508.3f's "isn't
/// blocked" reads `c` 0 with that bit clear.
pub const BLOCKERS_DECLARED: u8 = 3;
/// A permanent becomes the target of a spell or ability (CR 115.1,
/// 603.2): one `Act` per targeted object once the targeting spell or
/// ability is put on the stack, `a` the object, `b` the stack object, `seat`
/// its controller.
pub const BECOMES_TARGET: u8 = 4;
/// A player commits a crime (CR 700.13): one `Act` per spell or ability put
/// on the stack that targets an opponent, an opponent's permanent, spell or
/// ability, or a card in an opponent's graveyard, however many targets
/// qualify. `seat` the criminal, the controller of the spell or ability; `b`
/// the stack object. Observed only, never emitted.
pub const CRIME: u8 = 5;
/// A permanent completed a connive of count at least 1 (CR 701.50e, 701.50f):
/// `a` the permanent (its last incarnation when departed, CR 701.50b) and
/// `seat` its controller.
pub const CONNIVED: u8 = 6;
/// A player exerted a permanent (CR 701.43a, 701.43b): `a` the permanent and
/// `seat` the exerting player.
pub const EXERTED: u8 = 7;
/// A creature fought (CR 701.14a): one `Act` for each creature of a fight that
/// both dealt damage to the other (CR 701.14b), `a` the creature and `seat` its
/// controller; a creature that fights itself is one (CR 701.14c).
pub const FOUGHT: u8 = 8;
/// A Vehicle became crewed (CR 702.122e): a crew ability of it resolved. `a` the
/// Vehicle and `seat` its controller.
pub const CREWED: u8 = 9;
/// A player's mana spent to cast spells this turn rose (CR 700.14): one `Act`
/// per paid cast, `seat` the spender, `b` the total before and `c` the total
/// after. Observed only, never emitted.
pub const EXPEND: u8 = 10;
/// A player faced a dilemma (CR 700.17): they chose one or more modes for a
/// spell or ability. `seat` the chooser. Observed only, never emitted.
pub const DILEMMA: u8 = 11;
/// A Room became fully unlocked (CR 709.5i): `a` the Room and `seat` its
/// controller. Observed only, never emitted: `gx-core::trigger::door` hears it
/// for the rows of other permanents.
pub const FULLY_UNLOCKED: u8 = 12;
/// A player scried (CR 701.22d): one `Act` once the scry is done, also when
/// the library held no card to look at; a scry of 0 is none (CR 701.22b).
/// `seat` the player. Appended.
pub const SCRIED: u8 = 13;
/// A player surveiled (CR 701.25d): as [`SCRIED`]; a surveil of 0 is none
/// (CR 701.25c). `seat` the player. Appended.
pub const SURVEILED: u8 = 14;
/// A permanent explored (CR 701.44b): one `Act` once the explore is done, also
/// when the library held no card to reveal. `a` the permanent (its last
/// incarnation when departed, CR 701.44c) and `seat` its controller. Appended.
pub const EXPLORED: u8 = 15;
/// A player amassed (CR 701.47b): one `Act` once the amass is done, also when
/// no Army could be chosen. `seat` the player. Appended.
pub const AMASSED: u8 = 16;

/// Every action id, with its name: the registry `tests/act_kind_ids.rs` checks (no id
/// twice, every id listed).
pub const ALL: &[(u8, &str)] = &[
    (MANIFEST_DREAD, "MANIFEST_DREAD"),
    (RING_TEMPTS, "RING_TEMPTS"),
    (BLOCKERS_DECLARED, "BLOCKERS_DECLARED"),
    (BECOMES_TARGET, "BECOMES_TARGET"),
    (CRIME, "CRIME"),
    (CONNIVED, "CONNIVED"),
    (EXERTED, "EXERTED"),
    (FOUGHT, "FOUGHT"),
    (CREWED, "CREWED"),
    (EXPEND, "EXPEND"),
    (DILEMMA, "DILEMMA"),
    (FULLY_UNLOCKED, "FULLY_UNLOCKED"),
    (SCRIED, "SCRIED"),
    (SURVEILED, "SURVEILED"),
    (EXPLORED, "EXPLORED"),
    (AMASSED, "AMASSED"),
];
