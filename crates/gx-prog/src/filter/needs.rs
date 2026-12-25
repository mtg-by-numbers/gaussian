//! `gx-prog::filter::needs`: the bits of `Filter.needs`, the facts a tester
//! must fill before it runs the filter (02 "Filter form"). `with_reads` and
//! `decode` compute the word once from the atoms, so each `reads_*` helper is
//! one bit test where it was a loop over the atoms.

/// An [`atom::EVENT_GROUP`](super::atom::EVENT_GROUP) atom: the filter selects
/// the resolving trigger's event group (CR 603.2c).
pub const EVENT_GROUP: u16 = 1 << 0;
/// An [`atom::COMMANDER`](super::atom::COMMANDER) atom (CR 903.3).
pub const COMMANDER: u16 = 1 << 1;
/// An [`atom::ATTACKING_SEAT`](super::atom::ATTACKING_SEAT),
/// [`atom::ATTACKED_CONTROLLER_THIS_COMBAT`](super::atom::ATTACKED_CONTROLLER_THIS_COMBAT),
/// [`atom::UNBLOCKED`](super::atom::UNBLOCKED), or per-object this-turn history
/// atom (CR 508.1b, 508.6, 509.1h, 403.4, 120.3): shared bit so `Filter` keeps
/// its exact size and padding.
pub const DEFENDER: u16 = 1 << 2;
/// An atom that tests the candidate's subtypes (CR 205.3): `SUBTYPE`,
/// `SUBTYPE_IN` or `CHOSEN_TYPE`.
pub const SUBTYPES: u16 = 1 << 3;
/// An atom that reads the source's entry choice (CR 607.2).
pub const CHOSEN: u16 = 1 << 4;
/// An [`atom::ATTACHED`](super::atom::ATTACHED),
/// [`atom::ATTACHED_TO_SOURCE`](super::atom::ATTACHED_TO_SOURCE), or
/// [`atom::ATTACHED_TO_TARGET`](super::atom::ATTACHED_TO_TARGET) atom
/// (CR 301.5, 303.4).
pub const ATTACHED: u16 = 1 << 5;
/// An [`atom::SOURCE_CARD`](super::atom::SOURCE_CARD) atom (CR 400.7e).
pub const SOURCE_CARD: u16 = 1 << 6;
/// An [`atom::PROTECTOR`](super::atom::PROTECTOR) atom (CR 310.9e).
pub const PROTECTOR: u16 = 1 << 7;
/// An atom that compares against the announced X (CR 107.3a).
pub const X: u16 = 1 << 8;
/// An operand of a kind other than X: the site evaluates it into the context.
pub const OPERANDS: u16 = 1 << 9;
/// An [`atom::TARGET_REF`](super::atom::TARGET_REF) atom: the context names the
/// earlier targets (CR 115.3).
pub const TARGETS: u16 = 1 << 10;
/// An [`atom::DEALT_TO_CONTROLLER`](super::atom::DEALT_TO_CONTROLLER) atom: the
/// context carries the source's damage seats (CR 510.2).
pub const MARK: u16 = 1 << 11;
/// An [`atom::DEFENDING_PLAYER`](super::atom::DEFENDING_PLAYER) atom: the
/// context carries the seat the source's attack names (CR 506.2).
pub const DEFENDING: u16 = 1 << 12;
/// An [`atom::COUNTERS`](super::atom::COUNTERS) atom: the candidate carries the
/// count of the counter kind the atom names (CR 122.1).
pub const COUNTERS: u16 = 1 << 13;
/// An [`atom::EVENT_PLAYER`](super::atom::EVENT_PLAYER) or
/// [`atom::EVENT_OBJECT`](super::atom::EVENT_OBJECT) atom: the context carries
/// the seat or the object the triggering event names (CR 603.2).
pub const EVENT_PLAYER: u16 = 1 << 14;
/// An [`atom::PRINTED`](super::atom::PRINTED) atom: the candidate carries its
/// printed ability kinds (CR 702.29b).
pub const PRINTED: u16 = 1 << 15;

