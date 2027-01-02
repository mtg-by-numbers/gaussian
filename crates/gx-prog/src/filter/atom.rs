//! `gx-prog::filter::atom`: the residual atom kinds a [`Filter`](super::Filter)
//! tests after its clause, and what each reads of the candidate or the
//! [`FilterCx`](super::FilterCx) (02 "Filter form"). Kept in its own file so
//! the record and test code in `filter.rs` has room (under 750 lines).

use crate::op::spec::chars_field::{self as cf, FieldMask};
use crate::op::spec::facet::{self as f, FacetSet};
use crate::touch::Touch;

use super::{needs as n, parts as p};

/// Power (CR 208.1).
pub const POWER: u8 = 1;
/// Toughness (CR 208.1).
pub const TOUGHNESS: u8 = 2;
/// Mana value (CR 202.3).
pub const MANA_VALUE: u8 = 3;
/// Has subtype `value` (CR 205.3): `EQ` has it, `NE` lacks it. The
/// value is a program subtype id, never 0 ([`Candidate::subtypes`]).
pub const SUBTYPE: u8 = 4;
/// Is the source of the ability (`value` 1): `NE` is "another" (CR
/// 115.1 family, 109.2), read against [`FilterCx::source`](super::FilterCx::source).
pub const SOURCE: u8 = 5;
/// Has at least one card type in the 16-bit bitmask `value` (CR 205.2a,
/// 110.4a): `EQ` has at least one (`(types & mask) != 0`), `NE` has none.
pub const TYPE_ANY: u8 = 6;
/// Is the object the source is attached to now (`value` 1): `EQ` is
/// "enchanted/equipped" (CR 301.5, 303.4), `NE` is "other than the
/// attached object", read against [`FilterCx::attached`](super::FilterCx::attached).
pub const ATTACHED: u8 = 7;
/// Selects the resolving batch trigger's event group (`targets` pool run,
/// CR 603.2c, 608.2c) rather than scanning slots (`FOR_EACH_OBJ`, `COUNT`).
pub const EVENT_GROUP: u8 = 8;
/// The object is a commander (CR 903.3): `EQ` is, `NE` is not; a token or
/// copy never is (CR 903.3a, 707.2). Reads [`Candidate::commander`], which
/// the tester fills from the slot's commander marker and status.
pub const COMMANDER: u8 = 9;
/// Is the new object the source became in its public destination zone
/// (`value` 1), compared by full object reference (incarnation included,
/// CR 400.7, 400.7e, 603.6, 704.5d): `NE` is "another card" where
/// [`SOURCE`] is the source object itself. Read against
/// [`FilterCx::source_card`](super::FilterCx::source_card).
pub const SOURCE_CARD: u8 = 10;
/// Has the creature type the source chose as it entered (CR 607.2,
/// 614.1c, 205.3m): `EQ` has it, `NE` lacks it. Read against
/// [`FilterCx::chosen_type`](super::FilterCx::chosen_type); a source with
/// no choice matches nothing (`EQ` false, `NE` true).
pub const CHOSEN_TYPE: u8 = 11;
/// Is the colour the source chose as it entered (CR 607.2, 614.1c,
/// 105.1): `EQ` is, `NE` is not. Read against
/// [`FilterCx::chosen_colour`](super::FilterCx::chosen_colour); a source
/// with no choice matches nothing (`EQ` false, `NE` true).
pub const CHOSEN_COLOUR: u8 = 12;
/// `value` packs the counter kind in the low byte and the threshold in the
/// high byte (CR 122.1); compares [`Candidate::counters`](super::Candidate::counters)
/// with the threshold. The kind is a counter-pool id, or [`ANY_COUNTER`]
/// for "a counter of any kind".
pub const COUNTERS: u8 = 13;
/// The kind byte of a [`COUNTERS`] atom that counts every kind of counter on
/// the object (CR 122.1: loyalty and defense counters are counters too).
pub const ANY_COUNTER: u8 = 0xff;
/// The largest threshold a [`COUNTERS`] atom packs (the high byte, kept
/// non-negative so the packed `i16` stays positive).
pub const MAX_COUNTER_THRESHOLD: i16 = 127;
/// The candidate's controller is a seat in the source's per-turn mark mask:
/// the ability's source dealt that player combat damage this turn (CR
/// 510.2). Unused until M1S-7.
pub const DEALT_TO_CONTROLLER: u8 = 14;
/// It is attacking `value`'s seat (CR 508.1b): [`defender::YOU`], another
/// seat [`defender::OTHER`], not attacking [`defender::NONE`]. Read against
/// [`Candidate::defender`].
pub const ATTACKING_SEAT: u8 = 15;
/// Its controller is the player who protects the ability's source (CR 310.9e):
/// `EQ` is, `NE` is not. Read against [`FilterCx::protector`](super::FilterCx::protector),
/// the battle's stored protector (CR 310.9); a source with no protector
/// matches nothing (`EQ` false, `NE` true).
pub const PROTECTOR: u8 = 16;
/// Has any subtype in the run `value` names (`start | len << 8` into
/// `Filter.subs`, CR 205.3): `EQ` has at least one, `NE` has none.
pub const SUBTYPE_IN: u8 = 17;
/// Is the earlier target `value` (`value` < 4, CR 115.3): `EQ` is, `NE` is
/// not ("another target"). Read against [`FilterCx::targets`](super::FilterCx::targets);
/// the low byte of `value` names the target, past [`WORD_PLACE`].
pub const TARGET_REF: u8 = 18;
/// The flag on a [`TARGET_REF`] atom's `value` whose earlier target is an earlier place of
/// the candidate's own word "target" ("two target creatures", CR 115.3), not "another
/// target": a copy may keep the second kind's target though illegal, never the first's
/// (#6522; CR 707.10c). The test reads `value as u8`, so the flag changes no result.
pub const WORD_PLACE: i16 = 0x100;
/// The candidate's declared defender (the seat it was declared against as an
/// attacker this combat, CR 508.7a, 506.4) is the ability's controller:
/// `EQ` is, `NE` is not. Read against [`Candidate::defender`]'s high nibble
/// ([`defender::declared`]): kept until the combat ends, so a reselect or a
/// removal from combat does not change it.
pub const ATTACKED_CONTROLLER_THIS_COMBAT: u8 = 19;
/// Its controller is the defending player of the ability's source (CR 506.2,
/// 506.3d): `EQ` is, `NE` is not. Read against
/// [`FilterCx::defending`](super::FilterCx::defending); a source that is not
/// attacking has none and matches nothing (`EQ` false, `NE` true). `value` is 1, or
/// [`OF_EVENT_OBJECT`] for the player the triggering event's attacker attacks (CR 508.5).
pub const DEFENDING_PLAYER: u8 = 20;
/// The `value` of a [`DEFENDING_PLAYER`] atom about the triggering event's object.
pub const OF_EVENT_OBJECT: i16 = 2;
/// The `value` of an [`ENCHANTED_PLAYER`] atom about the owner, not the controller (CR 108.3).
pub const OF_OWNER: i16 = 2;
/// Its controller is the player the triggering event names (CR 603.2,
/// 603.2: "that player controls"): `EQ` is, `NE` is not. Read against
/// [`FilterCx::event_player`](super::FilterCx::event_player); an ability with
/// no such player matches nothing (`EQ` false, `NE` true).
pub const EVENT_PLAYER: u8 = 21;
/// Has a printed ability of a kind in the mask `value` ([`printed`]): `EQ`
/// has at least one, `NE` has none (CR 702.29b, 702.77b: the ability exists in
/// every zone). Reads [`Candidate::printed`](super::Candidate::printed), which
/// the tester fills from `Program::printed_abilities`.
pub const PRINTED: u8 = 22;
/// Its controller is seat `(controller + value) % seats` when `value < seats`,
/// matching nothing when `value >= seats` (CR 115.1c: per-player targets):
/// `EQ` is, `NE` is not. Read against [`FilterCx::controller`](super::FilterCx::controller)
/// and [`FilterCx::seats`](super::FilterCx::seats).
pub const SEAT_OFFSET: u8 = 23;
/// The candidate is an unblocked attacking creature (CR 509.1h, 702.49c):
/// `EQ` is, `NE` is not. Read against [`Candidate::defender`](super::Candidate::defender)'s
/// [`defender::UNBLOCKED`](super::defender::UNBLOCKED) bit, which is set only
/// from the declare blockers step through end of combat.
pub const UNBLOCKED: u8 = 24;
/// The stored fact number `value` ([`fact`]) of the candidate is set (`EQ`) or not (`NE`):
/// what it was marked as and what it did, no part of its characteristics (CR 109.3).
/// Read by [`Candidate::fact`](super::Candidate::fact). A new fact is a number, never a kind.
pub const FACT: u8 = 25;
/// The candidate was dealt damage this turn (CR 120.3, 120.3d, 701.15a):
/// `EQ` was, `NE` was not. Read against [`Candidate::turn_history`](super::Candidate::turn_history)
/// bit [`turn_history::WAS_DEALT_DAMAGE`].
pub const WAS_DEALT_DAMAGE_THIS_TURN: u8 = 26;
/// The candidate was declared as an attacker this turn (CR 508.4, 508.6):
/// `EQ` did, `NE` did not. Read against [`Candidate::turn_history`](super::Candidate::turn_history)
/// bit [`turn_history::ATTACKED`].
pub const ATTACKED_THIS_TURN: u8 = 27;
/// The candidate dealt damage this turn (CR 120.2a, 120.3): `EQ` did, `NE`
/// did not. Read against [`Candidate::turn_history`](super::Candidate::turn_history)
/// bit [`turn_history::DEALT_DAMAGE`].
pub const DEALT_DAMAGE_THIS_TURN: u8 = 28;
/// The candidate is attached to the ability's source (`value` 1; CR 301.5,
/// 303.4, 608.2c): `EQ` is attached to it, `NE` is not. Read against
/// [`Candidate::attached_to`](super::Candidate::attached_to) and
/// [`FilterCx::source`](super::FilterCx::source).
pub const ATTACHED_TO_SOURCE: u8 = 29;
/// The candidate is attached to earlier target `value` (`value < MAX_TARGET_REFS`;
/// CR 301.5, 303.4, 115.3, 608.2c): `EQ` is attached to it, `NE` is not. Read
/// against [`Candidate::attached_to`](super::Candidate::attached_to) and
/// [`FilterCx::targets`](super::FilterCx::targets).
pub const ATTACHED_TO_TARGET: u8 = 30;
/// The candidate carries a state in `value`'s mask ([`worn`] bits; CR 700.9,
/// 301.5, 303.4): `EQ` holds when any bit of the mask is in
/// [`Candidate::worn`](super::Candidate::worn), `NE` when none is.
pub const WORN: u8 = 31;
/// The candidate has a keyword family in `value`'s mask ([`family`] bits;
/// CR 702.51a): `EQ` holds when any bit of the mask is in
/// [`Candidate::family`](super::Candidate::family), `NE` when none is. The bits
/// are facts of the face the candidate has (its copy value), read in every zone;
/// a family that is granted to an object ("the next spell you cast this turn has
/// convoke") must set its bit too when that grant is lowered.
pub const FAMILY: u8 = 32;
/// It is attacking the ability's controller or a planeswalker that controller
/// controls (CR 508.1b, 506.4c): `EQ` is, `NE` is not. Read against
/// [`Candidate::defender`]'s seat code, true for [`defender::YOU`] and
/// [`defender::YOUR_WALKER`]. With `value` [`defender::OTHER`]: another seat or
/// a planeswalker another seat controls ([`defender::OTHER_WALKER`]).
pub const ATTACKING_SEAT_OR_WALKER: u8 = 33;
/// The candidate has the same name as earlier target `value` (`value <
/// MAX_TARGET_REFS`; CR 201.2a, 115.3, 608.2c): `EQ` shares it, `NE` does not.
/// Reads [`Candidate::name`](super::Candidate::name) against
/// [`FilterCx::names`](super::FilterCx::names); a target that is not chosen,
/// not an object or nameless matches nothing (`EQ` false, `NE` true).
pub const SHARES_NAME: u8 = 34;
/// The candidate's owner is the player chosen as earlier target `value`
/// (`value < MAX_TARGET_REFS`; CR 108.3, 115.1, 115.3): `EQ` is, `NE` is not.
/// Reads the candidate's owner signature bits against
/// [`FilterCx::target_seats`](super::FilterCx::target_seats); a target that is
/// not chosen or not a player matches nothing (`EQ` false, `NE` true).
pub const OWNER_TARGET_PLAYER: u8 = 35;
/// The candidate is attached to some object (CR 301.5, 303.4, 702.151a):
/// `EQ` it is, `NE` it is not. Read against
/// [`Candidate::attached_to`](super::Candidate::attached_to).
pub const ATTACHED_ANY: u8 = 36;
/// The candidate is the meld partner of the ability's source card (CR 701.42b,
/// 201.2a): `EQ` it is, `NE` it is not. Reads
/// [`Candidate::name`](super::Candidate::name) against
/// [`FilterCx::meld_name`](super::FilterCx::meld_name), the name of the card
/// `Program::meld_pair` gives the source; a source with no pair matches nothing
/// (`EQ` false, `NE` true).
pub const MELD_PARTNER: u8 = 37;
/// The candidate is the object the triggering event names (CR 603.2, 608.2h):
/// `EQ` is, `NE` is "other than" it. Reads [`Candidate::obj`](super::Candidate::obj)
/// against [`FilterCx::event_object`](super::FilterCx::event_object); an ability
/// with no such object matches nothing (`EQ` false, `NE` true). `value` is 1, or
/// [`BECAME`] for the object that one became in the zone it moved to (CR 400.7e).
pub const EVENT_OBJECT: u8 = 38;
/// The `value` of an [`EVENT_OBJECT`] atom about what the event's object became.
pub const BECAME: i16 = 2;
/// The candidate is controlled by the player chosen as earlier target `value`
/// (`value < MAX_TARGET_REFS`; CR 109.4, 115.1, 115.3): `EQ` is, `NE` is not.
/// Reads the candidate's controller signature bits against
/// [`FilterCx::target_seats`](super::FilterCx::target_seats); a target that is
/// not chosen or not a player matches nothing (`EQ` false, `NE` true). The low byte
/// of `value` names the target, past [`OF_OBJECT`].
pub const CONTROLLER_TARGET_PLAYER: u8 = 39;
/// The flag on a [`CONTROLLER_TARGET_PLAYER`] atom's `value`: the seat is the target's
/// own, or the controller of a target that is an object, as it last existed once it
/// left (CR 109.4, 115.4, 608.2h). The engine fills
/// [`FilterCx::target_seats`](super::FilterCx::target_seats) for it; the test reads
/// `value as u8`.
pub const OF_OBJECT: i16 = 0x100;
/// The candidate has the same name as the ability's source (CR 201.2a, 201.5):
/// `EQ` shares it, `NE` does not. Reads
/// [`Candidate::name`](super::Candidate::name) against
/// [`FilterCx::source_name`](super::FilterCx::source_name); a nameless source
/// or candidate matches nothing (`EQ` false, `NE` true).
pub const SOURCE_NAME: u8 = 40;
/// A [`SOURCE_NAME`] `value`: not the source's own name but the card name chosen for it
/// (CR 201.4, 607.2d), read from [`FilterCx::chosen_name`](super::FilterCx::chosen_name). It then
/// needs what an atom of another chosen value does ([`NAME_CHOSEN_NEEDS`]).
pub const NAME_CHOSEN: i16 = 2;
/// The [`needs`](super::needs) of a [`SOURCE_NAME`] atom of a [`NAME_CHOSEN`].
pub const NAME_CHOSEN_NEEDS: u16 = n::CHOSEN;
/// An ability of the candidate was activated this turn (CR 700.10): `EQ` one
/// was, `NE` none was. Read against [`Candidate::turn_history`](super::Candidate::turn_history)
/// bit [`turn_history::ACTIVATED`].
pub const ACTIVATED_THIS_TURN: u8 = 41;

