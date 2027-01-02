//! `gx-prog::touch`: what a condition, a filter or a count looks at, and what a step of a payment
//! changes, in the same words (CR 601.2g, 602.5b, 611.3a).
//!
//! The words are the store facets ([`facet`]) and the zones of the objects they are of. Each kind says what
//! it looks at in its own row: a static ability's condition ([`gate`](crate::static_cond::gate)), a test of a
//! filter ([`atom::ROWS`](crate::filter::atom::ROWS)), a count of this turn ([`tally::ALL`]), a condition or
//! a part of a cost ([`Part`]). Whoever has to know whether a step can change an answer asks
//! [`Touch::meets`] and names no kind. One that nobody has classified looks at everything
//! ([`Touch::ALL`]): the answer is then in doubt beside every step.
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md), "The judge".

use crate::filter::{Filter, atom, cmp};
use crate::op::d02_ir_program_filters::Op;
use crate::op::spec::WRITES;
use crate::op::spec::chars_field::{self as cf, FieldMask};
use crate::op::spec::facet::{self as f, FacetSet};
use crate::op::{Arg, Ctx, Instr, Opcode};
use crate::part::{Does, Part, from};
use crate::spell::{Ability, Cond, Leg, cond, leg, tally};
use crate::spell_legs as legs;
use crate::static_cond::zone_bit as z;

/// What something looks at, or what a step changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Touch {
    /// Store facets, [`PRODUCES`] and [`SIZE`]. Whatever looks at objects has `ZONE` here, and a step that moves
    /// some changes `ZONE` alone: where they went the rest of what they were is gone with them (CR 400.7).
    pub facets: FacetSet,
    /// The zones ([`z`]) that `ZONE` is about: two of them meet only in a zone.
    pub zones: u8,
}

/// No store facet: what a land could produce (CR 106.7), which hangs on its abilities and on what they
/// count.
pub const PRODUCES: FacetSet = 1 << 63;

/// No store facet: a size that an effect works out from what there is in some zone (CR 604.3, 613.4).
pub const SIZE: FacetSet = 1 << 62;

/// No store facet: the life of another player than the one who pays. [`f::LIFE`] is that of the one who pays.
pub const OTHERS_LIFE: FacetSet = 1 << 61;

impl Touch {
    /// Nothing.
    pub const NONE: Self = Self::of(0);
    /// Everything: what a kind looks at that has no row.
    pub const ALL: Self = Self {
        facets: FacetSet::MAX,
        zones: z::ALL,
    };
    /// Damage to a player, which can be dealt in the form of counters (CR 120.3a, 120.3b).
    pub const HURTS: Self = Self::of(f::LIFE | f::DAMAGE | f::SEAT_COUNTERS);
    /// Counters put on an object or removed.
    pub const COUNTS: Self = Self::of(f::COUNTERS | PRODUCES);

    /// `facets` of players, or of objects wherever they are.
    pub const fn of(facets: FacetSet) -> Self {
        Self { facets, zones: 0 }
    }

    /// The objects in `zones`, for which are there.
    pub const fn at(zones: u8) -> Self {
        Self {
            facets: f::ZONE,
            zones,
        }
    }

    /// Both.
    #[must_use]
    pub const fn and(self, o: Self) -> Self {
        Self {
            facets: self.facets | o.facets,
            zones: self.zones | o.zones,
        }
    }

    /// The same without `facets`.
    #[must_use]
    pub const fn but(self, facets: FacetSet) -> Self {
        Self {
            facets: self.facets & !facets,
            zones: if facets & f::ZONE != 0 { 0 } else { self.zones },
        }
    }

    /// What is in both; `ZONE` where they share a zone.
    #[must_use]
    pub const fn both(self, o: Self) -> Self {
        let both = Self {
            facets: self.facets & o.facets,
            zones: self.zones & o.zones,
        };
        if both.facets & f::ZONE == 0 || both.zones == 0 {
            both.but(f::ZONE)
        } else {
            both
        }
    }

    /// Whether a step that changes `o` could change the answer of what looks at `self`.
    pub const fn meets(self, o: Self) -> bool {
        self.both(o).facets != 0
    }

    /// Objects in `zones` leave, for any zone but the battlefield and the stack: which one, an effect can
    /// say (CR 614.1a).
    pub const fn leaves(zones: u8) -> Self {
        let to = z::ALL & !(z::BATTLEFIELD | z::STACK);
        Self::at(zones | to).and(Self::of(PRODUCES | SIZE))
    }

