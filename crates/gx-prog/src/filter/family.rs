//! `gx-prog::filter::family`: the keyword-family atom's reads (CR 702.51a), and
//! the other `reads_*` tests moved out of `filter.rs`.
//! Its own file so `filter.rs` keeps room (under 750 lines).

use super::{Filter, atom, needs};

/// The byte that holds the families `bits`: bit `k` stands for `k` and for `k + 8`.
const fn fold(bits: u16) -> u8 {
    (bits | bits >> 8) as u8
}

/// Whether a candidate whose [`Candidate::family`](super::Candidate::family) is `byte` passes a
/// family atom of mask `value`.
pub(super) const fn holds(byte: u8, value: i16) -> bool {
    match word_of(value) {
        Some(_) => byte & HAS_WORD != 0,
        None => byte & fold(value as u16) != 0,
    }
}

/// The bit of a candidate's byte that says it has the one word its filter asks for. It is
/// kicker's too: the compiler refuses a filter that asks for both.
const HAS_WORD: u8 = atom::family::KICKER;

/// The word ([`atom::family::word`]) a family atom of value `value` asks for.
const fn word_of(value: i16) -> Option<u8> {
    let v = value as u16;
    if v & atom::family::WORD != 0 {
        Some((v & !atom::family::WORD) as u8)
    } else {
        None
    }
}

impl Filter {
    /// The families this filter asks for ([`atom::family`]).
    pub fn asked_families(&self) -> u16 {
        let atoms = self.atoms.iter().take(usize::from(self.atoms_n));
        (atoms.filter(|a| a.kind == atom::FAMILY && word_of(a.value).is_none()))
            .fold(0, |m, a| m | a.value as u16)
    }

    /// The words this filter asks for ([`atom::family::word`]), a bit for each; a value that is no word has none.
    pub fn asked_words(&self) -> u16 {
        let atoms = self.atoms.iter().take(usize::from(self.atoms_n));
        (atoms.filter(|a| a.kind == atom::FAMILY))
            .filter_map(|a| 1_u16.checked_shl(word_of(a.value)?.into()))
            .fold(0, |m, w| m | w)
    }

    /// The words `has` as [`Candidate::family`](super::Candidate::family) holds them for this
    /// filter, which asks for one at most.
    pub fn word_byte(&self, has: u16) -> u8 {
        if has & self.asked_words() != 0 {
            HAS_WORD
        } else {
            0
        }
    }

    /// The families `has` as [`Candidate::family`](super::Candidate::family) holds them for this
    /// filter: those it asks for. The compiler refuses one that asks for `k` and `k + 8`.
    pub fn family_byte(&self, has: u16) -> u8 {
        fold(has & self.asked_families())
    }

    /// Whether an atom tests a keyword family of the candidate's face, so
    /// [`Candidate::family`](super::Candidate::family) must be filled: the atom
    /// shares the printed kinds' need, so a site that fills those fills both.
    pub fn reads_family(&self) -> bool {
        self.reads_printed()
            && self
                .atoms
                .iter()
                .take(usize::from(self.atoms_n))
                .any(|a| a.kind == atom::FAMILY)
    }

    /// Whether an atom tests the kinds of ability of the candidate ([`atom::PRINTED`]), beside its
    /// keyword families: the two share a need bit, and a site may fill only the families.
    pub fn reads_abilities_printed(&self) -> bool {
        self.reads_printed()
            && (self.atoms.iter().take(usize::from(self.atoms_n))).any(|a| a.kind == atom::PRINTED)
    }

    /// Whether an atom tests the abilities the candidate has now ([`atom::printed::NOW`]), so
    /// [`Candidate::printed`](super::Candidate::printed) must hold them (CR 113.10, 613.1f).
    pub fn reads_abilities_now(&self) -> bool {
        self.reads_printed()
            && (self.atoms.iter().take(usize::from(self.atoms_n)))
                .any(|a| a.kind == atom::PRINTED && a.value as u8 & atom::printed::NOW != 0)
    }

    /// Whether an atom tests the candidate's base power or toughness, so
    /// [`Candidate::base_size`](super::Candidate::base_size) must be filled (CR 208.4b;
    /// [`crate::rare::BASE_SIZE`]).
    pub fn reads_base_size(&self) -> bool {
        use atom::{BASE_POWER, BASE_TOUGHNESS, POWER_OVER_BASE};
        self.reads_printed()
            && (self.atoms.iter().take(usize::from(self.atoms_n)))
                .any(|a| matches!(a.kind, BASE_POWER | BASE_TOUGHNESS | POWER_OVER_BASE))
    }

    /// Whether an atom tests the object the source is attached to now, so
    /// [`FilterCx::attached`] must be filled (CR 301.5, 303.4): one bit test.
    pub const fn reads_attached(&self) -> bool {
        self.needs & needs::ATTACHED != 0
    }

