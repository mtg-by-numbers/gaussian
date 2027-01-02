//! `gx-prog::filter::defender`: the [`atom::ATTACKING_SEAT`] codes (CR
//! 508.1b), which seat a candidate's attacker attacks relative to the
//! ability's controller.
//!
//! A creature attacks one player, planeswalker or battle (508.1b), so a
//! creature attacking a planeswalker the controller owns attacks no player and
//! answers [`NONE`]: the code is a *seat target* the combat table holds
//! (`gx-core`'s `attacked_seat`), never the controller of a permanent it
//! attacks (508.1b, and the reason `TriggerEvent::AttacksDefender` needs its
//! `walkers` word).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

/// Not an attacker.
pub const NONE: u8 = 0;
/// It attacks the ability's controller.
pub const YOU: u8 = 1;
/// It attacks another seat (an opponent, CR 102.3).
pub const OTHER: u8 = 2;
/// It attacks a planeswalker the ability's controller controls now (CR 508.1b,
/// 506.4c). Filled only for a filter with an
/// [`ATTACKING_SEAT_OR_WALKER`](super::atom::ATTACKING_SEAT_OR_WALKER) atom;
/// [`ATTACKING_SEAT`](super::atom::ATTACKING_SEAT) compares `EQ` to [`YOU`] or
/// [`OTHER`] only (what the compiler emits), so it reads the value 3 as neither:
/// the creature attacks no player (CR 508.1b).
pub const YOUR_WALKER: u8 = 3;
/// Bit set (with a [`NONE`] seat code) when it attacks a planeswalker another
/// seat than the ability's controller controls now (CR 508.1b, 506.4c). Filled
/// only for a filter with an
/// [`ATTACKING_SEAT_OR_WALKER`](super::atom::ATTACKING_SEAT_OR_WALKER) atom.
pub const OTHER_WALKER: u8 = 1 << 3;
/// Mask of the seat code bits (`NONE`, `YOU`, `OTHER`, `YOUR_WALKER`) in [`Candidate::defender`](super::Candidate::defender).
pub const SEAT_MASK: u8 = 0x03;
/// Bit in [`Candidate::defender`](super::Candidate::defender) set when the
/// candidate is an unblocked attacking creature (CR 509.1h, 702.49c).
pub const UNBLOCKED: u8 = 1 << 2;
/// Bit in [`Candidate::defender`](super::Candidate::defender) set when the candidate is an
/// attacking creature that became blocked (CR 509.1h); at the word's second byte.
pub const BLOCKED: u16 = 1 << 9;
/// Bit in [`Candidate::defender`](super::Candidate::defender) set when the candidate is
/// goaded (CR 701.15b). Nothing stores it: only a trigger's subject and a live damage
/// source are asked, and the compiler refuses the question elsewhere.
pub const GOADED: u16 = 1 << 10;
/// Bit in [`Candidate::defender`](super::Candidate::defender) set when the candidate is the only
/// attacking creature or the only blocking one (CR 506.5), read by
/// [`atom::fact::ALONE`](super::atom::fact::ALONE).
pub const ALONE: u16 = 1 << 11;

/// 1 when `word` attacks the controller or a planeswalker the controller
/// controls, else 0 (CR 508.1b, 506.4c).
pub const fn seat_or_walker(word: u16) -> i16 {
    let s = word as u8 & SEAT_MASK;
    (s == YOU || s == YOUR_WALKER) as i16
}

/// 1 when `word` attacks an opponent or a planeswalker an opponent controls,
/// else 0 (CR 508.1b, 506.4c, 102.3).
pub const fn other_or_walker(word: u16) -> i16 {
    (word as u8 & SEAT_MASK == OTHER || word as u8 & OTHER_WALKER != 0) as i16
}

/// Whether `word` marks an unblocked attacking creature (CR 509.1h).
pub const fn is_unblocked(word: u16) -> bool {
    word as u8 & UNBLOCKED != 0
}

/// Where [`Candidate::defender`](super::Candidate::defender) keeps the declared
/// defender (CR 508.7a): the seat declared against, plus 1, in the high
/// nibble; the low nibble is the [`code`] above.
pub const DECLARED_SHIFT: u8 = 4;

