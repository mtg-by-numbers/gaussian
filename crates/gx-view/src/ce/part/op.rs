//! Layer part records and static ability descriptors read from [`super::Program`].

/// What a layer part does to an object's working characteristics.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    /// Layer 2: the controller becomes `arg` (a seat), or the effect's
    /// controller when `arg` is [`Part::EFFECT_CONTROLLER`].
    Control,
    /// Layer 4: add the card types in `arg`'s low 16 bits and the supertypes
    /// in bits 16..24.
    AddTypes,
    /// Layer 4: the card types become `arg`'s low 16 bits.
    SetTypes,
    /// Layer 4: remove the card types in `arg`'s low 16 bits and the supertypes
    /// in bits 16..24 (CR 205.1a, 205.4b).
    RemoveTypes,
    /// Layer 4: add the subtype ids packed in `arg`, 16 bits each, 0 an
    /// empty cell (CR 613.1d, 205.3).
    AddSubtypes,
    /// Layer 4: remove the subtype ids packed in `arg`.
    RemoveSubtypes,
    /// Layer 4: the subtypes become the ids packed in `arg` (CR 205.1a).
    SetSubtypes,
    /// Layer 5: add the colours in `arg`, or the source's chosen colour when
    /// `arg` is [`Part::CHOSEN_COLOUR`] (CR 105.3, 607.2d, 613.1e).
    AddColors,
    /// Layer 5: the colours become `arg`, or the source's chosen colour when
    /// `arg` is [`Part::CHOSEN_COLOUR`] (CR 105.3, 607.2d, 613.1e).
    SetColors,
    /// Layer 6: gain the keywords in `arg` (48 bits).
    AddKeywords,
    /// Layer 6: lose the keywords in `arg`.
    RemoveKeywords,
    /// Layer 6: lose all abilities (statics too, CR 613.6).
    RemoveAll,
    /// Layers 7a, 7b: power and toughness become `p`, `t`.
    SetPt,
    /// Layer 7c: power and toughness change by `p`, `t`.
    ModPt,
    /// Layer 7d: switch power and toughness.
    Switch,
    /// Rules effects (CR 613.11): the rule bits in `arg`'s low four bits
    /// (`ch_flag::CANT_ATTACK` and the others, shifted down by four).
    Rule,
    /// Layer 1a: the copiable values become the `CopyVal` in the record's
    /// `regs` (`regs[0]` the card, `regs[1]` face | patch << 8; CR 707.2,
    /// 613.2a). A face-down member keeps its profile (708.10).
    Copy,
    /// Layer 4: the creature types become the ids packed in `arg`; the
    /// other subtypes stay (CR 205.3m), told by [`super::Program::subtype_types`].
    SetCreatureSubtypes,
    /// Layer 4: removes only land subtypes, leaving creature/artifact/enchantment subtypes (CR 205.3i, 305.7).
    ClearLandSubtypes,
    /// Layer 7b: base power becomes `p` (CR 613.4b).
    SetPower,
    /// Layer 7b: base toughness becomes `t` (CR 613.4b).
    SetToughness,
    /// Layer 7c: P/T change by `p*n, t*n` for the objects matching `arg` (see
    /// [`Op::SetPtCount`] for its bits; CR 613.4c). Under [`COUNT_CMDR_MV`],
    /// `n` is the greatest mana value among the effect controller's commanders
    /// in whatever zone they are (CR 202.3, 903.3, 903.3e).
    ModPtCount,
    /// Layer 7a, a characteristic-defining ability (CR 604.3, 613.4a): power
    /// and toughness become `p*n` and `t*n`, where `n` is counted as `arg`
    /// says: low 16 bits card types (0 any, matching any of its bits, CR
    /// 205.2a), bits 16..18 the relation (0 any, 1 you, 2 opponent) of the
    /// counted object's controller, or of its owner when the count reads
    /// graveyards (CR 604.3), bit 18 [`COUNT_HAND`]: `n` is instead the
    /// number of cards in the effect controller's hand ([`COUNT_HAND_HOST`]:
    /// the hand of its attached object's controller), bit 19 [`COUNT_YARD`]:
    /// the counted cards are in graveyards, bit 20 [`COUNT_PLUS_YARD`]: both
    /// battlefield permanents and graveyard cards, bits 32..48 a subtype id
    /// the counted objects must have (0 none), bit 23 [`COUNT_UNTAPPED`]: they
    /// must be untapped, bit 24 [`COUNT_OTHER_SOURCE`] or bit 25
    /// [`COUNT_OTHER_ATTACHED`]: one of them is skipped, bits 26..32 a keyword
    /// bit index + 1 one of them must have (0 none) and bits 48..64 card
    /// types one of them must have none of (0 none).
    SetPtCount,
    /// Layer 4: add the creature type the source chose as it entered to each
    /// member (`arg` unused; CR 613.1d, 205.3, 607.2). The source's mark is
    /// read from the store each walk ([`crate::chars::chosen`]); a source with
    /// no mark adds nothing.
    AddChosenType,
    /// Layer 7c: power and toughness each become twice their value as the walk
    /// has them so far (CR 613.4c, 613.8b).
    Double,
    /// Layer 6: the member is granted the triggered ability whose effect
    /// routine is `arg` (CR 113.10, 613.1f). The routine is served by
    /// [`super::Program::trigger_by_routine`] and never by the granting
    /// card's own [`trigger`](super::Program::trigger), so only the member
    /// fires it (CR 603.3a); [`crate::chars`] records it in the walk and
    /// [`crate::trig_index`] lists it with the member as source.
    GrantTrigger,
    /// Layer 6: the member is granted the activated ability whose effect
    /// routine is `arg` (CR 113.10, 113.10a, 613.1f). The routine is served by
    /// [`super::Program::ability_by_routine`] and never by the granting card's
    /// own [`ability`](super::Program::ability), so only the member's
    /// controller activates it (CR 602.2); [`crate::chars`] records it in the
    /// same chain as a granted trigger, and [`crate::act_sets`] indexes it
    /// after the member's printed abilities.
    GrantActivated,
    /// Layer 6: granted static ability served by `Program::granted_static` and
    /// `Program::part` (CR 113.10, 613.1f), added as walk-made entries in `Scratch.walk_made`.
    GrantStatic,
    /// Layer 6: the member is granted every activated ability of the cards `arg` names, read anew
    /// each walk (CR 113.10, 613.1f): the cards in graveyards of a count word with [`COUNT_YARD`]
    /// (its types, relation and subtype), else the cards of its types exiled with the source under
    /// the link of [`set_link`](gx_prog::count::set_link). The walk records each ability as a
    /// [`Op::GrantActivated`] part does.
    GrantActivatedOf,
    /// Layer 3: the name becomes the one with the id `arg`, in place of every name (CR 612.8, 613.1c).
    SetName,
    /// Layer 6: the member has each keyword of a list that a card of a set has, read anew
    /// each walk (CR 113.10, 613.1f, 611.3a): `arg` holds the list and the set
    /// ([`gx_prog::keyword_set`]). The walk applies an [`Op::AddKeywords`] part for each it finds.
    GrantKeywordsOf,
}