    /// The characteristics `fields` of objects (CR 109.3): each hangs on the effects there are, whose
    /// sources are permanents (CR 611.3a), and a size on counters and on all that an effect may count for
    /// it (CR 613.4; [`count`](crate::count)). No size counts mana or uses of an ability, and an effect that
    /// reads what is tapped is known by itself (`gx_view::ce::tap_scoped`).
    const fn of_chars(fields: FieldMask) -> Self {
        if fields & cf::CHARS_PT != 0 {
            Self::ALL.but(f::TAPPED | f::ACT_LOG | f::POOL | f::STACK)
        } else if fields != 0 {
            Self::at(z::BATTLEFIELD)
        } else {
            Self::NONE
        }
    }
}

impl Filter {
    /// What says which objects in `zones` pass (CR 109.3, 611.3a).
    pub fn touch(&self, zones: u8) -> Touch {
        // Of the source, a permanent: whose it is, what it is attached to.
        let own = if self.ctx_reads != 0 {
            z::BATTLEFIELD
        } else {
            0
        };
        let mut t = Touch::at(zones | own)
            .and(Touch::of(self.self_reads | self.ctx_reads))
            .and(Touch::of_chars(self.chars_reads));
        for a in self.atoms.iter().take(usize::from(self.atoms_n)) {
            t = t.and(atom::row(a.kind).turn);
            // A number that is worked out as it is compared.
            if a.cmp & cmp::OPND_MASK != 0 {
                t = t.and(Touch::of_chars(cf::CHARS_PT));
            }
        }
        t
    }

    /// Whether a step that changes `does` could change if an object that stays where it is passes.
    pub fn moved_by(&self, does: Touch) -> bool {
        self.touch(0).but(f::ZONE).meets(does)
    }

    /// Whether what it tests of an object is of that object alone, whatever becomes of the others: no
    /// size, which effects work out from the board, and nothing it is attached to (CR 301.5, 613.4).
    pub fn of_itself(&self) -> bool {
        let t = self.touch(z::BATTLEFIELD);
        t.zones == z::BATTLEFIELD && t.facets & (f::ATTACH | SIZE) == 0
    }
}

impl Cond {
    /// What a condition that is asked as the game stands looks at (CR 611.3a): only a count of permanents says so.
    pub fn touch(&self) -> Touch {
        match self.kind {
            cond::COUNT => self.filter.touch(z::BATTLEFIELD),
            _ => Touch::ALL,
        }
    }
}

impl Leg {
    /// What the condition of an ability looks at (CR 602.5b): the objects its row counts ([`Part::from`])
    /// that pass its filter, or the one number of a player that its mode asks for. A part that is no
    /// condition looks at everything.
    pub fn touch(&self) -> Touch {
        let part = self.part();
        let count = self.filter.touch(zones(part.from));
        let has = |m| self.n & m != 0;
        match self.kind {
            _ if part.does != Does::Test => Touch::ALL,
            leg::REQUIRES_CONTROL => self.of_mode(),
            legs::REQUIRES_OPPONENT if has(legs::OPP_POISON) => Touch::of(f::SEAT_COUNTERS),
            legs::REQUIRES_OPPONENT if !has(legs::OPP_MORE) => self.of_mode(),
            legs::COULD_PRODUCE => count.but(f::ZONE).and(Touch::of(PRODUCES)),
            legs::REQUIRES_POWERS | legs::REQUIRES_YARD if has(legs::AMONG) => {
                let exile = if self.filter.exiled_with().is_some() {
                    z::EXILE
                } else {
                    0
                };
                count
                    .and(Touch::at(exile))
                    .and(Touch::of_chars(cf::CHARS_COLORS))
            }
            _ if legs::adds_loyalty(self) => count.and(Touch::of(f::COUNTERS)),
            legs::REQUIRES_POWERS if has(legs::DIFF_NAMES | legs::DIFF_COLOURS) => count,
            legs::REQUIRES_POWERS | legs::REQUIRES_POWER_SUM => {
                count.and(Touch::of_chars(cf::CHARS_PT))
            }
            _ => count,
        }
    }

    /// Whether it is a condition on the source of the ability and on no other object.
    pub fn of_source(&self) -> bool {
        self.kind == leg::REQUIRES_CONTROL
            && self.n == leg::SOURCE_MATCHES
            && self.filter.of_itself()
    }