/// The declared defender's seat plus 1 in `word` (0: none declared).
pub const fn declared(word: u16) -> u8 {
    ((word >> DECLARED_SHIFT) & 0xF) as u8
}

/// Bit in [`Candidate::defender`](super::Candidate::defender) set when the
/// candidate attacker had to attack this combat (CR 506.7): an effect required
/// it to attack when attackers were declared. Read from the combatant row's
/// `HAD_TO` bit, set at the declaration.
pub const HAD_TO: u16 = 1 << 8;

/// Whether `word` marks an attacker that had to attack (CR 506.7).
pub const fn had_to(word: u16) -> bool {
    word & HAD_TO != 0
}

/// The code of an attacker whose defender seat is `seat`, for the ability's
/// controller `you`.
pub const fn code(seat: u8, you: u8) -> u8 {
    if seat == you { YOU } else { OTHER }
}

impl super::Filter {
    /// Whether an atom tests whom the candidate attacks, so
    /// [`Candidate::defender`](super::Candidate::defender) must be filled
    /// (CR 508.1b): a filter with no such atom pays one bit test, and a decoded
    /// filter answers too.
    pub const fn reads_defender(&self) -> bool {
        self.needs & super::needs::DEFENDER != 0
    }

    /// Whether an atom reads the source of an ability on the stack (CR 113.7;
    /// [`atom::stack_fact::SOURCE`](super::atom::stack_fact::SOURCE)).
    pub fn reads_ability_source(&self) -> bool {
        self.reads_stack_fact(super::atom::stack_fact::SOURCE)
    }

    /// Whether an atom reads a target of the object on the stack, or how many it has
    /// (CR 115.9).
    pub fn reads_targets_of_stack(&self) -> bool {
        self.reads_defender()
            && (self.atoms.iter().take(self.atoms_n.into())).any(|a| {
                use super::atom::stack_fact::{SOURCE, WARPED};
                a.kind == super::atom::STACK_FACT
                    && ![SOURCE, WARPED].map(i16::from).contains(&a.value)
            })
    }

    /// Whether an atom reads the [`stack_fact`](super::atom::stack_fact) `bit`.
    pub fn reads_stack_fact(&self, bit: u8) -> bool {
        self.reads_defender()
            && (self.atoms.iter().take(self.atoms_n.into()))
                .any(|a| a.kind == super::atom::STACK_FACT && a.value == i16::from(bit))
    }

    /// Whether an atom tests [`UNBLOCKED`] (CR 509.1h).
    pub fn reads_unblocked(&self) -> bool {
        (self.atoms.iter().take(self.atoms_n.into())).any(|a| a.kind == super::atom::UNBLOCKED)
    }

    /// Whether an atom tests [`BLOCKED`] (CR 509.1h).
    pub fn reads_blocked(&self) -> bool {
        self.holds(super::atom::BLOCKED)
    }

    /// Whether an atom tests [`atom::fact::PAID_OPTION`](super::atom::fact::PAID_OPTION).
    pub fn reads_paid_option(&self) -> bool {
        use super::atom::{FACT, fact::PAID_OPTION};
        (self.atoms.iter().take(self.atoms_n.into()))
            .any(|a| a.kind == FACT && a.value == PAID_OPTION)
    }

    /// Whether an atom tests [`atom::fact::MANA_SPENT`](super::atom::fact::MANA_SPENT).
    pub fn asks_mana_spent(&self) -> bool {
        use super::atom::{FACT, fact::MANA_SPENT};
        (self.atoms.iter().take(self.atoms_n.into()))
            .any(|a| a.kind == FACT && a.value == MANA_SPENT)
    }

    /// Whether an atom tests [`ALONE`] (CR 506.5).
    pub fn reads_alone(&self) -> bool {
        use super::atom::{FACT, fact};
        (self.atoms.iter().take(self.atoms_n.into()))
            .any(|a| a.kind == FACT && a.value == fact::ALONE)
    }