pub use gx_prog::count::{
    COUNT_CMDR_CASTS, COUNT_CMDR_MV, COUNT_CMDR_MV_SUM, COUNT_HAND, COUNT_HAND_ALL,
    COUNT_HAND_HOST, COUNT_KEYWORD_SHIFT, COUNT_OTHER_ATTACHED, COUNT_OTHER_SOURCE,
    COUNT_PLUS_YARD, COUNT_TURN_TALLY, COUNT_TYPES_NOT_SHIFT, COUNT_UNTAPPED, COUNT_YARD,
    COUNT_YARDS,
};

impl Op {
    /// Whether this op computes P/T from a dynamic count (`ModPtCount` or
    /// `SetPtCount`), so its entry needs a full walk.
    pub const fn is_pt_count(self) -> bool {
        matches!(self, Self::ModPtCount | Self::SetPtCount)
    }

    /// Whether this op writes card types or subtypes in layer 4 (CR 613.1d),
    /// or adds the source's chosen creature type there (CR 607.2).
    pub const fn is_type_op(self) -> bool {
        matches!(
            self,
            Self::AddTypes
                | Self::SetTypes
                | Self::RemoveTypes
                | Self::AddSubtypes
                | Self::RemoveSubtypes
                | Self::SetSubtypes
                | Self::SetCreatureSubtypes
                | Self::ClearLandSubtypes
                | Self::AddChosenType
        )
    }