/// The candidate is an attacking creature that had to attack this combat
/// (CR 506.7): `EQ` is, `NE` is not. Read against
/// [`Candidate::defender`](super::Candidate::defender)'s
/// [`defender::HAD_TO`](super::defender::HAD_TO) bit, which the combatant row's
/// `HAD_TO` flag sets from the declaration until the combat ends.
pub const HAD_TO_ATTACK: u8 = 42;
/// Candidate is an attacking creature blocked by the source (CR 509.1h, 509.2, 608.2h).
/// Read against [`Candidate::blocked_by`](super::Candidate::blocked_by) [`blocked_by::SOURCE`].
pub const BLOCKED_BY_SOURCE: u8 = 43;
/// Candidate is an attacking creature blocked by earlier target `value` (CR 509.1h, 509.2, 115.3).
/// Read against [`Candidate::blocked_by`](super::Candidate::blocked_by) [`blocked_by::target`].
pub const BLOCKED_BY_TARGET: u8 = 44;
/// Candidate was dealt damage by the ability's source this turn (CR 120.3, 603.10a).
/// Read against [`Candidate::turn_history`](super::Candidate::turn_history)
/// bit [`turn_history::DAMAGED_BY_SOURCE`].
pub const WAS_DEALT_DAMAGE_BY_SOURCE: u8 = 45;
/// Candidate convoked the ability's source spell (CR 702.51c).
/// Read against [`Candidate::blocked_by`](super::Candidate::blocked_by) [`blocked_by::CONVOKED_SOURCE`].
pub const CONVOKED_SOURCE: u8 = 46;
/// Candidate dealt damage to a player this turn (CR 120.3a, 510.2): `value` is
/// [`player_damage::relation`] bits plus [`player_damage::COMBAT`] for combat damage only.
/// Read against [`Candidate::seat_history`](super::Candidate::seat_history); `EQ` did, `NE`
/// did not.
pub const DEALT_DAMAGE_TO_PLAYER: u8 = 47;
/// Current characteristics of the permanent the candidate is attached to
/// (`value` is a [`host`] bitmask; CR 301.5, 303.4, 613): `EQ` holds when every
/// bit in `value` is present on the host, `NE` is the complement. Read against
/// [`Candidate::host`](super::Candidate::host).
pub const HOST: u8 = 50;
/// Candidate dealt damage this turn to the object the triggering event names
/// (CR 120.3, 603.2, 603.10a). Read against
/// [`Candidate::turn_history`](super::Candidate::turn_history) bit
/// [`turn_history::DEALT_TO_EVENT`]; the object is [`FilterCx::event_object`](super::FilterCx::event_object).
pub const DEALT_DAMAGE_TO_EVENT_OBJECT: u8 = 51;
/// The object the ability's source is attached to now or, once it left, was last
/// attached to (CR 301.5, 303.4, 608.2h): `value` is [`host_ref::IS_HOST`](super::host_ref::IS_HOST)
/// (the candidate is it) or [`host_ref::SHARES_CREATURE_TYPE`](super::host_ref::SHARES_CREATURE_TYPE)
/// (CR 205.3m). Read against [`FilterCx::host`](super::FilterCx::host); with no host nothing holds.
pub const HOST_REF: u8 = 52;
/// The candidate is attached to the object the triggering event names (CR 301.5,
/// 303.4, 603.2, 509.3a): `EQ` it is, `NE` it is not. Reads
/// [`Candidate::attached_to`](super::Candidate::attached_to) against
/// [`FilterCx::event_object`](super::FilterCx::event_object); with no such object nothing is
/// attached to it (`EQ` false, `NE` true).
pub const ATTACHED_TO_EVENT_OBJECT: u8 = 53;
/// The candidate is the object earlier target `value` (`value < MAX_TARGET_REFS`)
/// is attached to, now or as it last was (CR 301.5, 303.4, 608.2h): `EQ` it is,
/// `NE` it is not. Reads [`Candidate::obj`](super::Candidate::obj) against
/// [`FilterCx::target_hosts`](super::FilterCx::target_hosts); a target that was
/// attached to nothing, or is no object, has no host (`EQ` false, `NE` true).
pub const TARGET_HOST: u8 = 54;
/// The candidate shares a colour with the colours among a set of permanents (CR 105.1, 105.2):
/// `value` is a [`colour_among`] set; `EQ` shares, `NE` does not. Reads the candidate's five
/// colour bits against [`FilterCx::common_colours`](super::FilterCx::common_colours).
pub const COMMON_COLOUR: u8 = 55;
/// Its controller is the player the ability's source is attached to (CR 303.4,
/// 701.3a, 109.5): `EQ` is, `NE` is not. Read against
/// [`FilterCx::attached`](super::FilterCx::attached) when it names a player (an
/// object host, or none, matches nothing: `EQ` false, `NE` true).
pub const ENCHANTED_PLAYER: u8 = 56;
/// The candidate bears the name whose id is `value` (CR 201.4, 201.2a): `EQ` it
/// does, `NE` it does not. Reads [`Candidate::name`](super::Candidate::name); the
/// id is read as a `u16`, the name id of a card of the program.
pub const NAME_IS: u8 = 57;
/// The [`NAME_IS`] `value` of an object that has no name (CR 201.2a), which no name has as its id.
pub const NO_NAME: i16 = 0;
/// The candidate is an attacking creature that became blocked, whether or not a creature still
/// blocks it (CR 509.1h): [`defender::BLOCKED`](super::defender::BLOCKED).
pub const BLOCKED: u8 = 58;
/// The candidate was put into the graveyard it is in this turn (CR 400.7,
/// 404.1, 500.4) from the zone `value` names ([`arrived`]; [`arrived::ANY`]:
/// from any other zone): `EQ` it was, `NE` it was not. Reads the code in
/// [`Candidate::blocked_by`](super::Candidate::blocked_by) bits 6-7
/// ([`blocked_by::ARRIVED_SHIFT`]): `Candidate` is full at 64 bytes.
pub const ARRIVED_THIS_TURN: u8 = 59;
/// The candidate is a creature blocking the ability's source (CR 509.1g, 509.1h, 608.2h):
/// the pair of [`BLOCKED_BY_SOURCE`] read from its other side, against the same
/// [`blocked_by::SOURCE`] bit. A creature attacks or blocks, never both, so a filter
/// that holds both atoms ("blocking or blocked by") reads each candidate from its side.
pub const BLOCKING_SOURCE: u8 = 60;
/// The candidate is a creature blocking earlier target `value` (CR 509.1g, 115.3), read
/// against the [`blocked_by::target`] bit [`BLOCKED_BY_TARGET`] reads.
pub const BLOCKING_TARGET: u8 = 61;
/// The candidate is a creature blocking the object the triggering event names (CR 509.1g,
/// 603.2), read against the [`blocked_by::SOURCE`] bit: no filter holds it beside an
/// atom about the source's own pairs (`gx-compile` refuses one).
pub const BLOCKING_EVENT_OBJECT: u8 = 62;
/// The candidate has a [`stack_fact`] of `value` (CR 113.7, 113.7a): `EQ` only.
/// It reads the high bits of [`Candidate::worn`](super::Candidate::worn), which no
/// object on the stack has otherwise. Filled for a target spec only.
pub const STACK_FACT: u8 = 63;
/// The candidate's power less its toughness, compared with `value` (CR 208.1).
pub const POWER_OVER_TOUGHNESS: u8 = 64;
/// The candidate is goaded (`EQ`) or not (`NE`), by any player (CR 701.15b, 701.15c):
/// [`defender::GOADED`](super::defender::GOADED).
pub const GOADED: u8 = 65;
/// The candidate and earlier target `value` (low byte), the two of one word, have a card type
/// in common (`EQ`) or none (`NE`), or a creature type with [`OF_CREATURE_TYPE`] (CR 205.2a,
/// 205.3m, 601.2c). Both are judged by it on resolution (CR 608.2b).
pub const ALIKE: u8 = 66;
/// Flag of an [`ALIKE`] atom's value: creature types, not card types.
pub const OF_CREATURE_TYPE: i16 = 0x100;