    /// Whether this filter asks only what is attached to the source, by subtype, card type and who
    /// controls it, so that one number answers it once the source has left (CR 608.2h). `same`: the
    /// one who asks controlled the source as it left.
    pub fn counts_attached(&self, same: bool) -> bool {
        use atom::{ATTACHED_TO_SOURCE, SUBTYPE, SUBTYPE_IN};
        let mut atoms = self.atoms.iter().take(usize::from(self.atoms_n));
        self.reads_attached()
            && self.ops_n == 0
            && atoms.all(|a| matches!(a.kind, ATTACHED_TO_SOURCE | SUBTYPE | SUBTYPE_IN))
            && (same || self.clauses.iter().all(|c| c.patch == super::patch::NONE))
    }

    /// Whether an atom tests the new object the source became in its public
    /// destination zone, so [`FilterCx::source_card`] must be filled
    /// (CR 400.7e, 603.6): one bit test.
    pub const fn reads_source_card(&self) -> bool {
        self.needs & needs::SOURCE_CARD != 0
    }

    /// Whether an atom compares names with an earlier target, so
    /// [`FilterCx::names`](super::FilterCx::names) must be filled (CR 201.2a).
    pub fn reads_name(&self) -> bool {
        self.atoms
            .iter()
            .take(usize::from(self.atoms_n))
            .any(|a| a.kind == atom::SHARES_NAME)
    }

    /// Whether an atom compares a colour or card type with an earlier target, so
    /// [`FilterCx::sigs`](super::FilterCx::sigs) must be filled (CR 105.2, 205.2a).
    pub fn reads_shared(&self) -> bool {
        self.atoms.iter().take(usize::from(self.atoms_n)).any(|a| {
            matches!(
                a.kind,
                atom::SHARES_COLOUR | atom::SHARES_TYPE | atom::ALIKE
            )
        })
    }

    /// The atom that says what the two targets of a word have in common ([`atom::ALIKE`]).
    pub fn alike(&self) -> Option<&super::Atom> {
        (self.atoms.iter().take(usize::from(self.atoms_n))).find(|a| a.kind == atom::ALIKE)
    }

    /// The atom that sets the second of two targets against the first: what they have in common
    /// ([`Self::alike`]), or "controlled by different players" (CR 601.2c), or "controlled by the
    /// same player" when the target is a permanent (`battlefield`, CR 108.4a: a card in another
    /// zone has no controller). It is a rule of both, so both are illegal while they break it
    /// (CR 608.2b).
    pub fn pair_rule(&self, battlefield: bool) -> Option<&super::Atom> {
        let ctl = |a: &&super::Atom| {
            a.kind == atom::CONTROLLER_TARGET_PLAYER
                && (a.cmp == super::cmp::NE || a.cmp == super::cmp::EQ && battlefield)
                && a.value & atom::OF_OBJECT != 0
        };
        self.alike()
            .or_else(|| self.atoms.iter().take(usize::from(self.atoms_n)).find(ctl))
    }

    /// Whether the two targets of a word must share a creature type (CR 205.3m, 601.2c).
    pub fn shares_creature_type(&self) -> bool {
        self.alike()
            .is_some_and(|a| a.cmp == super::cmp::EQ && a.value & atom::OF_CREATURE_TYPE != 0)
    }

    /// Whether a target player is set against the one the event names
    /// ([`atom::seat_quality::EVENT`]).
    pub fn asks_event_seat(&self) -> bool {
        (self.atoms.iter().take(usize::from(self.atoms_n)))
            .any(|a| a.kind == atom::SEAT_QUALITY && a.value & atom::seat_quality::EVENT != 0)
    }

    /// The filter one player's objects are counted by for [`atom::SEAT_QUALITY`]: this one
    /// without what it asks of the player.
    pub fn counted_by(&self) -> Self {
        let mut f = *self;
        f.atoms_n = 0;
        for a in self.atoms.iter().take(usize::from(self.atoms_n)) {
            if !matches!(a.kind, atom::SEAT_QUALITY | atom::TARGET_REF)
                && let Some(to) = f.atoms.get_mut(usize::from(f.atoms_n))
            {
                *to = *a;
                f.atoms_n += 1;
            }
        }
        f.with_reads()
    }

    /// Whether an atom reads the controller of a target that is an object
    /// ([`atom::OF_OBJECT`], CR 109.4, 608.2h).
    pub fn reads_target_controller(&self) -> bool {
        self.atoms
            .iter()
            .take(usize::from(self.atoms_n))
            .any(|a| a.kind == atom::CONTROLLER_TARGET_PLAYER && a.value & atom::OF_OBJECT != 0)
    }

    /// Whether an atom reads what the triggering event's object became
    /// ([`atom::BECAME`], CR 400.7e).
    pub fn reads_event_became(&self) -> bool {
        self.atoms
            .iter()
            .take(usize::from(self.atoms_n))
            .any(|a| a.kind == atom::EVENT_OBJECT && a.value == atom::BECAME)
    }

    /// Whether an atom reads whom the triggering event's object attacks
    /// ([`atom::OF_EVENT_OBJECT`], CR 508.5).
    pub fn reads_event_defending(&self) -> bool {
        self.atoms
            .iter()
            .take(usize::from(self.atoms_n))
            .any(|a| a.kind == atom::DEFENDING_PLAYER && a.value == atom::OF_EVENT_OBJECT)
    }

