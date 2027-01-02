//! `gx-prog::filter::operand`: the value an atom compares against besides its
//! constant (design-filters section 2). A filter holds two [`Operand`]s; an atom
//! whose code carries [`cmp::OPND0`](super::cmp::OPND0) or
//! [`cmp::OPND1`](super::cmp::OPND1) reads the matching one's value from the
//! [`FilterCx`](super::FilterCx), which the site fills once before it scans
//! candidates: the value never depends on the candidate.

/// What an [`Operand`] names; the site that fills the context evaluates it.
pub mod kind {
    /// No operand (an unused slot).
    pub const NONE: u8 = 0;
    /// The announced X (CR 107.3a, 601.2b).
    pub const X: u8 = 1;
    /// Routine register `reg`, filled at the op from the frame (CR 608.2h).
    pub const REG: u8 = 2;
    /// A count of objects; `arg` is the packed count of `gx-compile::count`.
    pub const COUNT: u8 = 3;
    /// A property (`prop`, an `atom::POWER`, `TOUGHNESS` or `MANA_VALUE`) of
    /// reference `reg`: 0 the source, 1 + i target i, 9 the object the
    /// source is attached to.
    pub const PROP_OF: u8 = 4;
    /// A life total: `arg` 0 the controller ("you"), 1 + i target player i.
    pub const LIFE: u8 = 5;
    /// The greatest `prop` over the packed set `arg` on the battlefield.
    pub const MOST: u8 = 6;
    /// The total `prop` over the resolving or pending trigger's event group.
    pub const SUM_GROUP: u8 = 7;
    /// The controller's this-turn tally whose id is `arg` (CR 500.4, 608.2h):
    /// life gained or lost this turn.
    pub const TALLY: u8 = 8;
    /// Mana spent to cast the scan's source, by the [`mana_spent`](crate::filter::mana_spent)
    /// query code in `arg` (CR 601.2h, 105.4).
    pub const MANA_SPENT: u8 = 9;
    /// Counters on the scan's source of kind `arg` (`atom::ANY_COUNTER` for
    /// every kind, CR 122.1, 608.2h); with `reg` [`YOU`], counters on its controller of the
    /// seat kind `arg`.
    pub const COUNTERS_OF: u8 = 10;
    /// The amount of the event that triggered the ability whose target this is, "that much"
    /// (CR 603.2, 608.2h), as its stack object keeps it.
    pub const EVENT_AMOUNT: u8 = 11;
    /// A set, not a number: the objects the packed count `arg` and `ext` names, which each candidate
    /// is compared with by its property `prop` ([`share`](crate::filter::host_ref::share)). Read
    /// by the [`SHARES_SET`](crate::filter::host_ref::SHARES_SET) atom. With `reg` [`OTHERS`] the
    /// candidate is not compared with itself.
    pub const SET: u8 = 12;
    /// What the scan's source chose as it entered: the value of kind `arg` of
    /// [`chosen`](crate::chosen) (CR 607.2d); one that chose nothing has none, and its atom fails.
    pub const CHOSEN: u8 = 13;
    /// The `reg` of a [`PROP_OF`] that is the object the source is attached to (CR 301.5, 303.4): no target's, whose
    /// places end at [`MAX_TARGET_REFS`](crate::filter::MAX_TARGET_REFS).
    pub const HOST: u8 = 9;
    /// The `reg` of an [`EVENT_AMOUNT`] that is the X its source was cast with (CR 107.3m).
    pub const CAST_X: u8 = 1;
    /// The `reg` of a [`SET`] that leaves the candidate itself out: "another" of the set.
    pub const OTHERS: u8 = 1;
    /// The `reg` of a [`SET`] that is the cards exiled with the ability's source: `arg` is their link
    /// ([`set_arg`](crate::count::set_arg); CR 607.2a).
    pub const LINKED: u8 = 2;
    /// The `reg` of a [`COUNTERS_OF`] that reads the scan's controller, not its source.
    pub const YOU: u8 = 1;
}