/// Candidate shares a colour with earlier target `value` (`value < MAX_TARGET_REFS`;
/// CR 105.2, 115.3): `EQ` only. Reads the candidate's five colour bits against
/// [`FilterCx::sigs`](super::FilterCx::sigs); a target that is gone, not an object or
/// colourless shares none.
pub const SHARES_COLOUR: u8 = 48;
/// Candidate shares a card type with earlier target `value` (CR 205.2a, 115.3):
/// `EQ` only; reads the candidate's type bits against [`FilterCx::sigs`](super::FilterCx::sigs).
pub const SHARES_TYPE: u8 = 49;
/// Flag of a [`SHARES_TYPE`] atom's value: permanent types alone ([`PERMANENT_TYPES`]).
pub const OF_PERMANENT_TYPE: i16 = 0x200;

/// A quality of a target that is a player (CR 115.1, 601.2c, 608.2b): `value` is a
/// [`seat_quality`], read by `gx-core::target::quality` alone. The rest of its filter is what one
/// player's objects are counted by; no object passes a filter with this atom.
pub const SEAT_QUALITY: u8 = 67;
/// Counters were put on the candidate this turn (CR 122.6): `value` is who put them and, with
/// [`counters_put::PLUS_ONE`], that they were +1/+1 counters. Read against
/// [`Candidate::seat_history`](super::Candidate::seat_history); `EQ` were, `NE` were not.
pub const COUNTERS_PUT: u8 = 68;
/// The candidate attacks the player the triggering event names (CR 508.1b, 603.2), and not a
/// planeswalker of that player: read against the [`blocked_by::SOURCE`] bit, as
/// [`BLOCKING_EVENT_OBJECT`] is, and never beside an atom about a pair of the source.
pub const ATTACKING_EVENT_PLAYER: u8 = 69;
/// The candidate is controlled by the player the ability's source chose as it entered (CR 607.2d,
/// 109.4): [`FilterCx::chosen_player`](super::FilterCx::chosen_player); with none chosen it
/// matches nothing.
pub const CHOSEN_PLAYER: u8 = 70;
/// The candidate's spell, or the permanent it became, was cast (CR 601.2a, 603.4): the facts
/// word names the zone it was cast from. A copy or an object put onto the battlefield was not
/// (CR 707.10, 400.7). Read against [`Candidate::was_cast`](super::Candidate::was_cast); the
/// engine writes the fact for every card only where [`rare::WAS_CAST`](crate::rare::WAS_CAST)
/// is set.
pub const WAS_CAST: u8 = 71;
/// The candidate is paired with another creature (CR 702.95b): `value` is a [`worn`] bit,
/// [`worn::PAIRED`] or [`worn::PAIRED_WITH_SOURCE`], read against
/// [`Candidate::worn`](super::Candidate::worn); `EQ` it is, `NE` it is not.
pub const PAIRED: u8 = 72;
/// The candidate was tapped to crew or saddle a permanent this turn, or a permanent was tapped so
/// for it (`value` is a [`crewed`] code; CR 702.122c, 702.171c): `EQ` it was, `NE` it was not.
/// Read against [`Candidate::turn_history`](super::Candidate::turn_history) bit
/// [`turn_history::CREWED`]; one filter holds one such code.
pub const CREWED: u8 = 73;
/// The candidate's base power, compared with `value` (CR 208.4b).
pub const BASE_POWER: u8 = 74;
/// The candidate's base toughness, compared with `value` (CR 208.4b).
pub const BASE_TOUGHNESS: u8 = 75;
/// The candidate's power less its base power, compared with `value` (CR 208.4b).
pub const POWER_OVER_BASE: u8 = 76;
/// The candidate is a card in exile that the ability's source exiled under link `value` (CR
/// 607.2a), read against [`Candidate::worn`](super::Candidate::worn) bit [`worn::EXILED_WITH`];
/// `EQ` it is, `NE` it is not. One filter names one link. Under [`CREATED_WITH_LINK`](crate::enter::CREATED_WITH_LINK)
/// the candidate is a token on the battlefield that the source created (CR 607.2c).
pub const EXILED_WITH: u8 = 77;
/// The candidate has the quality the filter's source chose as it entered (CR 607.2d): `value` is a
/// [`quality`]. With none chosen it matches nothing.
pub const CHOSEN_QUALITY: u8 = 78;
/// The candidate was declared as an attacker during the last finished turn of the player `value`
/// names, a [`last_turn`] (CR 508.1): `EQ` it was, `NE` it was not. Read against
/// [`Candidate::worn`](super::Candidate::worn) bit [`worn::ATTACKED_LAST_TURN`]; the compiler
/// gives a filter one such player at most.
pub const ATTACKED_LAST_TURN: u8 = 79;