/// Every needs bit, with its name: the registry `tests/id_registry.rs` checks (one bit each, every bit listed).
pub const ALL: &[(u16, &str)] = &[
    (EVENT_GROUP, "EVENT_GROUP"),
    (COMMANDER, "COMMANDER"),
    (DEFENDER, "DEFENDER"),
    (SUBTYPES, "SUBTYPES"),
    (CHOSEN, "CHOSEN"),
    (ATTACHED, "ATTACHED"),
    (SOURCE_CARD, "SOURCE_CARD"),
    (PROTECTOR, "PROTECTOR"),
    (X, "X"),
    (OPERANDS, "OPERANDS"),
    (TARGETS, "TARGETS"),
    (MARK, "MARK"),
    (DEFENDING, "DEFENDING"),
    (COUNTERS, "COUNTERS"),
    (EVENT_PLAYER, "EVENT_PLAYER"),
    (PRINTED, "PRINTED"),
];

/// The needs of one atom kind; the operands an atom's comparison code
/// selects are added by the filter ([`Filter::with_reads`](super::Filter::with_reads)).
pub const fn of_atom(kind: u8) -> u16 {
    use super::atom;
    match kind {
        atom::SUBTYPE | atom::SUBTYPE_IN => SUBTYPES,
        // CR 205.3m: the candidate's creature types, read against the host's.
        // It also reads the candidate's attachment (attached to the host).
        atom::HOST_REF => SUBTYPES | ATTACHED,
        atom::CHOSEN_TYPE => SUBTYPES | CHOSEN,
        atom::CHOSEN_COLOUR => CHOSEN,
        atom::ATTACHED | atom::ATTACHED_TO_SOURCE | atom::ATTACHED_ANY | atom::ENCHANTED_PLAYER => {
            ATTACHED
        }
        atom::ATTACHED_TO_TARGET => ATTACHED | TARGETS,
        atom::SOURCE_CARD => SOURCE_CARD,
        atom::PROTECTOR => PROTECTOR,
        atom::COMMANDER => COMMANDER,
        atom::ATTACKING_SEAT
        | atom::ATTACKING_SEAT_OR_WALKER
        | atom::ATTACKED_CONTROLLER_THIS_COMBAT
        | atom::UNBLOCKED
        | atom::HAD_TO_ATTACK
        | atom::BLOCKED_BY_SOURCE
        | atom::BLOCKING_SOURCE
        | atom::ENTERED_THIS_TURN
        | atom::WAS_DEALT_DAMAGE_THIS_TURN
        | atom::ATTACKED_THIS_TURN
        | atom::DEALT_DAMAGE_THIS_TURN
        | atom::ACTIVATED_THIS_TURN
        | atom::SADDLED
        | atom::STACK_FACT
        | atom::ARRIVED_THIS_TURN => DEFENDER,
        atom::BLOCKED_BY_TARGET | atom::BLOCKING_TARGET => DEFENDER | TARGETS,
        atom::BLOCKING_EVENT_OBJECT => DEFENDER | EVENT_PLAYER,
        atom::CONVOKED_SOURCE => DEFENDER | MARK,
        atom::EVENT_GROUP => EVENT_GROUP,
        atom::TARGET_REF
        | atom::SHARES_NAME
        | atom::SHARES_COLOUR
        | atom::SHARES_TYPE
        | atom::OWNER_TARGET_PLAYER
        | atom::CONTROLLER_TARGET_PLAYER
        | atom::TARGET_HOST => TARGETS,
        atom::DEALT_TO_CONTROLLER
        | atom::WAS_DEALT_DAMAGE_BY_SOURCE
        | atom::DEALT_DAMAGE_TO_PLAYER => MARK,
        atom::DEALT_DAMAGE_TO_EVENT_OBJECT => MARK | EVENT_PLAYER,
        atom::DEFENDING_PLAYER => DEFENDING,
        atom::COUNTERS => COUNTERS,
        atom::EVENT_PLAYER | atom::EVENT_OBJECT => EVENT_PLAYER,
        atom::ATTACHED_TO_EVENT_OBJECT => ATTACHED | EVENT_PLAYER,
        // The family atom shares the printed kinds' bit: the sites that fill one fill both.
        atom::PRINTED | atom::FAMILY => PRINTED,
        // Shares the counters bit: the sites that hold the store fill both.
        atom::WORN | atom::HOST => COUNTERS,
        _ => 0,
    }
}