/// One value operand of a filter: a [`kind`], and what the kind reads.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Operand {
    /// A [`kind`].
    pub kind: u8,
    /// The property a `PROP_OF`, `MOST` or `SUM_GROUP` operand reads.
    pub prop: u8,
    /// A register, or the reference of a `PROP_OF` operand.
    pub reg: u8,
    /// The packed argument of a `COUNT`, `LIFE` or `MOST` operand.
    pub arg: u64,
    /// The second flag word of a `COUNT` operand ([`crate::count`]'s `EXT_*`).
    pub ext: u16,
}

const _: () = assert!(core::mem::size_of::<Operand>() == 16);
const _: () = assert!(crate::filter::MAX_TARGET_REFS < kind::HOST as usize);

impl Operand {
    /// The unused slot.
    pub const NONE: Operand = Operand {
        kind: kind::NONE,
        prop: 0,
        reg: 0,
        arg: 0,
        ext: 0,
    };

    /// Whether the operand is a value the site must evaluate into the
    /// context (any kind but `NONE` and the announced X).
    pub const fn is_computed(&self) -> bool {
        !matches!(self.kind, kind::NONE | kind::X)
    }

    /// The earlier target whose property the operand is ("with power less than or equal to that
    /// creature's power"; CR 115.3, 601.2c): it is set with that target, not with the other operands.
    pub const fn of_target(&self) -> Option<u8> {
        if self.kind == kind::PROP_OF && self.reg != 0 && self.reg != kind::HOST {
            Some(self.reg - 1)
        } else {
            None
        }
    }

    /// Whether it is a property of the object the source is attached to (CR 301.5, 303.4).
    pub const fn of_host(&self) -> bool {
        self.kind == kind::PROP_OF && self.reg == kind::HOST
    }
}

impl super::Filter {
    /// The earlier targets its atoms ([`Atom::earlier`](super::Atom::earlier)) and operands
    /// ([`Operand::of_target`]) name, a bit for each place (CR 115.3).
    pub fn target_places(&self) -> u8 {
        let ops = self.ops.iter().take(usize::from(self.ops_n));
        (self.atoms.iter().take(usize::from(self.atoms_n)))
            .filter_map(super::Atom::earlier)
            .chain(ops.filter_map(Operand::of_target))
            .fold(0, |m, i| m | 1 << (i & 7))
    }

    /// Whether an operand reads the mana spent to cast the source
    /// (`Program::has_mana_spent`: the spend must be recorded, CR 601.2h).
    pub fn reads_mana_spent(&self) -> bool {
        self.ops
            .iter()
            .take(usize::from(self.ops_n))
            .any(|o| o.kind == kind::MANA_SPENT)
    }

    /// Whether an operand is the total over the triggering event's group
    /// (CR 603.2c): it is read from the stack object holding the group, so a
    /// pending trigger cannot test it.
    pub fn reads_group_sum(&self) -> bool {
        self.ops
            .iter()
            .take(usize::from(self.ops_n))
            .any(|o| o.kind == kind::SUM_GROUP)
    }

    /// The this-turn tallies its operands read ([`kind::TALLY`], CR 500.4).
    pub fn tallies(&self) -> impl Iterator<Item = u16> + '_ {
        (self.ops.iter().take(usize::from(self.ops_n)))
            .filter(|o| o.kind == kind::TALLY)
            .map(|o| o.arg as u16)
    }

    /// Whether an operand is the triggering event's amount (CR 603.2): read from the stack
    /// object too, so a pending trigger cannot test it.
    pub fn reads_event_amount(&self) -> bool {
        self.ops
            .iter()
            .take(usize::from(self.ops_n))
            .any(|o| o.kind == kind::EVENT_AMOUNT)
    }

    /// Whether an operand is the X the source was cast with ([`kind::CAST_X`]).
    pub fn reads_cast_x(&self) -> bool {
        (self.ops.iter().take(usize::from(self.ops_n)))
            .any(|o| o.kind == kind::EVENT_AMOUNT && o.reg == kind::CAST_X)
    }
}