/// The candidate has dealt damage since it became the object it is (CR 120.2a, 400.7): `EQ` it
/// has, `NE` it hasn't. `value` is the [`crate::enter::has_dealt`] bit asked for. Read against
/// [`Candidate::worn`](super::Candidate::worn) bit [`worn::HAS_DEALT`]; the compiler gives a filter
/// one such bit at most, and no [`ATTACKED_LAST_TURN`] beside it.
pub const HAS_DEALT: u8 = 80;
/// The candidate has a sticker of one of the kinds of `value`, a bit for each
/// [`crate::sticker::Kind`] (CR 123.4): `EQ` it has, `NE` it hasn't. Read against
/// [`Candidate::worn`](super::Candidate::worn) bit [`worn::STICKERED`]; the compiler gives a filter one such mask at
/// most, and none beside another atom of that bit.
pub const STICKERED: u8 = 82;

/// Something happened to the candidate this turn (CR 400.7): `EQ` it did, `NE` it didn't. `value` is the bits
/// of [`crate::spell::DONE_THIS_TURN`] asked for. Read against [`Candidate::worn`](super::Candidate::worn) bit
/// [`worn::DONE_THIS_TURN`], under the terms of [`HAS_DEALT`].
pub const DONE_THIS_TURN: u8 = 81;
/// The candidate attacks the player the filter's source chose (CR 508.1b, 607.2d), and not a
/// planeswalker of that player: read against the [`blocked_by::SOURCE`] bit, as
/// [`ATTACKING_EVENT_PLAYER`] is. With none chosen it matches nothing.
pub const ATTACKING_CHOSEN_PLAYER: u8 = 83;
/// What the candidate did in combat (`value` is a [`combat_history`] word; CR 508.1, 509.1g): `EQ` it did one of these
/// things, `NE` it did none. Read against [`Candidate::worn`](super::Candidate::worn) bit [`worn::COMBAT_HISTORY`],
/// under the terms of [`HAS_DEALT`].
pub const COMBAT_HISTORY: u8 = 84;
/// The candidate's controller controls a number of battlefield permanents matching a type or
/// subtype satisfying `cmp` against `value & 0x7F` (CR 109.4, 611.3a): bit 7 selects subtype
/// (`Filter.subs[value >> 8]`) vs card type bit (`1 << (value >> 8)`).
pub const CONTROLLER_HAS: u8 = 85;
/// The candidate is attached to the player the triggering event names (CR 303.4, 603.2):
/// `c.attached_to == 0x8000 | cx.event_player`.
pub const ATTACHED_TO_PLAYER: u8 = 86;
/// The candidate's power and toughness added up, compared with `value` (CR 208.1).
pub const POWER_PLUS_TOUGHNESS: u8 = 87;
/// The candidate has an attached permanent that passes the filter stored in the subtype run
/// `value` (CR 301.5, 303.4): `EQ` it has one, `NE` it has none. Read against
/// [`Candidate::worn`](super::Candidate::worn) bit [`worn::HAS_ATTACHED`]; the compiler gives a
/// filter one such atom at most.
pub const HAS_ATTACHED: u8 = 88;

/// Values of an [`ATTACKED_LAST_TURN`] atom.
pub mod last_turn {
    /// The last turn of the candidate's controller.
    pub const ITS_CONTROLLERS: i16 = 0;
    /// "Your last turn", of the filter's "you".
    pub const YOURS: i16 = 1;
}

/// Values of a [`CHOSEN_QUALITY`] atom.
pub mod quality {
    /// It has the chosen card type (CR 205.2a):
    /// [`FilterCx::chosen_card_type`](super::super::FilterCx::chosen_card_type).
    pub const CARD_TYPE: u8 = 0;
    /// Its mana value is odd or even as chosen (CR 202.3, zero is even):
    /// [`FilterCx::chosen_parity`](super::super::FilterCx::chosen_parity).
    pub const PARITY: u8 = 1;
    /// It is the chosen object (CR 400.7, 607.2d):
    /// [`FilterCx::chosen_object`](super::super::FilterCx::chosen_object).
    pub const OBJECT: u8 = 2;
}

/// The value of a [`CHOSEN_TYPE`] atom that asks for a land type (CR 205.3i): having every creature
/// type gives none. Any other value asks for a creature type.
pub const LAND_TYPE: i16 = 2;
/// The colour bits (white to green; CR 105.1) of the signature's colour field that
/// [`SHARES_COLOUR`] counts: colourless and multicoloured are not colours.
pub const SHARED_COLOURS: u32 = 0x1f;
/// The card type bits of the signature's type field that [`SHARES_TYPE`] counts.
pub const SHARED_TYPES: u32 = 0xffff;
/// Those of them that are permanent types (CR 110.4): an instant, a sorcery and kindred are none.
pub const PERMANENT_TYPES: u32 = {
    use crate::subtype_kinds::ty::{ARTIFACT, BATTLE, CREATURE, ENCHANTMENT, LAND, PLANESWALKER};
    (ARTIFACT | BATTLE | CREATURE | ENCHANTMENT | LAND | PLANESWALKER) as u32
};

/// What the engine knows about one atom kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    /// The atom kind number (1 up; 0 for [`Row::NONE`]).
    pub kind: u8,
    /// The constant's name, checked by `tests/id_registry.rs`.
    pub name: &'static str,
    /// What a tester must fill before it runs the filter: [`needs`](super::needs) bits.
    pub needs: u16,
    /// Which part of the context or of the candidate's facts it reads: [`parts`](super::parts) bits.
    pub parts: u32,
    /// Read-sets: `(chars_reads, self_reads, ctx_reads)`.
    pub reads: (FieldMask, FacetSet, FacetSet),
    /// What changes it while the object stays where it is and is what it is, beside `reads`: these name the
    /// word a mark of this turn is kept in, not the event that sets it (`Filter::touch`).
    pub turn: Touch,
}

impl Row {
    /// Row for a number that is no atom kind (`parts::UNKNOWN`, nothing else).
    pub const NONE: Self = Self {
        kind: 0,
        name: "",
        needs: 0,
        parts: p::UNKNOWN,
        reads: (0, 0, 0),
        turn: Touch::ALL,
    };
}

macro_rules! row {
    (
        $k:ident
        $(, needs: $n:expr)?
        $(, parts: $p:expr)?
        $(, chars: $ch:expr)?
        $(, own: $o:expr)?
        $(, ctx: $c:expr)?
        $(, turn: $t:expr)?
    ) => {
        Row {
            kind: $k,
            name: stringify!($k),
            needs: 0 $(| $n)?,
            parts: 0 $(| $p)?,
            reads: (0 $(| $ch)?, 0 $(| $o)?, 0 $(| $c)?),
            turn: Touch::NONE$(.and($t))?,
        }
    };
}