    /// Whether an atom tests [`GOADED`] (CR 701.15b).
    pub fn reads_goaded(&self) -> bool {
        self.holds(super::atom::GOADED)
    }

    /// Whether an atom tests [`HAD_TO`] (CR 506.7).
    pub fn reads_had_to(&self) -> bool {
        (self.atoms.iter().take(self.atoms_n.into())).any(|a| a.kind == super::atom::HAD_TO_ATTACK)
    }

    /// Whether an atom tests [`YOUR_WALKER`] (CR 506.4c): only such a filter
    /// pays for the controller of the planeswalker attacked.
    pub fn reads_walker(&self) -> bool {
        (self.atoms.iter().take(self.atoms_n.into()))
            .any(|a| a.kind == super::atom::ATTACKING_SEAT_OR_WALKER)
    }

    /// Whether an atom reads which player, or whose planeswalker, the candidate attacks now
    /// (CR 508.1b).
    pub fn reads_attacked(&self) -> bool {
        self.reads_walker() || self.holds(super::atom::ATTACKING_SEAT)
    }

    /// A constant-time hint that [`reads_walker`](Self::reads_walker) may be
    /// true: the filter reads the defender word and a controller (no other
    /// defender atom reads one), so the common filter skips the atom scan.
    pub const fn may_read_walker(&self) -> bool {
        self.needs & super::needs::DEFENDER != 0
            && self.chars_reads & crate::op::spec::chars_field::CHARS_CONTROLLER != 0
    }

    /// Whether an atom reads [`Candidate::blocked_by`](super::Candidate::blocked_by)'s pair
    /// or convoke bits (CR 509.1g, 509.1h, 509.2, 702.51c).
    pub fn reads_blocked_by(&self) -> bool {
        self.needs & super::needs::DEFENDER != 0
            && (self.atoms.iter().take(self.atoms_n.into())).any(|a| {
                matches!(
                    a.kind,
                    super::atom::BLOCKED_BY_SOURCE
                        | super::atom::BLOCKED_BY_TARGET
                        | super::atom::BLOCKING_SOURCE
                        | super::atom::BLOCKING_TARGET
                        | super::atom::BLOCKING_EVENT_OBJECT
                        | super::atom::ATTACKING_EVENT_PLAYER
                        | super::atom::ATTACKING_CHOSEN_PLAYER
                        | super::atom::CONVOKED_SOURCE
                )
            })
    }

    /// Whether an atom asks what blocks the source, or what the source blocks
    /// ([`crate::rare::FOUGHT`]).
    pub fn reads_fought(&self) -> bool {
        self.reads_blocked_by()
            && (self.holds(super::atom::BLOCKING_SOURCE)
                || self.holds(super::atom::BLOCKED_BY_SOURCE))
    }

    /// Whether the filter holds an atom of `kind`.
    pub fn holds(&self, kind: u8) -> bool {
        (self.atoms.iter().take(self.atoms_n.into())).any(|a| a.kind == kind)
    }

    /// Whether an atom tests a combat-defender fact (`UNBLOCKED`,
    /// `ATTACKING_SEAT`, `ATTACKED_CONTROLLER_THIS_COMBAT`, `BLOCKED_BY_*` or `BLOCKING_*`;
    /// CR 508.1b, 508.7a, 509.1h, 509.2): shares [`needs::DEFENDER`](super::needs::DEFENDER)
    /// with the turn-history atoms.
    pub fn reads_combat_defender(&self) -> bool {
        (self.atoms.iter().take(self.atoms_n.into())).any(|a| {
            matches!(
                a.kind,
                super::atom::UNBLOCKED
                    | super::atom::BLOCKED
                    | super::atom::GOADED
                    | super::atom::HAD_TO_ATTACK
                    | super::atom::ATTACKING_SEAT
                    | super::atom::ATTACKING_SEAT_OR_WALKER
                    | super::atom::ATTACKED_CONTROLLER_THIS_COMBAT
                    | super::atom::BLOCKED_BY_SOURCE
                    | super::atom::BLOCKED_BY_TARGET
                    | super::atom::BLOCKING_SOURCE
                    | super::atom::BLOCKING_TARGET
                    | super::atom::BLOCKING_EVENT_OBJECT
                    | super::atom::ATTACKING_EVENT_PLAYER
                    | super::atom::ATTACKING_CHOSEN_PLAYER
                    | super::atom::CONVOKED_SOURCE
            ) || a.kind == super::atom::FACT && a.value == super::atom::fact::ALONE
        })
    }