    /// Whether this op grants an ability in layer 6 (CR 113.10, 613.1f): the
    /// walk records it, so `chars` rewrites the spill pool only when the
    /// header bit or the pool says it must.
    pub const fn is_grant_op(self) -> bool {
        matches!(
            self,
            Self::GrantTrigger | Self::GrantActivated | Self::GrantStatic | Self::GrantActivatedOf
        )
    }

    /// Whether what this op does is worked out anew from other objects, so that its entry carries
    /// `flag::FULL_WALK` (CR 611.3a).
    pub const fn is_anew(self) -> bool {
        self.is_pt_count() || self.is_of_set() || matches!(self, Self::GrantStatic)
    }

    /// Whether this op gives what the objects of a set have (CR 113.10).
    pub const fn is_of_set(self) -> bool {
        matches!(self, Self::GrantActivatedOf | Self::GrantKeywordsOf)
    }

    /// Whether this op, with argument `arg`, gives what the cards exiled with its source have (CR 607.2a).
    pub const fn reads_linked(self, arg: u64) -> bool {
        match self {
            Self::GrantActivatedOf => arg & gx_prog::count::SET_NON_LINKED == 0,
            Self::GrantKeywordsOf => arg & gx_prog::keyword_set::LINKED != 0,
            _ => false,
        }
    }

    /// Whether this op writes power or toughness in layer 7 (CR 613.4).
    pub const fn is_pt_op(self) -> bool {
        matches!(
            self,
            Self::SetPt
                | Self::SetPower
                | Self::SetToughness
                | Self::ModPt
                | Self::ModPtCount
                | Self::SetPtCount
                | Self::Switch
                | Self::Double
        )
    }
}

/// Whom a part affects (02's filter, cut down to what the walk tests).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Filter {
    /// Only the source itself (an aura's or a CDA's object is its own scope).
    pub self_only: bool,
    /// Card types the object must have one of (0: any).
    pub types_any: u16,
    /// Controller relation to the effect's controller.
    pub ctl: Rel,
    /// Excludes the source ("other creatures").
    pub other: bool,
    /// The object the source is attached to ("enchanted", "equipped";
    /// CR 301.5f, 303.4m): the scope is the source's attached-to link.
    pub attached: bool,
}

impl Filter {
    /// The source only.
    pub const SELF: Self = Self {
        self_only: true,
        types_any: 0,
        ctl: Rel::Any,
        other: false,
        attached: false,
    };
    /// The object the source is attached to.
    pub const ATTACHED: Self = Self {
        self_only: false,
        types_any: 0,
        ctl: Rel::Any,
        other: false,
        attached: true,
    };
}

/// A controller relation.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Rel {
    /// Anyone's.
    #[default]
    Any,
    /// The effect's controller's.
    You,
    /// An opponent's.
    Opponent,
}

/// One layer part (06: one `CeEntry` per part).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Part {
    /// Its layer code ([`super::layer`]).
    pub layer: u8,
    /// What it does.
    pub op: Op,
    /// Types, colours, keywords or a seat.
    pub arg: u64,
    /// A count's second flag word ([`gx_prog::count`]'s `EXT_*`); 0 for every
    /// other part. It sits in the struct's padding.
    pub ext: u16,
    /// Power operand.
    pub p: i16,
    /// Toughness operand.
    pub t: i16,
    /// Read `p`, `t` (or a seat) from the record's `regs` (CR 611.2d).
    pub from_regs: bool,
    /// A characteristic-defining ability (CR 604.3, 613.3): first in its layer.
    pub cda: bool,
    /// Whom it affects.
    pub filter: Filter,
}

const _: () = assert!(core::mem::size_of::<Part>() == 24);

impl Part {
    /// [`Op::Control`]'s `arg` for "the effect's controller".
    pub const EFFECT_CONTROLLER: u64 = u64::MAX;

    /// [`Op::Control`]'s `arg` for "the monarch" (CR 726.1, 726.5): `chars::chosen::part_of` puts their
    /// seat here for the walk, and drops the part while there is none.
    pub const MONARCH: u64 = u64::MAX - 1;

    /// The seat an [`Op::Control`] part gives control to (CR 613.1b): the one its effect's `regs` hold, the
    /// effect's controller `ctl`, or a literal one. `None` for a monarch not filled in: nobody.
    pub const fn control_seat(&self, ctl: u8, regs: Option<[i16; 3]>) -> Option<u8> {
        match (self.arg, self.from_regs, regs) {
            (_, true, Some([seat, ..])) => Some(seat as u8),
            (Self::EFFECT_CONTROLLER, ..) => Some(ctl),
            (Self::MONARCH, ..) => None,
            (seat, ..) => Some(seat as u8),
        }
    }