/// One row for each atom kind, in kind order: the single table `needs`, `parts`,
/// `Filter::with_reads`, `Atom::earlier`, and `tests/id_registry.rs` read.
pub const ROWS: &[Row] = &[
    row!(POWER, chars: cf::CHARS_PT),
    row!(TOUGHNESS, chars: cf::CHARS_PT),
    row!(MANA_VALUE, chars: cf::CHARS_COPY),
    // The face's cells are read through the copy value.
    row!(SUBTYPE, needs: n::SUBTYPES, chars: cf::CHARS_SUBTYPES | cf::CHARS_COPY),
    row!(SOURCE, parts: p::SOURCE, ctx: f::ZONE),
    row!(TYPE_ANY, chars: cf::CHARS_TYPES),
    row!(ATTACHED, needs: n::ATTACHED, parts: p::ATTACHED, ctx: f::ATTACH),
    row!(EVENT_GROUP, needs: n::EVENT_GROUP, parts: p::EVENT_GROUP, ctx: f::STACK),
    // CR 903.3, 903.3a: commander marker (`DESIGNATION`) and token/copy bits (`CHARS_BASE`).
    row!(COMMANDER, needs: n::COMMANDER, own: f::DESIGNATION | f::CHARS_BASE),
    // The new object the source became in its public destination zone.
    row!(SOURCE_CARD, needs: n::SOURCE_CARD, parts: p::SOURCE_CARD, ctx: f::ZONE),
    row!(CHOSEN_TYPE, needs: n::SUBTYPES | n::CHOSEN, parts: p::CHOSEN, chars: cf::CHARS_SUBTYPES | cf::CHARS_COPY),
    row!(CHOSEN_COLOUR, needs: n::CHOSEN, parts: p::CHOSEN, chars: cf::CHARS_COLORS),
    // CR 122.1: the slot's counter cells.
    row!(COUNTERS, needs: n::COUNTERS, parts: p::CELLS, own: f::COUNTERS),
    // CR 510.2: controller against the source's link-pool damage record.
    row!(DEALT_TO_CONTROLLER, needs: n::MARK, parts: p::DAMAGE, chars: cf::CHARS_CONTROLLER, ctx: f::LINK),
    // CR 508.1b: the seat the combat table's attacker row names.
    row!(ATTACKING_SEAT, needs: n::DEFENDER, parts: p::COMBAT, own: f::COMBAT),
    // CR 310.9e: controller and the protector designation on the source's slot.
    row!(PROTECTOR, needs: n::PROTECTOR, parts: p::PROTECTOR, chars: cf::CHARS_CONTROLLER, ctx: f::DESIGNATION),
    row!(SUBTYPE_IN, needs: n::SUBTYPES, chars: cf::CHARS_SUBTYPES | cf::CHARS_COPY),
    // CR 115.3: compares the candidate's reference with the context's.
    row!(TARGET_REF, needs: n::TARGETS, parts: p::TARGETS),
    // CR 508.7a: the declared defender is the facts word's field.
    row!(ATTACKED_CONTROLLER_THIS_COMBAT, needs: n::DEFENDER, parts: p::COMBAT, ctx: f::DESIGNATION),
    // CR 506.2: controller against the seat the source's combat-table row attacks.
    row!(DEFENDING_PLAYER, needs: n::DEFENDING, parts: p::DEFENDING, chars: cf::CHARS_CONTROLLER, ctx: f::COMBAT),
    // CR 603.2: controller against the subject seat the trigger's stack object holds.
    row!(EVENT_PLAYER, needs: n::EVENT_PLAYER, parts: p::EVENT_PLAYER, chars: cf::CHARS_CONTROLLER, ctx: f::STACK),
    // CR 113.10, 305.6: an ability the object has now may be granted, lost, or a land type's.
    row!(PRINTED, needs: n::PRINTED, parts: p::PRINTED, chars: cf::CHARS_COPY | cf::CHARS_ABILITIES | cf::CHARS_TYPES | cf::CHARS_SUBTYPES),
    // CR 115.1c: controller against a relative seat offset.
    row!(SEAT_OFFSET, parts: p::SEATS, chars: cf::CHARS_CONTROLLER),
    // CR 509.1h, 702.49c: unblocked status reads combat rows.
    row!(UNBLOCKED, needs: n::DEFENDER, parts: p::COMBAT, own: f::COMBAT),
    // CR 403.4, 701.37b, 702.112b, 701.60a, 702.171b, 702.33d: the facts word and the slot.
    row!(FACT, needs: n::DEFENDER, own: f::DESIGNATION),
    row!(WAS_DEALT_DAMAGE_THIS_TURN, needs: n::DEFENDER, own: f::DESIGNATION, turn: Touch::of(f::DAMAGE)),
    row!(ATTACKED_THIS_TURN, needs: n::DEFENDER, own: f::DESIGNATION),
    row!(DEALT_DAMAGE_THIS_TURN, needs: n::DEFENDER, own: f::DESIGNATION, turn: Touch::of(f::DAMAGE)),
    row!(ATTACHED_TO_SOURCE, needs: n::ATTACHED, parts: p::SOURCE, own: f::ATTACH, ctx: f::ZONE),
    row!(ATTACHED_TO_TARGET, needs: n::ATTACHED | n::TARGETS, parts: p::TARGETS, own: f::ATTACH),
    // CR 700.9: shares `needs::COUNTERS`; attachment chain, counter cells, and controllers.
    row!(WORN, needs: n::COUNTERS, parts: p::CELLS, chars: cf::CHARS_CONTROLLER | cf::CHARS_SUBTYPES, own: f::ATTACH | f::COUNTERS | f::CHARS_BASE | f::CONTROLLER),
    // CR 702.51a: shares `needs::PRINTED`; reads the face the copy value names.
    row!(FAMILY, needs: n::PRINTED, parts: p::PRINTED, chars: cf::CHARS_COPY),
    // CR 506.4c: the combat row's target and its planeswalker's controller.
    row!(ATTACKING_SEAT_OR_WALKER, needs: n::DEFENDER, parts: p::COMBAT, chars: cf::CHARS_CONTROLLER, own: f::COMBAT),
    // CR 201.2a: the candidate's name.
    row!(SHARES_NAME, needs: n::TARGETS, parts: p::TARGETS, chars: cf::CHARS_NAME),
    // Keeps legacy `CHARS_PT` read-set from the former default arm.
    row!(OWNER_TARGET_PLAYER, needs: n::TARGETS, parts: p::TARGETS, chars: cf::CHARS_PT),
    row!(ATTACHED_ANY, needs: n::ATTACHED, own: f::ATTACH),
    row!(MELD_PARTNER, parts: p::MELD_NAME, chars: cf::CHARS_NAME),
    // CR 603.2: the candidate's reference against the event group's object.
    row!(EVENT_OBJECT, needs: n::EVENT_PLAYER, parts: p::EVENT_OBJECT, ctx: f::STACK),
    // Keeps legacy `CHARS_PT` read-set from the former default arm.
    row!(CONTROLLER_TARGET_PLAYER, needs: n::TARGETS, parts: p::TARGETS, chars: cf::CHARS_PT),
    row!(SOURCE_NAME, parts: p::SOURCE_NAME, chars: cf::CHARS_NAME),
    row!(ACTIVATED_THIS_TURN, needs: n::DEFENDER, own: f::DESIGNATION, turn: Touch::of(f::ACT_LOG)),
    row!(HAD_TO_ATTACK, needs: n::DEFENDER, parts: p::COMBAT, own: f::COMBAT),
    // CR 509.1h, 509.2: combat rows and block pairs.
    row!(BLOCKED_BY_SOURCE, needs: n::DEFENDER, parts: p::COMBAT, own: f::COMBAT, ctx: f::COMBAT),
    // `parts` stays `COMBAT` without `TARGETS`: combat fill reads its target (`gx-core` `combat/mod.rs`).
    row!(BLOCKED_BY_TARGET, needs: n::DEFENDER | n::TARGETS, parts: p::COMBAT, own: f::COMBAT),
    // CR 120.3, 603.10a: bit 54 on the candidate plus per-turn `DAMAGE_PAIR` row.
    row!(WAS_DEALT_DAMAGE_BY_SOURCE, needs: n::MARK, parts: p::DAMAGE, own: f::DESIGNATION | f::LINK, ctx: f::LINK, turn: Touch::of(f::DAMAGE)),
    // CR 702.51c: the source's convoke link rows.
    row!(CONVOKED_SOURCE, needs: n::DEFENDER | n::MARK, parts: p::COMBAT, ctx: f::LINK, turn: Touch::of(f::TAPPED)),
    // CR 120.3a, 510.2: the candidate's own per-turn seat rows.
    row!(DEALT_DAMAGE_TO_PLAYER, needs: n::MARK, parts: p::DAMAGE, own: f::LINK, ctx: f::LINK, turn: Touch::of(f::DAMAGE)),
    // CR 105.2: the candidate's colours.
    row!(SHARES_COLOUR, needs: n::TARGETS, parts: p::TARGETS, chars: cf::CHARS_COLORS),
    // CR 205.2a: the candidate's card types.
    row!(SHARES_TYPE, needs: n::TARGETS, parts: p::TARGETS, chars: cf::CHARS_TYPES),
    // CR 301.5, 303.4, 613: shares `needs::COUNTERS`; attachment link and host state.
    row!(HOST, needs: n::COUNTERS, parts: p::CELLS, chars: cf::CHARS_TYPES | cf::CHARS_CONTROLLER, own: f::ATTACH | f::CHARS_BASE | f::CONTROLLER | f::COMBAT | f::PHASING | f::ZONE, ctx: f::CONTROLLER),
    // CR 120.3, 603.10a: bit 54 on the candidate plus per-turn `DAMAGE_PAIR` row.
    row!(DEALT_DAMAGE_TO_EVENT_OBJECT, needs: n::MARK | n::EVENT_PLAYER, parts: p::DAMAGE, own: f::DESIGNATION | f::LINK, ctx: f::LINK, turn: Touch::of(f::DAMAGE)),
    // CR 301.5, 303.4, 608.2h, 205.3m: attachment link and host creature types.
    row!(HOST_REF, needs: n::SUBTYPES | n::ATTACHED, parts: p::HOST_REF, chars: cf::CHARS_SUBTYPES | cf::CHARS_NAME, own: f::ATTACH | f::CHARS_BASE | f::PHASING | f::ZONE),
    row!(ATTACHED_TO_EVENT_OBJECT, needs: n::ATTACHED | n::EVENT_PLAYER, parts: p::EVENT_OBJECT, own: f::ATTACH),
    row!(TARGET_HOST, needs: n::TARGETS, parts: p::TARGETS, own: f::ATTACH),
    // CR 105.1, 105.2: the candidate's colours.
    row!(COMMON_COLOUR, parts: p::COMMON_COLOURS, chars: cf::CHARS_COLORS),
    row!(ENCHANTED_PLAYER, needs: n::ATTACHED, parts: p::ATTACHED, own: f::ATTACH),
    row!(NAME_IS, chars: cf::CHARS_NAME),
    // CR 509.1h: the combat row's blocked flag.
    row!(BLOCKED, needs: n::DEFENDER, parts: p::COMBAT, own: f::COMBAT),
    row!(ARRIVED_THIS_TURN, needs: n::DEFENDER, own: f::DESIGNATION),
    // CR 509.1g, 509.1h: combat rows and block pairs.
    row!(BLOCKING_SOURCE, needs: n::DEFENDER, parts: p::COMBAT, own: f::COMBAT, ctx: f::COMBAT),
    // `parts` stays `COMBAT` without `TARGETS`: combat fill reads its target (`gx-core` `combat/mod.rs`).
    row!(BLOCKING_TARGET, needs: n::DEFENDER | n::TARGETS, parts: p::COMBAT, own: f::COMBAT),
    // CR 603.2: combat rows and the event group the stack object holds.
    row!(BLOCKING_EVENT_OBJECT, needs: n::DEFENDER | n::EVENT_PLAYER, parts: p::COMBAT | p::EVENT_OBJECT, own: f::COMBAT, ctx: f::COMBAT | f::STACK),
    // CR 113.7, 113.7a: the characteristics of an ability's source.
    row!(STACK_FACT, needs: n::DEFENDER, parts: p::STACK_FACT, chars: cf::CHARS_TYPES | cf::CHARS_COLORS | cf::CHARS_SUBTYPES, own: f::STACK | f::ZONE),
    row!(POWER_OVER_TOUGHNESS, chars: cf::CHARS_PT),
    // CR 701.15b: worked out from the effect records and the statics that goad.
    row!(GOADED, needs: n::DEFENDER, parts: p::COMBAT, own: f::COMBAT),
    // CR 205.2a, 205.3m: the candidate's card types or creature types.
    row!(ALIKE, needs: n::TARGETS | n::SUBTYPES, parts: p::TARGETS, chars: cf::CHARS_TYPES | cf::CHARS_SUBTYPES),
    // CR 115.1: read of a seat, never of a candidate object.
    row!(SEAT_QUALITY, turn: Touch::ALL),
    // CR 122.6: the candidate's own per-turn mark of the seats that put counters on it.
    row!(COUNTERS_PUT, needs: n::MARK, parts: p::DAMAGE, own: f::LINK, turn: Touch::of(f::COUNTERS)),
    // CR 508.1b, 603.2: combat rows and the player the stack object's event names.
    row!(ATTACKING_EVENT_PLAYER, needs: n::DEFENDER | n::EVENT_PLAYER, parts: p::COMBAT | p::EVENT_PLAYER, own: f::COMBAT, ctx: f::STACK),
    row!(CHOSEN_PLAYER, needs: n::CHOSEN, parts: p::CHOSEN, chars: cf::CHARS_CONTROLLER),
    // CR 601.2a: the cast-from field of the facts word, filled beside the designations.
    row!(WAS_CAST, needs: n::DEFENDER, own: f::DESIGNATION),
    row!(PAIRED, needs: n::MARK, parts: p::DAMAGE, own: f::LINK),
    // CR 702.122c, 702.171c: the per-turn `CREWED` rows of the object that was tapped.
    row!(CREWED, needs: n::MARK, parts: p::DAMAGE, own: f::LINK, ctx: f::LINK),
    // CR 208.4b: what the copied face prints, or what an effect set it to.
    row!(BASE_POWER, needs: n::PRINTED, parts: p::PRINTED, chars: cf::CHARS_PT | cf::CHARS_COPY),
    row!(BASE_TOUGHNESS, needs: n::PRINTED, parts: p::PRINTED, chars: cf::CHARS_PT | cf::CHARS_COPY),
    row!(POWER_OVER_BASE, needs: n::PRINTED, parts: p::PRINTED, chars: cf::CHARS_PT | cf::CHARS_COPY),
    // CR 607.2a: the link rows of the ability's source.
    row!(EXILED_WITH, needs: n::MARK, parts: p::DAMAGE, own: f::LINK, ctx: f::LINK),
    // A source chose it: the card types, and the mana value through the copy value.
    row!(CHOSEN_QUALITY, needs: n::CHOSEN, parts: p::CHOSEN, chars: cf::CHARS_TYPES | cf::CHARS_COPY),
    // CR 508.1: the candidate's mark of the seats in whose last turn it attacked.
    row!(ATTACKED_LAST_TURN, needs: n::MARK, parts: p::DAMAGE, chars: cf::CHARS_CONTROLLER, own: f::LINK),
    // CR 120.2a: the candidate's mark of the damage it has dealt.
    row!(HAS_DEALT, needs: n::MARK, parts: p::DAMAGE, own: f::LINK),
    // CR 509.1g: the candidate's mark of what happened to it this turn.
    row!(DONE_THIS_TURN, needs: n::MARK, parts: p::DAMAGE, own: f::LINK),
    // CR 123.4: the sticker rows of the candidate.
    row!(STICKERED, needs: n::MARK, parts: p::DAMAGE, own: f::STICKERS),
    // CR 508.1b, 607.2d: combat rows and the player the source chose.
    row!(ATTACKING_CHOSEN_PLAYER, needs: n::DEFENDER | n::CHOSEN, parts: p::COMBAT | p::CHOSEN, own: f::COMBAT),
    // CR 508.1, 509.1g: the marks of who blocked whom, and the combat phase that is on.
    row!(COMBAT_HISTORY, needs: n::MARK, parts: p::DAMAGE | p::TARGETS, own: f::LINK | f::COMBAT, ctx: f::LINK),
    // CR 109.4, 611.3a: controller's permanent count (battlefield walk).
    row!(CONTROLLER_HAS, chars: cf::CHARS_CONTROLLER | cf::CHARS_TYPES | cf::CHARS_SUBTYPES, own: f::ZONE | f::CONTROLLER | f::PHASING),
    // CR 303.4, 603.2: attached to the player the event names.
    row!(ATTACHED_TO_PLAYER, needs: n::ATTACHED | n::EVENT_PLAYER, parts: p::EVENT_PLAYER, own: f::ATTACH),
    row!(POWER_PLUS_TOUGHNESS, chars: cf::CHARS_PT),
    // CR 301.5, 303.4: an attached permanent that passes the descriptor run.
    row!(HAS_ATTACHED, needs: n::COUNTERS, parts: p::CELLS, chars: cf::CHARS_CONTROLLER | cf::CHARS_TYPES | cf::CHARS_SUBTYPES | cf::CHARS_COLORS, own: f::ATTACH | f::COUNTERS | f::CHARS_BASE | f::CONTROLLER),
];