    /// Whether an atom tests [`atom::WAS_DEALT_DAMAGE_BY_SOURCE`] (CR 120.3):
    /// shares [`needs::MARK`](super::needs::MARK).
    pub fn reads_damage_pair(&self) -> bool {
        self.needs & super::needs::MARK != 0
            && (self.atoms.iter().take(self.atoms_n.into())).any(|a| {
                matches!(
                    a.kind,
                    super::atom::WAS_DEALT_DAMAGE_BY_SOURCE
                        | super::atom::DEALT_DAMAGE_TO_EVENT_OBJECT
                )
            })
    }

    /// Whether an atom asks what crewed or saddled what this turn ([`crate::rare::CREWED`]; CR
    /// 702.122c, 702.171c).
    #[inline]
    pub fn reads_crewed(&self) -> bool {
        self.needs & super::needs::MARK != 0 && self.holds(super::atom::CREWED)
    }

    /// Whether an atom names the object the triggering event names (CR 603.2):
    /// the resolving trigger keeps its event group for it.
    pub fn reads_event_object(&self) -> bool {
        (self.atoms.iter().take(self.atoms_n.into())).any(|a| {
            matches!(
                a.kind,
                super::atom::EVENT_OBJECT
                    | super::atom::BLOCKING_EVENT_OBJECT
                    | super::atom::DEALT_DAMAGE_TO_EVENT_OBJECT
                    | super::atom::ATTACHED_TO_EVENT_OBJECT
            )
        }) || self.reads_crewed() && self.needs & super::atom::crewed::EVENT_NEEDS != 0
            || self.combat_history().is_some_and(|v| {
                super::atom::combat_history::needs(v) == super::needs::EVENT_PLAYER
            })
            || self.reads_event_ref()
            || self.reads_event_defending()
    }

    /// Whether an atom tests a fact of the candidate that the link rows hold, its
    /// [`Candidate::seat_history`](super::Candidate::seat_history) (CR 120.3a, 122.6) or its pair
    /// (CR 702.95b), whether the source exiled it (CR 607.2a), whether it attacked in a last turn
    /// (CR 508.1), has dealt damage (CR 120.2a) or has a sticker (CR 123.4): shares
    /// [`needs::MARK`](super::needs::MARK).
    pub fn reads_seat_history(&self) -> bool {
        use super::atom::{
            ATTACKED_LAST_TURN, COMBAT_HISTORY, COUNTERS_PUT, DEALT_DAMAGE_TO_PLAYER,
            DONE_THIS_TURN, EXILED_WITH, HAS_DEALT, PAIRED, STICKERED,
        };
        self.needs & super::needs::MARK != 0
            && (self.atoms.iter().take(self.atoms_n.into())).any(|a| {
                matches!(
                    a.kind,
                    DEALT_DAMAGE_TO_PLAYER
                        | COUNTERS_PUT
                        | PAIRED
                        | EXILED_WITH
                        | ATTACKED_LAST_TURN
                        | HAS_DEALT
                        | DONE_THIS_TURN
                        | COMBAT_HISTORY
                        | STICKERED
                )
            })
    }

    /// The link of an [`atom::EXILED_WITH`](super::atom::EXILED_WITH) test (CR 607.2a).
    pub fn exiled_with(&self) -> Option<u16> {
        let mut atoms = self.atoms.iter().take(self.atoms_n.into());
        atoms.find_map(|a| (a.kind == super::atom::EXILED_WITH).then_some(a.value as u16))
    }

    /// How many links its [`atom::EXILED_WITH`](super::atom::EXILED_WITH) tests name: 2 for more than one.
    pub fn links_asked(&self) -> u32 {
        let Some(link) = self.exiled_with() else {
            return 0;
        };
        let mut atoms = self.atoms.iter().take(self.atoms_n.into());
        1 + u32::from(atoms.any(|a| a.kind == super::atom::EXILED_WITH && a.value as u16 != link))
    }