    /// [`Op::SetColors`]'s and [`Op::AddColors`]'s `arg` for "the colour its
    /// source chose as it entered" (CR 105.3, 607.2d, 613.1e); bit 7 sits
    /// outside the five WUBRG colour bits `0..5`.
    pub const CHOSEN_COLOUR: u64 = 1 << 7;

    /// The `ce::head::dyn_code` bits of an amount that is no count of objects, 0 for any other: the
    /// controller's commander casts or a this-turn tally (CR 903.8, 500.4, [`COUNT_CMDR_CASTS`]), its
    /// counters of a kind (CR 122.1), or another amount ([`gx_prog::count::amount`]).
    pub const fn seat_codes(&self) -> u16 {
        const BOTH: u64 = COUNT_CMDR_MV | COUNT_CMDR_CASTS;
        if !matches!(self.op, Op::ModPtCount | Op::SetPtCount) || self.arg & BOTH != BOTH {
            return 0;
        }
        use crate::ce::head::dyn_code;
        use gx_prog::count::{amount, amount_linked, amount_of};
        match amount_of(self.arg) {
            0 if self.arg & COUNT_TURN_TALLY == 0 && self.arg as u8 != 0 => {
                dyn_code::OPPONENT_SEAT_COUNTERS
            }
            0 => dyn_code::TURN_HISTORY,
            amount::LIFE | amount::LESS_MOST_LIFE => dyn_code::SEAT_LIFE,
            _ if gx_prog::count::counts_unspent(self.arg) => dyn_code::SEAT_POOL,
            w if amount_linked(w) => dyn_code::LINKED_CREATURE_CARD,
            // CR 702.179f: the controller's speed follows the designation write.
            _ if amount_of(self.arg) == amount::OF_IT
                && self.arg as u8 == gx_prog::filter::prop::SPEED =>
            {
                dyn_code::SEAT_LIFE
            }
            // A counted size follows cards, permanents and the players in the game by itself
            // (`chars::seed::unread::counts_moved`).
            _ => 0,
        }
    }
}

/// A static ability of a face (CR 604): a routine whose parts are layer parts.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Static {
    /// Its routine.
    pub routine: u16,
    /// How many layer parts it has (parts `0..parts`).
    pub parts: u8,
    /// Zones it functions in, a bit per [`super::zone_bit`] (CR 604.5, 604.6);
    /// 0 means the battlefield only.
    pub zones: u8,
}

/// Descriptor of a granted static ability served by routine (CR 113.10, 604).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct GrantedStatic<'a> {
    /// Layer part count (`0..parts`, via [`super::Program::part`]).
    pub parts: u8,
    /// Condition code ([`super::static_cond`]); `NONE` when unconditional.
    pub cond: u8,
    /// Condition argument `(mask, n)`, including [`super::static_cond::NOT`].
    pub cond_arg: (u16, u8),
    /// Optional condition filter ([`super::Program::static_cond_filter`]).
    pub cond_filter: Option<&'a gx_prog::filter::Filter>,
    /// Player rules granted to the grantee's controller (CR 113.10, 613.1f).
    pub player_rules: &'a [gx_prog::player_rule::PlayerRule],
    /// The way to cast the grantee from its owner's graveyard it gives (CR 702.34a).
    pub casting: Option<&'a gx_prog::casting::Casting>,
    /// Changes of what spells cost, of one an effect gives a player (CR 601.2f, 611.2a).
    pub cost_mods: &'a [gx_prog::costmod::CostMod],
    /// The keywords it says the grantee has, as `Program::words` (CR 113.10).
    pub words: u16,
    /// The replacement effects its grantee has by it (CR 113.10, 614.1a), each "this object" the grantee.
    pub repl: &'a [crate::repl_index::ReplDef],
}

impl GrantedStatic<'_> {
    /// A granted static with `parts` parts and condition code `cond`.
    #[rustfmt::skip]
    pub const fn new(parts: u8, cond: u8) -> Self {
        Self { parts, cond, cond_arg: (0, 0), cond_filter: None, player_rules: &[], casting: None, cost_mods: &[], words: 0, repl: &[] }
    }
}