/// The row of `kind`, at place `kind - 1` (`tests/id_registry.rs` keeps the kinds without a
/// gap); [`Row::NONE`] (parts `UNKNOWN`, nothing else) for a number that is no kind.
pub const fn row(kind: u8) -> &'static Row {
    match ROWS.split_at_checked((kind as usize).wrapping_sub(1)) {
        Some((_, [r, ..])) if r.kind == kind => r,
        _ => &Row::NONE,
    }
}

/// The numbers of [`FACT`]. 0 to 15 are the bits of
/// [`Candidate::desig`](super::Candidate::desig), the `DESIG` field of the facts word in its
/// order (`gx_state::facts`), but for 14, [`HARNESSED`](fact::HARNESSED); from 16 on, those of
/// [`Candidate::turn_history`](super::Candidate::turn_history).
pub mod fact {
    /// Monstrous (CR 701.37b).
    pub const MONSTROUS: i16 = 0;
    /// Renowned (CR 702.112b).
    pub const RENOWNED: i16 = 1;
    /// Suspected (CR 701.60a).
    pub const SUSPECTED: i16 = 2;
    /// The left door of a Room is unlocked (CR 709.5c): the bit `facts::DOOR_0`.
    pub const LEFT_UNLOCKED: i16 = 8;
    /// The right door of a Room is unlocked (CR 709.5c): the bit `facts::DOOR_1`.
    pub const RIGHT_UNLOCKED: i16 = 9;
    /// Prepared (CR 723.3a).
    pub const PREPARED: i16 = 11;
    /// Saddled (CR 702.171b).
    pub const SADDLED: i16 = 13;
    /// Harnessed (CR 701.64b), from its own bit of the facts word: what `DESIG` has at this place is the
    /// engine's note of who held a phased-out permanent, which no filter asks for.
    pub const HARNESSED: i16 = 14;
    /// Made by the card's own embalm ability (CR 702.128a).
    pub const EMBALMED: i16 = 15;
    /// Entered the battlefield this turn (CR 400.7, 403.4).
    pub const ENTERED: i16 = 16;
    /// The only attacker, or the only blocker (CR 506.5): no bit of the facts word but the
    /// [`ALONE`](super::super::defender::ALONE) bit of the defender word.
    pub const ALONE: i16 = 22;
    /// The spell, or the permanent it became, was cast with an optional additional cost paid
    /// (CR 601.2b): no bit of the facts word but the option bits of the slot. Kicker and eight
    /// other options share them, so "was kicked" asks [`family::KICKER`](super::family::KICKER)
    /// too. A fact that is not stored takes a number from 21 to 23.
    pub const PAID_OPTION: i16 = 23;
    /// Some mana was spent to cast the spell the object was (CR 601.2h), of an object of a trigger's
    /// event group alone: read of the record of the payment, no bit of the facts word.
    pub const MANA_SPENT: i16 = 21;
}

/// Bits of [`Candidate::worn`](super::Candidate::worn) for an object on the stack.
pub mod stack_fact {
    /// The candidate holds the characteristics of the source of the ability it stands
    /// for (CR 113.7), under the ability's own controller, zone and status.
    pub const SOURCE: u8 = 1 << 7;
    /// The candidate is a target of the object the filter is about: a clause with this bit
    /// describes that target (CR 115.9b) and never holds for the object itself.
    pub const TARGET: u8 = 1 << 6;
    /// Some target of the object passes the clauses that carry [`TARGET`].
    pub const AIMS_AT_MATCH: u8 = 1 << 5;
    /// The filter's "you" is a target of the object (CR 115.9b, 109.5).
    pub const AIMS_AT_YOU: u8 = 1 << 4;
    /// A player who is not the filter's "you" is a target of the object.
    pub const AIMS_AT_OTHER: u8 = 1 << 3;
    /// The spell was cast for its warp cost (CR 702.185a), filled as it becomes cast. The bit is
    /// `worn::MODIFIED`'s, which no filter asks of a spell that becomes cast.
    pub const WARPED: u8 = 1 << 2;
    /// The object has one target (CR 115.9a). The bit is `worn::ENCHANTED`'s, which no
    /// object on the stack has.
    pub const SINGLE: u8 = 1 << 1;
    /// Every target of the object is one same object or player (CR 115.9c). The bit is
    /// `worn::EQUIPPED`'s, which no object on the stack has.
    pub const ONE_SAME: u8 = 1;
}

/// The sets of [`COMMON_COLOUR`] (`value`).
pub mod colour_among {
    /// The most common colour among all permanents, or one tied for it (CR 105.1).
    pub const MOST_COMMON: i16 = 1;
    /// A colour of a creature the controller controls (CR 109.4).
    pub const YOUR_CREATURES: i16 = 2;
}