    /// Whether it asks for what an ability of its source is linked to (CR 607.2a, 607.2d).
    pub fn reads_linked(&self) -> bool {
        self.reads_chosen()
            || self.reads_seat_history() && self.exiled_with().is_some()
            || self.shares_with_linked()
    }

    /// The [`atom::last_turn`](super::atom::last_turn) of an
    /// [`atom::ATTACKED_LAST_TURN`](super::atom::ATTACKED_LAST_TURN) test (CR 508.1).
    pub fn last_attack(&self) -> Option<i16> {
        if self.needs & super::needs::MARK == 0 {
            return None;
        }
        let mut atoms = self.atoms.iter().take(self.atoms_n.into());
        atoms.find_map(|a| (a.kind == super::atom::ATTACKED_LAST_TURN).then_some(a.value))
    }

    /// The [`has_dealt`](crate::enter::has_dealt) bits an [`atom::HAS_DEALT`](super::atom::HAS_DEALT)
    /// test asks for, of all such tests together (CR 120.2a); 0 for a filter without one.
    pub fn has_dealt(&self) -> u16 {
        self.mark_bits(super::atom::HAS_DEALT)
    }

    /// The bits of [`crate::spell::DONE_THIS_TURN`] that its
    /// [`atom::DONE_THIS_TURN`](super::atom::DONE_THIS_TURN) tests ask for together (CR 509.1g); 0 without one.
    pub fn done_this_turn(&self) -> u16 {
        self.mark_bits(super::atom::DONE_THIS_TURN)
    }

    /// The [`atom::combat_history`](super::atom::combat_history) word of its [`atom::COMBAT_HISTORY`](super::atom::COMBAT_HISTORY) test, of
    /// which the compiler gives a filter one at most.
    pub fn combat_history(&self) -> Option<i16> {
        if self.needs & super::needs::MARK == 0 {
            return None;
        }
        let mut atoms = self.atoms.iter().take(self.atoms_n.into());
        atoms.find_map(|a| (a.kind == super::atom::COMBAT_HISTORY).then_some(a.value))
    }

    /// The values of its atoms of `kind`, a kind of mark, together.
    fn mark_bits(&self, kind: u8) -> u16 {
        if self.needs & super::needs::MARK == 0 {
            return 0;
        }
        (self.atoms.iter().take(self.atoms_n.into()))
            .filter(|a| a.kind == kind)
            .fold(0, |m, a| m | a.value as u16)
    }

    /// The kinds of sticker an [`atom::STICKERED`](super::atom::STICKERED) test asks for, of all such tests together
    /// (CR 123.4); 0 for a filter without one.
    pub fn stickers(&self) -> u8 {
        if self.needs & super::needs::MARK == 0 {
            return 0;
        }
        (self.atoms.iter().take(self.atoms_n.into()))
            .filter(|a| a.kind == super::atom::STICKERED)
            .fold(0, |m, a| m | a.value as u8)
    }

    /// Whether some such test is of the last turn `of`.
    pub fn last_attack_of(&self, of: i16) -> bool {
        (self.atoms.iter().take(self.atoms_n.into()))
            .any(|a| a.kind == super::atom::ATTACKED_LAST_TURN && a.value == of)
    }

    /// Whether an atom tests [`atom::PAIRED`](super::atom::PAIRED) (CR 702.95b).
    pub fn reads_pair(&self) -> bool {
        self.needs & super::needs::MARK != 0
            && (self.atoms.iter().take(self.atoms_n.into())).any(|a| a.kind == super::atom::PAIRED)
    }

    /// Whether an atom tests [`atom::WAS_CAST`] (CR 601.2a) or the zone the spell was cast from
    /// ([`Self::reads_cast_from`]): the engine writes where a card spell was cast from for every
    /// card only then ([`crate::rare::WAS_CAST`]).
    pub fn reads_was_cast(&self) -> bool {
        self.reads_cast_from()
            || (self.atoms.iter().take(self.atoms_n.into()))
                .any(|a| a.kind == super::atom::WAS_CAST)
    }