/// Read-sets (`(chars_reads, self_reads, ctx_reads)`) of turn-history,
/// inverse-attachment, and default P/T atoms.
pub(super) const fn extra_reads(
    kind: u8,
) -> (
    crate::op::spec::chars_field::FieldMask,
    crate::op::spec::facet::FacetSet,
    crate::op::spec::facet::FacetSet,
) {
    use super::atom;
    use crate::op::spec::chars_field as cf;
    use crate::op::spec::facet as f;
    match kind {
        atom::ATTACHED_TO_SOURCE => (0, f::ATTACH, f::ZONE),
        atom::ATTACHED_TO_TARGET
        | atom::ENCHANTED_PLAYER
        | atom::ATTACHED_ANY
        | atom::ATTACHED_TO_EVENT_OBJECT
        | atom::TARGET_HOST => (0, f::ATTACH, 0),
        // CR 506.4c: the combat row's target and its planeswalker's controller.
        atom::ATTACKING_SEAT_OR_WALKER => (cf::CHARS_CONTROLLER, f::COMBAT, 0),
        // CR 509.1h, 509.2: combat rows and block pairs.
        atom::BLOCKED_BY_SOURCE | atom::BLOCKING_SOURCE => (0, f::COMBAT, f::COMBAT),
        atom::BLOCKED_BY_TARGET | atom::BLOCKING_TARGET => (0, f::COMBAT, 0),
        // CR 603.2: and the event group the stack object holds.
        atom::BLOCKING_EVENT_OBJECT => (0, f::COMBAT, f::COMBAT | f::STACK),
        // CR 702.51c: the source's convoke link rows.
        atom::CONVOKED_SOURCE => (0, 0, f::LINK),
        atom::ENTERED_THIS_TURN
        | atom::WAS_DEALT_DAMAGE_THIS_TURN
        | atom::ATTACKED_THIS_TURN
        | atom::DEALT_DAMAGE_THIS_TURN
        | atom::ACTIVATED_THIS_TURN
        | atom::SADDLED
        | atom::ARRIVED_THIS_TURN => (0, f::DESIGNATION, 0),
        // CR 120.3, 603.10a: bit 54 on the candidate plus per-turn DAMAGE_PAIR row.
        atom::WAS_DEALT_DAMAGE_BY_SOURCE | atom::DEALT_DAMAGE_TO_EVENT_OBJECT => {
            (0, f::DESIGNATION | f::LINK, f::LINK)
        }
        // CR 120.3a, 510.2: the candidate's own per-turn seat rows.
        atom::DEALT_DAMAGE_TO_PLAYER => (0, f::LINK, f::LINK),
        // CR 113.7, 113.7a: the characteristics of an ability's source.
        atom::STACK_FACT => (
            cf::CHARS_TYPES | cf::CHARS_COLORS | cf::CHARS_SUBTYPES,
            f::STACK | f::ZONE,
            0,
        ),
        // CR 700.9: the attachment chain, the counter cells, each attachment's
        // types and controller, and the host's controller.
        atom::WORN => (
            cf::CHARS_CONTROLLER | cf::CHARS_SUBTYPES,
            f::ATTACH | f::COUNTERS | f::CHARS_BASE | f::CONTROLLER,
            0,
        ),
        // CR 301.5, 303.4, 613: the attachment link and the host's current
        // types, controller, attacking status, zone and phasing.
        atom::HOST => (
            cf::CHARS_TYPES | cf::CHARS_CONTROLLER,
            f::ATTACH | f::CHARS_BASE | f::CONTROLLER | f::COMBAT | f::PHASING | f::ZONE,
            f::CONTROLLER,
        ),
        // CR 301.5, 303.4, 608.2h, 205.3m: the attachment link and the host's creature types.
        atom::HOST_REF => (
            cf::CHARS_SUBTYPES,
            f::ATTACH | f::CHARS_BASE | f::PHASING | f::ZONE,
            0,
        ),
        // CR 702.51a: the face the copy value names.
        atom::FAMILY => (cf::CHARS_COPY, 0, 0),
        // CR 105.2, 205.2a: the candidate's colours and card types.
        atom::SHARES_COLOUR | atom::COMMON_COLOUR => (cf::CHARS_COLORS, 0, 0),
        atom::SHARES_TYPE => (cf::CHARS_TYPES, 0, 0),
        // CR 201.2a: the candidate's name.
        atom::SHARES_NAME | atom::MELD_PARTNER | atom::SOURCE_NAME | atom::NAME_IS => {
            (cf::CHARS_NAME, 0, 0)
        }
        _ => (cf::CHARS_PT, 0, 0),
    }
}