/// Bits of [`Candidate::turn_history`](super::Candidate::turn_history), matching
/// `gx_state::facts::TURN_HISTORY` (facts word bits 53 to 56).
pub mod turn_history {
    /// Entered the battlefield this turn (CR 403.4; facts bit 53).
    pub const ENTERED: u8 = 1 << 0;
    /// Was dealt damage this turn (CR 120.3, 120.3d, 701.15a; facts bit 54).
    pub const WAS_DEALT_DAMAGE: u8 = 1 << 1;
    /// Was declared as an attacker this turn (CR 508.4, 508.6; facts bit 55).
    pub const ATTACKED: u8 = 1 << 2;
    /// Dealt damage this turn (CR 120.2a, 120.3; facts bit 56).
    pub const DEALT_DAMAGE: u8 = 1 << 3;
    /// An ability of it was activated this turn (CR 700.10; facts bit 57).
    pub const ACTIVATED: u8 = 1 << 4;
    /// Was dealt damage by the ability's source this turn (CR 120.3; core-answered from `DAMAGE_PAIR`).
    pub const DAMAGED_BY_SOURCE: u8 = 1 << 5;
    /// Dealt damage to the triggering event's object this turn (CR 120.3, 603.2).
    pub const DEALT_TO_EVENT: u8 = 1 << 6;
    /// The pair a [`CREWED`](super::CREWED) atom asks for was crewed or saddled so this turn.
    pub const CREWED: u8 = 1 << 7;
}

/// The `value` of a [`SEAT_QUALITY`] atom. Bits 0 to 3 are the quality, bit 4 the other player of
/// the first three, bit 5 when it is asked, bit 6 what of
/// the objects is counted, bits 8 to 15 the [`lead`](seat_quality::lead).
pub mod seat_quality {
    /// Is not the other player.
    pub const NOT: i16 = 0;
    /// Its life total compares by `cmp` with the other player's (CR 119.1).
    pub const LIFE: i16 = 1;
    /// The objects that pass the filter for it compare in number with the other player's.
    pub const COUNT: i16 = 2;
    /// It is the active player (CR 102.1).
    pub const ACTIVE: i16 = 3;
    /// It attacked this turn (CR 508.1).
    pub const ATTACKED: i16 = 4;
    /// It lost life this turn (CR 119.3).
    pub const LOST_LIFE: i16 = 5;
    /// The source dealt it damage this turn (CR 120.3a).
    pub const DAMAGED: i16 = 6;
    /// The source dealt it combat damage this turn (CR 510.2).
    pub const COMBAT_DAMAGED: i16 = 7;
    /// The source's owner (CR 108.3), for [`NOT`].
    pub const NOT_OWNER: i16 = 8;
    /// It has a poison counter (CR 122.1f).
    pub const POISONED: i16 = 9;
    /// It is the monarch (CR 726.1).
    pub const MONARCH: i16 = 10;
    /// At least [`lead`] objects pass the filter for it.
    pub const HAS: i16 = 11;
    /// The source was declared as an attacker attacking it this turn (CR 508.1b, 508.6).
    pub const ATTACKED_BY_SOURCE: i16 = 12;
    /// None of the other player's opponents has more life than it (CR 119.1, 102.3).
    pub const MOST_LIFE: i16 = 13;
    /// The [`lead`]th count, a mask of players, has the other player's bit; the count is one of the player's own
    /// last turn (`crate::spell::tally::span::OWN_LAST_TURN`), which the program's link names.
    pub const KEPT: i16 = 14;
    /// A possible defending player (CR 506.2, 508.1b): any opponent of the active player still in
    /// the game during the combat phase.
    pub const POSSIBLE_DEFENDER: i16 = 15;
    /// Mask of the quality.
    pub const WHAT: i16 = 15;
    /// The other player is the one the triggering event names (CR 603.2), else the controller.
    pub const EVENT: i16 = 16;
    /// Asked as the target is chosen only, not again on resolution (CR 601.2c, 608.2b).
    pub const ANNOUNCED: i16 = 32;
    /// Beside [`HAS`]: so many of the objects share a creature type (CR 205.3m).
    pub const ALIKE: i16 = 64;

    /// The bits of a number `n` added to the other player's in a comparison: "at least two more".
    pub const fn with_lead(n: i8) -> i16 {
        (n as i16) << 8
    }

    /// What [`with_lead`] put into `value`.
    pub const fn lead(value: i16) -> i32 {
        (value >> 8) as i32
    }
}

/// The `value` of a [`DEALT_DAMAGE_TO_PLAYER`] atom (CR 120.3a, 102.2).
pub mod player_damage {
    /// Damage to the ability's controller.
    pub const YOU: i16 = 0;
    /// Damage to an opponent of the ability's controller.
    pub const OPPONENT: i16 = 1;
    /// Mask of the relation bits.
    pub const RELATION: i16 = 3;
    /// Only combat damage counts (CR 510.2).
    pub const COMBAT: i16 = 4;
}

/// The `value` of a [`CREWED`] atom: which of the pair is tapped, and for what.
pub mod crewed {
    /// The candidate was tapped for the ability's source.
    pub const SOURCE: i16 = 0;
    /// The candidate was tapped for the object the triggering event names (CR 603.2): the atom
    /// then needs that object too ([`EVENT_NEEDS`]).
    pub const EVENT_OBJECT: i16 = 1;
    /// The ability's source was tapped for the candidate.
    pub const BY_SOURCE: i16 = 2;
    /// The bit beside one of these: tapped to saddle it (CR 702.171c), else to crew it (CR
    /// 702.122c).
    pub const SADDLED: i16 = 4;
    /// Whether `value` names the event's object.
    pub const fn names_event(value: i16) -> bool {
        value & !SADDLED == EVENT_OBJECT
    }
    /// The [`needs`](super::super::needs) of an [`EVENT_OBJECT`] atom beside its kind's.
    pub const EVENT_NEEDS: u16 = super::n::EVENT_PLAYER;
}

/// The `value` of a [`COMBAT_HISTORY`] atom: what the candidate did, any of three bits, in which time and with whom.
pub mod combat_history {
    /// It was declared as an attacker.
    pub const ATTACKED: i16 = 1;
    /// It was declared as a blocker.
    pub const BLOCKED: i16 = 2;
    /// It was blocked.
    pub const WAS_BLOCKED: i16 = 4;
    /// In the combat phase that is on, not in the turn.
    pub const THIS_COMBAT: i16 = 8;
    /// The bits that name the other creature: [`ANY`] and on.
    pub const WITH: i16 = 48;
    /// Any creature.
    pub const ANY: i16 = 0;
    /// The ability's source.
    pub const SOURCE: i16 = 16;
    /// The object the triggering event names (CR 603.2): the atom then needs that object too ([`needs`]).
    pub const EVENT_OBJECT: i16 = 32;
    /// The target whose number stands from bit [`TARGET_SHIFT`] on (CR 608.2b).
    pub const TARGET: i16 = 48;
    /// See [`TARGET`].
    pub const TARGET_SHIFT: u32 = 6;
    /// It enlisted a creature in this combat (CR 702.154c; `marks::link::ENLISTED_BY`).
    pub const ENLISTED: i16 = 256;
    /// It, a card in a graveyard, was put there during this combat (CR 404.1, 506.1; `marks::link::COMBAT_PHASES`).
    pub const PUT_IN_YARD: i16 = 512;
    /// The [`needs`](super::super::needs) of an atom of `value` beside its kind's.
    pub const fn needs(value: i16) -> u16 {
        match value & WITH {
            EVENT_OBJECT => super::n::EVENT_PLAYER,
            TARGET => super::n::TARGETS,
            _ => 0,
        }
    }
}

/// The `value` of a [`COUNTERS_PUT`] atom (CR 122.6, 102.2).
pub mod counters_put {
    /// By the ability's controller.
    pub const YOU: i16 = 0;
    /// By an opponent of the ability's controller.
    pub const OPPONENT: i16 = 1;
    /// By any player.
    pub const ANYONE: i16 = 2;
    /// Mask of who.
    pub const WHO: i16 = 3;
    /// Only +1/+1 counters count.
    pub const PLUS_ONE: i16 = 4;
}

/// [`Candidate::seat_history`](super::Candidate::seat_history): what the object did to players,
/// or players to it, this turn. Each history is two bits, "you" and above it "an opponent", as
/// the ability's controller is when the candidate is filled (CR 109.5, 102.2).
pub mod seat_history {
    /// It dealt damage to the player (CR 120.3a).
    pub const DAMAGED: u32 = 0;
    /// It dealt combat damage to the player (CR 510.2).
    pub const COMBAT_DAMAGED: u32 = 2;
    /// The player put counters on it (CR 122.6).
    pub const COUNTERS: u32 = 4;
    /// The player put +1/+1 counters on it.
    pub const PLUS_ONE: u32 = 6;

    /// The bits of the history at `of` for an object whose record names the seats `seats`, said
    /// of the controller `you`.
    pub const fn bits(of: u32, seats: u8, you: u8) -> u8 {
        let me = match 1u8.checked_shl(you as u32) {
            Some(b) => b,
            None => 0,
        };
        ((seats & me != 0) as u8 | ((seats & !me != 0) as u8) << 1) << of
    }
}

/// Bits of a [`PRINTED`] atom's mask and of `Program::printed_abilities`.
pub mod printed {
    /// Cycling, typecycling included (CR 702.29b, 702.29f).
    pub const CYCLING: u8 = 1;
    /// Reinforce (CR 702.77b).
    pub const REINFORCE: u8 = 2;
    /// Any ability at all (CR 113.1a). `Program::printed_abilities` says it of the face; a
    /// candidate has it of the object as it is now ([`NOW`]).
    pub const ANY: u8 = 4;
    /// A mana ability, activated or triggered (CR 605.1).
    pub const MANA: u8 = 8;
    /// An activated ability that is no mana ability (CR 602.1, 605.1a).
    pub const ACTIVATED: u8 = 16;
    /// Not of an ability: the card has a face on each side (CR 712.1).
    pub const TWO_FACES: u8 = 32;
    /// An activated mana ability (CR 605.1a).
    pub const MANA_ACTIVATED: u8 = 64;
    /// What a candidate has of its abilities as they are now: printed, granted, given by a basic
    /// land type, or lost (CR 113.10, 305.6, 613.1f).
    pub const NOW: u8 = ANY | MANA | ACTIVATED | MANA_ACTIVATED;
}