    /// Whether an atom tests [`atom::COUNTERS_PUT`] (CR 122.6): the engine marks each put only
    /// for a program that asks ([`crate::rare::COUNTERS_PUT`]).
    pub fn reads_counters_put(&self) -> bool {
        self.needs & super::needs::MARK != 0
            && (self.atoms.iter().take(self.atoms_n.into()))
                .any(|a| a.kind == super::atom::COUNTERS_PUT)
    }

    /// Whether an atom tests [`atom::DEALT_DAMAGE_TO_PLAYER`] for damage of any
    /// kind (CR 120.3a): the read that needs the `DAMAGE_SEAT_ANY` row written
    /// ([`Self::reads_combat_seats`] is the one with a combat limit).
    pub fn reads_damage_seats_any(&self) -> bool {
        use super::atom::{DEALT_DAMAGE_TO_PLAYER, SEAT_QUALITY, player_damage, seat_quality};
        (self.atoms.iter().take(self.atoms_n.into())).any(|a| {
            a.kind == DEALT_DAMAGE_TO_PLAYER && a.value & player_damage::COMBAT == 0
                || a.kind == SEAT_QUALITY && a.value & seat_quality::WHAT == seat_quality::DAMAGED
        })
    }

    /// Whether an atom asks which players an object dealt combat damage this turn (CR 510.2,
    /// 120.3a). Every read of the `DAMAGE_SEAT` row asks this first and the engine writes the row
    /// only for a program that has such a filter (`Program::reads_combat_seats`), so an atom that is
    /// missing here reads nothing.
    pub fn reads_combat_seats(&self) -> bool {
        use super::atom::{
            DEALT_DAMAGE_TO_PLAYER, DEALT_TO_CONTROLLER, SEAT_QUALITY, player_damage, seat_quality,
        };
        (self.atoms.iter().take(self.atoms_n.into())).any(|a| match a.kind {
            DEALT_TO_CONTROLLER => true,
            DEALT_DAMAGE_TO_PLAYER => a.value & player_damage::COMBAT != 0,
            SEAT_QUALITY => a.value & seat_quality::WHAT == seat_quality::COMBAT_DAMAGED,
            _ => false,
        })
    }

    /// Whether an atom asks which players the source has attacked this turn (CR 508.6): the declaration keeps
    /// them only for a program that asks ([`crate::side::ATTACKED_PLAYERS`]).
    pub fn reads_attacked_players(&self) -> bool {
        use super::atom::{SEAT_QUALITY, seat_quality as q};
        (self.atoms.iter().take(self.atoms_n.into()))
            .any(|a| a.kind == SEAT_QUALITY && a.value & q::WHAT == q::ATTACKED_BY_SOURCE)
    }

    /// Whether an atom tests a per-object this-turn history flag (CR 120.2a,
    /// 120.3, 403.4, 508.6) or another stored fact of the facts word (a designation, whether it
    /// was cast, CR 601.2a): shares [`needs::DEFENDER`](super::needs::DEFENDER).
    pub fn reads_turn_history(&self) -> bool {
        (self.atoms.iter().take(self.atoms_n.into())).any(|a| {
            matches!(
                a.kind,
                super::atom::FACT
                    | super::atom::WAS_CAST
                    | super::atom::WAS_DEALT_DAMAGE_THIS_TURN
                    | super::atom::ATTACKED_THIS_TURN
                    | super::atom::DEALT_DAMAGE_THIS_TURN
                    | super::atom::ACTIVATED_THIS_TURN
            )
        })
    }

    /// Whether an atom tests the graveyard arrival code (CR 400.7, 404.1):
    /// shares [`needs::DEFENDER`](super::needs::DEFENDER); the engine records
    /// the code only for a program that reads it (`Program::reads_arrivals`).
    pub fn reads_arrived(&self) -> bool {
        (self.atoms.iter().take(self.atoms_n.into()))
            .any(|a| a.kind == super::atom::ARRIVED_THIS_TURN)
    }
}
