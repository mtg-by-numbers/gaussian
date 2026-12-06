//! Layer part records and static ability descriptors read from [`super::Program`].

/// What a layer part does to an object's working characteristics.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    /// Layer 2: the controller becomes `arg` (a seat), or the effect's
    /// controller when `arg` is [`Part::EFFECT_CONTROLLER`].
    Control,
    /// Layer 4: add the card types in `arg`'s low 16 bits.
    AddTypes,
    /// Layer 4: the card types become `arg`'s low 16 bits.
    SetTypes,
    /// Layer 4: remove the card types in `arg`.
    RemoveTypes,
    /// Layer 4: add the subtype ids packed in `arg`, 16 bits each, 0 an
    /// empty cell (CR 613.1d, 205.3).
    AddSubtypes,
    /// Layer 4: remove the subtype ids packed in `arg`.
    RemoveSubtypes,
    /// Layer 4: the subtypes become the ids packed in `arg` (CR 205.1a).
    SetSubtypes,
    /// Layer 5: add the colours in `arg`.
    AddColors,
    /// Layer 5: the colours become `arg`.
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
}

/// Bit 18 of a count `arg` ([`Op::SetPtCount`], [`Op::ModPtCount`]): count
/// cards in the effect controller's hand instead of battlefield permanents.
pub const COUNT_HAND: u64 = 1 << 18;

/// Bit 19 of a count `arg`: count cards in graveyards instead of battlefield
/// permanents (CR 604.3, 613.4a). The relation bits 16..18 are then the
/// counted card's owner's relation to the effect's controller, and only the
/// graveyard segments are walked.
pub const COUNT_YARD: u64 = 1 << 19;

/// Bit 20 of a count `arg`: count battlefield permanents and also graveyard
/// cards passing the same card types and subtype (CR 604.3, 613.4a, 107.1a).
pub const COUNT_PLUS_YARD: u64 = 1 << 20;

/// Bit 21 of a count `arg` ([`Op::ModPtCount`]): the amount is the greatest
/// mana value among the effect controller's commanders in whatever zone they
/// are (CR 202.3, 613.4c, 903.3, 903.3e). The walk reads the seat's `cmd_card`
/// ids and each commander's card, never its zone or the battlefield's slots.
pub const COUNT_CMDR_MV: u64 = 1 << 21;

/// Bit 22 of a count `arg`: under [`COUNT_CMDR_MV`], add the commanders'
/// mana values instead of taking the greatest. No lowering makes this bit;
/// the mutation `CommanderMvSums` sets it, so a partner scenario can show
/// that a sum and a maximum differ (CR 903.3c).
pub const COUNT_CMDR_MV_SUM: u64 = 1 << 22;

/// Bit 23 of a count `arg`: the counted objects must be untapped (CR 110.5,
/// "each untapped permanent your opponents control"): the walk tests the
/// signature's tapped bit, so [`crate::ce::head::special::STATUS_SCOPE`] is set
/// and a tap alone re-walks a board with such a count.
pub const COUNT_UNTAPPED: u64 = 1 << 23;

/// Bit 24 of a count `arg`: the count excludes the effect's source ("each
/// other creature you control with flying"; CR 611.3a, 109.2).
pub const COUNT_OTHER_SOURCE: u64 = 1 << 24;

/// Bit 25 of a count `arg`: the count excludes the object the source is
/// attached to (CR 301.5f, 303.4m; the "other" of an Aura's counted pump).
pub const COUNT_OTHER_ATTACHED: u64 = 1 << 25;

/// Bit 16 of a count `arg`: under [`COUNT_HAND`], whose hand is counted. Unset
/// is the effect controller's; set, the hand of the controller of the object
/// the source is attached to (CR 301.5f, 303.4m). The low relation bits carry
/// no other meaning under [`COUNT_HAND`].
pub const COUNT_HAND_HOST: u64 = 1 << 16;

/// Bits 26..32 of a count `arg`: a keyword bit index + 1 the counted objects
/// must have, 0 none (CR 702, "each creature you control with flying").
pub const COUNT_KEYWORD_SHIFT: u32 = 26;

/// Bits 48..64 of a count `arg`: card types the counted object must have none
/// of, 0 none (CR 205.2, "each noncreature, nonland card").
pub const COUNT_TYPES_NOT_SHIFT: u32 = 48;

/// The bits of a count `arg` that send the walk to graveyards.
pub const COUNT_YARDS: u64 = COUNT_YARD | COUNT_PLUS_YARD;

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
                | Self::AddChosenType
        )
    }

    /// Whether this op grants an ability in layer 6 (CR 113.10, 613.1f): the
    /// walk records it, so `chars` rewrites the spill pool only when the
    /// header bit or the pool says it must.
    pub const fn is_grant_op(self) -> bool {
        matches!(self, Self::GrantTrigger | Self::GrantActivated)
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

impl Part {
    /// [`Op::Control`]'s `arg` for "the effect's controller".
    pub const EFFECT_CONTROLLER: u64 = u64::MAX;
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