/// Bits of a [`WORN`] atom's mask and of [`Candidate::worn`](super::Candidate::worn).
pub mod worn {
    /// An Equipment is attached (CR 301.5, 700.9).
    pub const EQUIPPED: u8 = 1;
    /// An Aura is attached (CR 303.4, 700.9).
    pub const ENCHANTED: u8 = 2;
    /// A counter of any kind, an Equipment, or an Aura its controller
    /// controls (CR 700.9).
    pub const MODIFIED: u8 = 4;
    /// An attached permanent passes the filter a [`HAS_ATTACHED`](super::HAS_ATTACHED) atom
    /// stores (CR 301.5, 303.4). On the stack the bit is `stack_fact::AIMS_AT_OTHER`'s, which no
    /// permanent has.
    pub const HAS_ATTACHED: u8 = 8;
    /// The object has something in common with the filter's set
    /// ([`host_ref::SHARES_SET`](super::super::host_ref::SHARES_SET)); no mask of a `WORN` atom holds it.
    pub const SHARES_SET: u8 = 16;
    /// It is paired with another creature (CR 702.95b).
    pub const PAIRED: u8 = 32;
    /// It is paired with the ability's source.
    pub const PAIRED_WITH_SOURCE: u8 = 64;
    /// The ability's source exiled it, under the link the filter names (CR 607.2a).
    pub const EXILED_WITH: u8 = 128;
    /// It attacked in the last turn of the player the filter names (CR 508.1). The bit is
    /// [`EXILED_WITH`]'s, which no permanent has.
    pub const ATTACKED_LAST_TURN: u8 = 128;
    /// It has dealt the damage the filter names (CR 120.2a), the same bit.
    pub const HAS_DEALT: u8 = 128;
    /// What the filter names happened to it this turn (CR 509.1g), the same bit.
    pub const DONE_THIS_TURN: u8 = 128;
    /// It did in combat what the filter names (CR 509.1g), the same bit.
    pub const COMBAT_HISTORY: u8 = 128;
    /// It has a sticker of a kind the filter names (CR 123.4), the same bit.
    pub const STICKERED: u8 = 128;
}

/// The `value` of an [`ARRIVED_THIS_TURN`] atom and the codes it reads
/// ([`blocked_by::ARRIVED_SHIFT`]), equal to `gx_state::facts::arrived` (facts
/// word bits 61-63).
pub mod arrived {
    /// As a `value`: from any other zone. As a code: not put there this turn.
    pub const ANY: u8 = 0;
    /// From the battlefield.
    pub const BATTLEFIELD: u8 = 1;
    /// From a library.
    pub const LIBRARY: u8 = 2;
    /// From any other zone.
    pub const OTHER: u8 = 3;
    /// The bits of a code that say which zone.
    pub const FROM: u8 = 3;
    /// Milled (CR 701.17a), so from a library too.
    pub const MILLED: u8 = 6;
    /// Discarded (CR 701.9a), so from another zone too.
    pub const DISCARDED: u8 = 7;
}

/// Bits of a [`FAMILY`] atom's mask and of [`Candidate::family`](super::Candidate::family).
pub mod family {
    /// Convoke (CR 702.51a): a casting record that taps creatures to pay.
    pub const CONVOKE: u8 = 1;
    /// Flashback (CR 702.34a): a casting record that lets the owner cast it from their graveyard.
    pub const FLASHBACK: u8 = 2;
    /// Unearth (CR 702.84a): the face's keyword.
    pub const UNEARTH: u8 = 4;
    /// Morph or megamorph (CR 702.37a, 702.37b): the face's keyword.
    pub const MORPH: u8 = 8;
    /// Suspend (CR 702.62a): the face's keyword.
    pub const SUSPEND: u8 = 16;
    /// {X} in the mana cost (CR 107.3).
    pub const HAS_X: u8 = 32;
    /// An Adventurer card (CR 716.1).
    pub const ADVENTURE: u8 = 64;
    /// Kicker or multikicker (CR 702.33a, 702.33c): the face's keyword.
    pub const KICKER: u8 = 128;
    // From here the bits are past the byte of a candidate, which holds bit `k` or bit `k + 8`, the
    // one the filter asks for ([`Filter::family_byte`](super::super::Filter::family_byte)).
    /// Warp (CR 702.185a): a casting record with that alternative cost.
    pub const WARP: u16 = 1 << 8;
    /// Disturb (CR 702.146a): a casting record that lets the owner cast it transformed from their
    /// graveyard.
    pub const DISTURB: u16 = 1 << 10;
    /// Hexproof, or hexproof from a quality (CR 702.11d), as the object has them now.
    pub const ANY_HEXPROOF: u16 = 1 << 11;
    /// Mutate (CR 702.140a): the card may be cast for its mutate cost.
    pub const MUTATE: u16 = 1 << 12;
    /// With this bit the value is no mask: its low bits are one [`word`].
    pub const WORD: u16 = 1 << 15;

    /// The keywords that a face names in a side table, and no signature bit or record shows: the
    /// numbers of their bits (`gx_prog::side::WORDS`).
    pub mod word {
        /// Doctor's companion (CR 702.124m).
        pub const DOCTORS_COMPANION: u8 = 0;
        /// Partner in each of its three forms (CR 702.124n).
        pub const PARTNER: u8 = 1;
        /// Awaken (CR 702.113a).
        pub const AWAKEN: u8 = 2;
        /// Fading (CR 702.32a).
        pub const FADING: u8 = 3;
        /// Level up (CR 702.87a).
        pub const LEVEL_UP: u8 = 4;
        /// Modular (CR 702.43a).
        pub const MODULAR: u8 = 5;
        /// Freerunning (CR 702.173a).
        pub const FREERUNNING: u8 = 6;
        /// Rampage (CR 702.23a).
        pub const RAMPAGE: u8 = 7;
        /// Islandwalk (CR 702.14a). No side table names it: it is read from the landwalks that the object has as
        /// blockers are declared, those of its face and those it was given.
        pub const ISLANDWALK: u8 = 8;
        /// Disguise (CR 702.168a): the face's keyword.
        pub const DISGUISE: u8 = 9;
        /// Modal (CR 700.2): the spell text of the face offers modes.
        pub const MODAL: u8 = 10;
        /// How many there are.
        pub const COUNT: u8 = 11;
        // A face's words fill one u16, and no number reaches the bit that marks one.
        const _: () = assert!(COUNT <= 16 && (COUNT as u16) < super::WORD);
    }
}

/// Bits of [`Candidate::blocked_by`](super::Candidate::blocked_by) (CR 509.1h, 509.2, 608.2h).
pub mod blocked_by {
    /// Blocked by the ability's source (live or departed-blocker LKI), or blocking it
    /// or the event's object ([`BLOCKING_SOURCE`](super::BLOCKING_SOURCE)).
    pub const SOURCE: u8 = 1 << 0;
    /// Blocked by, or blocking, earlier target `i` (`0..4`).
    pub const fn target(i: u8) -> u8 {
        if i < 4 { 1u8 << (1 + i) } else { 0 }
    }
    /// Convoked the ability's source spell (CR 702.51c). The bit is
    /// [`ARRIVED_BY_KEYWORD`]'s, which no permanent has.
    pub const CONVOKED_SOURCE: u8 = 1 << 5;
    /// Bits 6-7 hold the candidate's [`arrived`](super::arrived) code (CR 400.7,
    /// 404.1), filled with `turn_history` ([`ARRIVED_THIS_TURN`](super::ARRIVED_THIS_TURN)).
    pub const ARRIVED_SHIFT: u8 = 6;
    /// That card was milled or discarded: bit 2 of the code. Read only beside bits 6-7.
    pub const ARRIVED_BY_KEYWORD: u8 = 1 << 5;

    /// The bits of the code `code`.
    pub const fn arrived(code: u8) -> u8 {
        let kw = if code & 4 != 0 { ARRIVED_BY_KEYWORD } else { 0 };
        code << ARRIVED_SHIFT | kw
    }

    /// Whether the code in `bits` is one that an atom's `value` names.
    pub const fn arrived_is(bits: u8, value: i16) -> bool {
        use super::arrived::{ANY, FROM};
        let from = bits >> ARRIVED_SHIFT;
        let kw = bits & ARRIVED_BY_KEYWORD != 0;
        let v = value as u8;
        from != 0 && (v == ANY || v & FROM == from && (v & !FROM == 0 || kw))
    }
}

/// Bits of a [`HOST`] atom's mask and of [`Candidate::host`](super::Candidate::host)
/// (CR 301.5, 303.4, 613).
pub mod host {
    /// The host is a creature (CR 205.2a, 613.1d).
    pub const CREATURE: u8 = 1 << 0;
    /// The host is a land (CR 205.2a, 613.1d).
    pub const LAND: u8 = 1 << 1;
    /// The host is an artifact (CR 205.2a, 613.1d).
    pub const ARTIFACT: u8 = 1 << 2;
    /// The host is an enchantment (CR 205.2a, 613.1d).
    pub const ENCHANTMENT: u8 = 1 << 3;
    /// The host is a planeswalker (CR 205.2a, 613.1d).
    pub const PLANESWALKER: u8 = 1 << 4;
    /// The host is attacking (CR 506.4, 508.1).
    pub const ATTACKING: u8 = 1 << 5;
    /// The host is controlled by the filter's controller ("you", CR 109.5, 613.1b).
    pub const YOU: u8 = 1 << 6;
    /// The host is controlled by another seat (CR 102.2, 102.3, 613.1b).
    pub const OPPONENT: u8 = 1 << 7;
    /// Both control bits: in a [`HOST`](super::HOST) mask, any controller (a
    /// permanent host holds exactly one of them).
    pub const CONTROL: u8 = YOU | OPPONENT;
}