    /// [`Self::touch`] of a [`leg::REQUIRES_CONTROL`], its mode bits read in the order of the test itself.
    fn of_mode(&self) -> Touch {
        let has = |m| self.n & m != 0;
        let mode = |m| !has(legs::FEWER) && has(m);
        if has(leg::LIFE_ABOVE_START) {
            Touch::of(f::LIFE)
        } else if self.n == leg::YOUR_TURN | legs::NOT_CONTROLLER {
            // Whose the source is, not whose turn: what gives control of it can end (CR 611.3a).
            Touch::of_chars(cf::CHARS_CONTROLLER)
        } else if has(leg::YOUR_TURN) {
            Touch::NONE
        } else if has(leg::CARDS_IN) {
            self.filter.touch(match () {
                () if has(legs::IN_EXILE) => z::EXILE,
                () if has(leg::IN_HAND) => z::HAND,
                () => z::GRAVEYARD,
            })
        } else if mode(tally::ACT_HISTORY) {
            let all = tally::asked(self).map(|(id, ..)| tally::touch(id));
            all.reduce(Touch::and).unwrap_or(Touch::ALL)
        } else if mode(leg::MAX_SPEED) {
            Touch::of(f::DESIGNATION)
        } else if mode(leg::SOURCE_MATCHES) && has(leg::HOST_UNTAPPED) {
            Touch::at(z::BATTLEFIELD).and(Touch::of(f::TAPPED | f::ATTACH))
        } else {
            self.filter.touch(z::BATTLEFIELD)
        }
    }
}

impl Part {
    /// What paying it changes.
    pub const fn changes(self) -> Touch {
        match self.does {
            Does::Unknown => Touch::ALL,
            Does::Nothing | Does::Test | Does::Mana | Does::Show => Touch::NONE,
            Does::Mark | Does::Exert => Touch::of(f::ACT_LOG),
            Does::Life => Touch::of(f::LIFE),
            Does::Energy => Touch::of(f::SEAT_COUNTERS),
            Does::Put if matches!(self.takes, crate::part::Takes::Nobody) => {
                Touch::of(f::SEAT_COUNTERS)
            }
            Does::Tap | Does::Untap => Touch::of(f::TAPPED),
            Does::Unattach => Touch::of(f::ATTACH),
            Does::Loyalty | Does::Put | Does::Take => Touch::COUNTS,
            Does::Give => Touch::leaves(zones(self.from)),
        }
    }
}

/// What the events of an op may write where a payment can hold what it does ([`Op::changes`]).
const HELD: FacetSet = f::CONTROL
    | f::RNG
    | f::POOL
    | f::TAPPED
    | f::LIFE
    | f::LIFE_TALLY
    | f::COUNTERS
    | f::SEAT_COUNTERS
    | f::TIMESTAMP;

impl Op {
    /// What it changes in the effect of a mana ability, by the events it may emit
    /// ([`OpInfo::emits`](crate::op::OpInfo)): mana, life, counters. `None`: more than a payment holds, an
    /// object that moves or an effect that begins, say.
    pub fn changes(&self) -> Option<Touch> {
        let whose = if self.is_own() {
            Touch::NONE
        } else {
            Touch::of(OTHERS_LIFE)
        };
        // No mana ability has a target (CR 605.1a): its damage is to a player.
        if self.is(Opcode::DealDamage) {
            return Some(Touch::HURTS.and(whose));
        }
        let op = u8::try_from(self.code()).ok().and_then(Opcode::from_u8)?;
        let (mut left, mut writes) = (op.info().emits, 0);
        while left != 0 {
            writes |= WRITES.get(left.trailing_zeros() as usize)?;
            left &= left - 1;
        }
        let lands = if writes & f::COUNTERS != 0 {
            Touch::COUNTS
        } else {
            Touch::NONE
        };
        let life = if writes & f::LIFE != 0 {
            whose
        } else {
            Touch::NONE
        };
        (writes & !HELD == 0).then_some(lands.and(life).and(Touch::of(writes & !f::CONTROL)))
    }

    /// Whether it names the player of the ability as the one whom it gives something or takes something from.
    fn is_own(&self) -> bool {
        let to = usize::from(self.is(Opcode::DealDamage));
        Instr::decode(*self).is_ok_and(|i| i.args.get(to) == Some(&Arg::Ctx(Ctx::Controller)))
    }
}

impl Ability<'_> {
    /// What the effect of a mana ability changes beside its mana (CR 605.3b).
    pub fn does(&self) -> Touch {
        let ops = self.effect.ops.iter();
        ops.fold(Touch::NONE, |t, op| {
            t.and(op.changes().unwrap_or(Touch::ALL))
        })
    }

    /// What a mana ability changes beside its `{T}` and its mana, from its first cost part paid to the end
    /// of its effect (CR 602.2b, 605.3b).
    pub fn changes(&self) -> Touch {
        let costs = self.costs.iter().map(|l| l.part().changes());
        costs.fold(self.does(), Touch::and)
    }
}

/// The zones of a part's row ([`from`]).
const fn zones(of: u8) -> u8 {
    let mut zones = 0;
    if of & from::FIELD != 0 {
        zones |= z::BATTLEFIELD;
    }
    if of & from::HAND != 0 {
        zones |= z::HAND;
    }
    if of & from::YARD != 0 {
        zones |= z::GRAVEYARD;
    }
    if of & from::WARPED != 0 {
        zones |= z::EXILE;
    }
    zones
}
