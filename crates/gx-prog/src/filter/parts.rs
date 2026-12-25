//! `gx-prog::filter::parts`: the one list of what a filter reads besides the
//! candidate's characteristics: the fields of [`FilterCx`](super::FilterCx)
//! and the candidate facts that only a site holding the store can fill. A
//! tester that fills a few of them asks [`Filter::parts`] and answers "not
//! known" for any other, never from an empty default.

use super::{Filter, atom, needs, patch};

/// [`FilterCx::controller`](super::FilterCx::controller): a clause patch.
pub const CONTROLLER: u32 = 1 << 0;
/// [`FilterCx::source`](super::FilterCx::source), the ability's source object.
pub const SOURCE: u32 = 1 << 1;
/// What the source is attached to (`attached`).
pub const ATTACHED: u32 = 1 << 2;
/// The object the source became (`source_card`).
pub const SOURCE_CARD: u32 = 1 << 3;
/// The type or colour the source chose (`chosen_type`, `chosen_colour`).
pub const CHOSEN: u32 = 1 << 4;
/// The source's protector (`protector`).
pub const PROTECTOR: u32 = 1 << 5;
/// The announced X (`x`, CR 107.3a).
pub const X: u32 = 1 << 6;
/// A computed operand (`x`, `x1`).
pub const OPERAND: u32 = 1 << 7;
/// The earlier targets (`targets`, `names`, `sigs`, `target_seats`, `target_hosts`).
pub const TARGETS: u32 = 1 << 8;
/// The source's defending player (`defending`).
pub const DEFENDING: u32 = 1 << 9;
/// The triggering event's player (`event_player`).
pub const EVENT_PLAYER: u32 = 1 << 10;
/// The triggering event's object (`event_object`, `event_ref`).
pub const EVENT_OBJECT: u32 = 1 << 11;
/// The resolving trigger's event group.
pub const EVENT_GROUP: u32 = 1 << 12;
/// The number of seats (`seats`).
pub const SEATS: u32 = 1 << 13;
/// The meld partner's name (`meld_name`).
pub const MELD_NAME: u32 = 1 << 14;
/// The source's name (`source_name`).
pub const SOURCE_NAME: u32 = 1 << 15;
/// The source's host, or itself, with creature types (`host`, `source_ref`).
pub const HOST_REF: u32 = 1 << 16;
/// The colours among a set of permanents (`common_colours`).
pub const COMMON_COLOURS: u32 = 1 << 17;
/// Damage history: the source's mask and the candidate's damage rows.
pub const DAMAGE: u32 = 1 << 18;
/// The candidate's combat rows (whom it attacks, who blocks it).
pub const COMBAT: u32 = 1 << 19;
/// The candidate's counter cells and what is attached to it or hosts it.
pub const CELLS: u32 = 1 << 20;
/// The candidate's printed ability kinds.
pub const PRINTED: u32 = 1 << 21;
/// Facts of a stack object, its source or its targets (CR 113.7, 115.9).
pub const STACK_FACT: u32 = 1 << 22;
/// An atom kind this list does not name: no tester can claim to fill it.
pub const UNKNOWN: u32 = 1 << 31;

/// What the count behind a mana ability's amount or predicate fills
/// (`gx-core` `activate::potential::branch::cond`, CR 601.2g, 605.3a): the
/// seat and, when it has the source, the source's name.
pub const MANA_COUNT: u32 = CONTROLLER | SOURCE_NAME;