    /// Whether an atom reads the source's host ([`atom::HOST_REF`]), so
    /// [`FilterCx::host`](super::FilterCx::host) must be filled (CR 608.2h).
    pub fn reads_host_ref(&self) -> bool {
        self.atoms
            .iter()
            .take(usize::from(self.atoms_n))
            .any(|a| a.kind == atom::HOST_REF && a.value < super::host_ref::SHARES_SET)
    }

    /// Whether an atom reads the object the triggering event is about by its creature
    /// types or its name, so [`FilterCx::event_ref`](super::FilterCx::event_ref) must be filled (CR 603.2, 608.2h).
    pub fn reads_event_ref(&self) -> bool {
        use super::host_ref::{SHARES_EVENT_CREATURE_TYPE, SHARES_EVENT_NAME, of, shared};
        self.atoms.iter().take(usize::from(self.atoms_n)).any(|a| {
            a.kind == atom::HOST_REF
                && (matches!(a.value, SHARES_EVENT_CREATURE_TYPE | SHARES_EVENT_NAME)
                    || shared(a.value).is_some_and(|(_, o)| o == of::EVENT))
        })
    }

    /// The set the candidate is compared with ([`operand::kind::SET`]; CR 109.3), so its answer
    /// ([`atom::worn::SHARES_SET`]) must be filled. The compiler gives a filter one at most.
    ///
    /// [`operand::kind::SET`]: super::operand::kind::SET
    #[inline]
    pub fn shared_sets(&self) -> impl Iterator<Item = &super::Operand> {
        let ops = self.ops.iter().take(usize::from(self.ops_n));
        ops.filter(|o| o.kind == super::operand::kind::SET)
    }

    /// Whether one of [`shared_sets`](Self::shared_sets) is the cards exiled with the source.
    pub fn shares_with_linked(&self) -> bool {
        let mut sets = self.shared_sets();
        sets.any(|o| o.reg == super::operand::kind::LINKED)
    }

    /// The routine register whose object an atom compares with ([`host_ref::of::REGISTER`]), so
    /// [`FilterCx::event_ref`](super::FilterCx::event_ref) must be filled from it (CR 608.2c).
    /// The compiler gives a filter one such object, and no event's beside it.
    ///
    /// [`host_ref::of::REGISTER`]: super::host_ref::of::REGISTER
    pub fn held_register(&self) -> Option<usize> {
        use super::host_ref::{of, shared};
        let of = |a: &super::Atom| match shared(a.value) {
            Some((_, o)) if a.kind == atom::HOST_REF => o.checked_sub(of::REGISTER),
            _ => None,
        };
        let atoms = self.atoms.iter().take(usize::from(self.atoms_n));
        atoms.filter_map(of).next().map(usize::from)
    }

    /// Whether an atom reads the ability's source (its creature types or shared property), so
    /// [`FilterCx::source_ref`](super::FilterCx::source_ref) must be filled (CR 105.2, 205.3m, 608.2h).
    pub fn reads_source_ref(&self) -> bool {
        use super::host_ref::{SHARES_SOURCE_CREATURE_TYPE, of, shared};
        self.atoms.iter().take(usize::from(self.atoms_n)).any(|a| {
            a.kind == atom::HOST_REF
                && (a.value == SHARES_SOURCE_CREATURE_TYPE
                    || shared(a.value).is_some_and(|(_, o)| o == of::SOURCE))
        })
    }

    /// The [`atom::colour_among`] set an atom reads, so [`FilterCx::common_colours`](super::FilterCx::common_colours)
    /// must be filled (CR 105.1).
    pub fn common_colour_set(&self) -> Option<i16> {
        self.atoms
            .iter()
            .take(usize::from(self.atoms_n))
            .find(|a| a.kind == atom::COMMON_COLOUR)
            .map(|a| a.value)
    }

    /// Whether an atom tests the source's meld partner, so
    /// [`FilterCx::meld_name`](super::FilterCx::meld_name) must be filled
    /// (CR 701.42b).
    pub fn reads_meld_partner(&self) -> bool {
        self.atoms
            .iter()
            .take(usize::from(self.atoms_n))
            .any(|a| a.kind == atom::MELD_PARTNER)
    }

    /// Whether an atom tests the card name chosen for the source (CR 201.4, 607.2d).
    pub fn reads_chosen_name(&self) -> bool {
        self.atoms
            .iter()
            .take(usize::from(self.atoms_n))
            .any(super::Atom::is_chosen_name)
    }

    /// Whether an atom tests the source's own name, so
    /// [`FilterCx::source_name`](super::FilterCx::source_name) must be filled
    /// (CR 201.2a, 201.5).
    pub fn reads_source_name(&self) -> bool {
        self.atoms
            .iter()
            .take(usize::from(self.atoms_n))
            .any(|a| a.kind == atom::SOURCE_NAME && a.value != atom::NAME_CHOSEN)
    }
}