/// What atom `kind` reads; 0 for a characteristic of the candidate, and for
/// its this-turn history and attachment, which [`Filter::parts`]'s callers
/// fill with `chars::candidate` and `fill_turn_history`.
pub const fn of_atom(kind: u8) -> u32 {
    match kind {
        atom::POWER
        | atom::TOUGHNESS
        | atom::MANA_VALUE
        | atom::SUBTYPE
        | atom::TYPE_ANY
        | atom::COMMANDER
        | atom::SUBTYPE_IN
        | atom::NAME_IS
        | atom::ATTACHED_ANY
        | atom::ENTERED_THIS_TURN
        | atom::WAS_DEALT_DAMAGE_THIS_TURN
        | atom::ATTACKED_THIS_TURN
        | atom::DEALT_DAMAGE_THIS_TURN
        | atom::ACTIVATED_THIS_TURN
        | atom::SADDLED
        | atom::ARRIVED_THIS_TURN => 0,
        atom::SOURCE | atom::ATTACHED_TO_SOURCE => SOURCE,
        atom::ATTACHED | atom::ENCHANTED_PLAYER => ATTACHED,
        atom::SOURCE_CARD => SOURCE_CARD,
        atom::CHOSEN_TYPE | atom::CHOSEN_COLOUR => CHOSEN,
        atom::PROTECTOR => PROTECTOR,
        atom::TARGET_REF
        | atom::SHARES_NAME
        | atom::SHARES_COLOUR
        | atom::SHARES_TYPE
        | atom::OWNER_TARGET_PLAYER
        | atom::CONTROLLER_TARGET_PLAYER
        | atom::ATTACHED_TO_TARGET
        | atom::TARGET_HOST => TARGETS,
        atom::DEFENDING_PLAYER => DEFENDING,
        atom::EVENT_PLAYER => EVENT_PLAYER,
        atom::EVENT_OBJECT | atom::ATTACHED_TO_EVENT_OBJECT => EVENT_OBJECT,
        atom::EVENT_GROUP => EVENT_GROUP,
        atom::SEAT_OFFSET => SEATS,
        atom::MELD_PARTNER => MELD_NAME,
        atom::SOURCE_NAME => SOURCE_NAME,
        atom::HOST_REF => HOST_REF,
        atom::COMMON_COLOUR => COMMON_COLOURS,
        atom::DEALT_TO_CONTROLLER
        | atom::WAS_DEALT_DAMAGE_BY_SOURCE
        | atom::DEALT_DAMAGE_TO_EVENT_OBJECT
        | atom::DEALT_DAMAGE_TO_PLAYER => DAMAGE,
        atom::ATTACKING_SEAT
        | atom::ATTACKING_SEAT_OR_WALKER
        | atom::ATTACKED_CONTROLLER_THIS_COMBAT
        | atom::UNBLOCKED
        | atom::HAD_TO_ATTACK
        | atom::BLOCKED_BY_SOURCE
        | atom::BLOCKED_BY_TARGET
        | atom::BLOCKING_SOURCE
        | atom::BLOCKING_TARGET
        | atom::CONVOKED_SOURCE => COMBAT,
        atom::BLOCKING_EVENT_OBJECT => COMBAT | EVENT_OBJECT,
        atom::COUNTERS | atom::WORN | atom::HOST => CELLS,
        atom::PRINTED | atom::FAMILY => PRINTED,
        atom::STACK_FACT => STACK_FACT,
        _ => UNKNOWN,
    }
}

impl Filter {
    /// The parts this filter reads: bits of this module.
    pub fn parts(&self) -> u32 {
        let mut out = 0;
        for c in self.clauses.iter().take(usize::from(self.n)) {
            if c.patch != patch::NONE {
                out |= CONTROLLER;
            }
        }
        for a in self.atoms.iter().take(usize::from(self.atoms_n)) {
            out |= of_atom(a.kind);
        }
        if self.needs & needs::X != 0 {
            out |= X;
        }
        if self.needs & needs::OPERANDS != 0 {
            out |= OPERAND;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filter_reads_the_parts_its_atoms_and_patches_name() {
        let atom = |kind| super::super::Atom {
            kind,
            cmp: super::super::cmp::NE,
            value: 1,
            clauses: 0xff,
        };
        for (kind, part) in [
            (atom::POWER, 0),
            (atom::DEFENDING_PLAYER, DEFENDING),
            (atom::EVENT_OBJECT, EVENT_OBJECT),
            (atom::DEALT_DAMAGE_TO_PLAYER, DAMAGE),
            (atom::MELD_PARTNER, MELD_NAME),
            (atom::COMMON_COLOUR, COMMON_COLOURS),
        ] {
            let mut f = Filter::ANY;
            (f.atoms[0], f.atoms_n) = (atom(kind), 1);
            assert_eq!(f.with_reads().parts(), part, "atom {kind}");
        }
        let mut mine = Filter::ANY;
        (mine.clauses[0].patch, mine.n) = (patch::CTRL_EQ, 1);
        assert_eq!(mine.parts(), CONTROLLER);
    }

    #[test]
    fn every_atom_kind_is_listed() {
        for &(kind, name) in atom::ALL {
            assert_eq!(of_atom(kind) & UNKNOWN, 0, "{name} is in no part");
        }
    }
}
