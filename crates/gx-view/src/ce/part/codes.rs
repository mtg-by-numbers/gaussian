//! Bitmasks and enum-like byte codes shared by [`super::Face`],
//! [`super::Static`] and [`super::Program`].

/// Zone bits of a static's zone mask and of the signature's zone byte (02).
pub mod zone_bit {
    /// Library.
    pub const LIBRARY: u8 = 1;
    /// Hand.
    pub const HAND: u8 = 2;
    /// Battlefield.
    pub const BATTLEFIELD: u8 = 4;
    /// Graveyard.
    pub const GRAVEYARD: u8 = 8;
    /// Stack.
    pub const STACK: u8 = 16;
    /// Exile.
    pub const EXILE: u8 = 32;
    /// Command.
    pub const COMMAND: u8 = 64;
    /// Every zone (a CDA, CR 604.3).
    pub const ALL: u8 = 0x7f;
}

/// A card definition's layout byte (02-card-def.toml `layout`): which
/// faces a card may be cast or played as (11 "Choosing a face").
pub mod layout {
    /// One face.
    pub const NORMAL: u8 = 0;
    /// Two halves, faces 1 and 2; face 0 is their combination (CR 709.4).
    pub const SPLIT: u8 = 1;
    /// A flip card (CR 710).
    pub const FLIP: u8 = 2;
    /// A transforming double-faced card (CR 712.2): cast front face up.
    pub const TRANSFORMING: u8 = 3;
    /// A modal double-faced card (CR 712.3): either face, chosen as cast
    /// or played (712.8b, 712.9).
    pub const MODAL: u8 = 4;
    /// A meld card (CR 713.1).
    pub const MELD: u8 = 5;
    /// An Adventurer card (CR 716.1): face 0 the creature, face 1 the inset.
    pub const ADVENTURE: u8 = 6;
    /// A Prototype card (CR 719.1): face 0 normal, face 1 prototyped inset.
    pub const PROTOTYPE: u8 = 7;
    /// A Class enchantment (CR 717.1).
    pub const CLASS: u8 = 8;
    /// A Case enchantment (CR 720.1).
    pub const CASE: u8 = 9;
    /// An Omen card (CR 721.1).
    pub const OMEN: u8 = 10;
    /// A Station card (CR 722.1).
    pub const STATION: u8 = 11;
    /// A Prepare card (CR 723.1).
    pub const PREPARE: u8 = 12;
    /// A Room split enchantment (CR 709.5).
    pub const ROOM: u8 = 13;
    /// A card with bestow (CR 702.103): face 0 the card, face 1 the bestowed
    /// Aura (702.103b).
    pub const BESTOW: u8 = 14;
}

/// The `split` bits of a split card's flags (`Program::split_flags`).
pub mod split {
    /// The card has fuse: from a hand its two halves may be cast together as
    /// one fused split spell (CR 702.102a).
    pub const FUSE: u8 = 1;
    /// Face 2 has aftermath: it is cast only from its owner's graveyard
    /// (CR 702.127a).
    pub const AFTERMATH: u8 = 2;
}

/// Case trigger gating modes (CR 720.3a, 720.3c).
pub mod case_gate {
    /// Ordinary trigger (not gated by Case solved designation).
    pub const NONE: u8 = 0;
    /// `"Solved —"` trigger: functions only while solved (CR 720.3c).
    pub const REQUIRES_SOLVED: u8 = 1;
    /// `"To solve —"` trigger: functions only while unsolved (CR 720.3a).
    pub const TO_SOLVE: u8 = 2;

    /// Whether a trigger with `gate` functions given the permanent's solved state.
    #[inline]
    pub const fn active(gate: u8, solved: bool) -> bool {
        match gate {
            REQUIRES_SOLVED => solved,
            TO_SOLVE => !solved,
            _ => true,
        }
    }
}

/// Static ability condition codes (CR 726.5, 702.131b, 702.131d, 611.3a): 0 to 2
/// match `gx_compile::statics::cond`; 3 is the view-level city's-blessing gate;
/// codes from [`static_cond::DYNAMIC`] on read board state, not a designation,
/// and are tested by `ce::cond` (CR 611.3a).
pub mod static_cond {
    /// Unconditional static ability.
    pub const NONE: u8 = 0;
    /// Applies only while some player is the monarch (CR 726.5).
    pub const MONARCH: u8 = 1;
    /// Ascend on a permanent: controller has ten or more permanents (CR 702.131b).
    /// Carried as a static row with no layer parts; checked by `gx-core::control::ascend`.
    pub const TEN_PERMANENTS: u8 = 2;
    /// Applies only while the static's controller holds the city's blessing
    /// (CR 702.131c, 702.131d).
    pub const CITYS_BLESSING: u8 = 3;
    /// Applies only while the static's source is untapped (CR 611.3a, 110.5).
    pub const SOURCE_UNTAPPED: u8 = 4;
    /// Applies only while the source's controller controls at least `n`
    /// phased-in permanents whose card types (after layer 4) meet a type mask
    /// (`Program::static_cond_arg`, CR 611.3a, 613.1d).
    pub const CONTROLS_AT_LEAST: u8 = 5;
    /// Applies only while the source's controller controls a commander it
    /// owns on the battlefield, phased in (CR 611.3a, 903.3): a slot with a
    /// commander marker, never a token or a copy.
    pub const CONTROLS_COMMANDER: u8 = 6;
    /// Applies only while the source's controller has at least `n` life
    /// (`Program::static_cond_arg` `(0, n)`, CR 611.3a, 119.1).
    pub const LIFE_AT_LEAST: u8 = 7;
    /// The static's attack and block restrictions are lifted while its
    /// controller controls another creature with power `n` or greater
    /// (`Program::static_cond_arg` `(0, n)`, CR 508.1c, 509.1b): checked by
    /// combat at declaration against the finished characteristics
    /// (CR 613.4c), never a layer entry, so `ce` never builds the static and
    /// its `Rule` parts never set `chars` rule bits.
    pub const UNLESS_OTHER_POWER: u8 = 8;
    /// Applies only while the source's controller has at least `n` more life
    /// than their starting life total (`Program::static_cond_arg` `(0, n)`,
    /// CR 611.3a, 119.1, 103.4): kept with `FULL_WALK` and decided by
    /// `chars::Walk::cond_holds` against the seat's `LIFE` and its recorded
    /// starting total (`gx_state::facts` `START_LIFE`).
    pub const LIFE_OVER_START: u8 = 9;
    /// Applies only while the static's source is an attacking creature
    /// (CR 611.3a, 506.4): read off the source's own status in each `ce`
    /// build, as [`SOURCE_UNTAPPED`] is.
    pub const SOURCE_ATTACKING: u8 = 10;
    /// Applies only while the source's controller is the active player
    /// (CR 102.1, 500.1, 611.3a): kept with `FULL_WALK` and decided by
    /// `chars::Walk::cond_holds` against the walk's layer-2 controller and the
    /// header's active seat.
    pub const DURING_YOUR_TURN: u8 = 11;
    /// Applies only while the controller of the static's host (the object its
    /// source is attached to) is the monarch (CR 726.2, 611.3a): read off
    /// the host's controller after layer 2 and the monarch designation inside
    /// the layer walk (`chars::Walk::host_monarch`, `FULL_WALK`); with no host
    /// it never holds.
    pub const HOST_CONTROLLER_MONARCH: u8 = 12;
    /// Applies only while the controller of the static's host is not the
    /// monarch (CR 726.2, 726.3, 611.3a): true while nobody is; with no host
    /// it never holds.
    pub const HOST_CONTROLLER_NOT_MONARCH: u8 = 13;
    /// Applies only while the source's controller has at least `n` cards
    /// whose walked card types meet a type mask (`0`: any card) in their own
    /// graveyard (`Program::static_cond_arg` `(mask, n)`, CR 611.3a, 404.1):
    /// kept with `FULL_WALK`, so a card entering or leaving a graveyard walks
    /// the source again, and decided by `chars::Walk::cond_holds` over the
    /// graveyard segment.
    pub const YARD_AT_LEAST: u8 = 14;
    /// Applies only while some card exiled with the static's source under link
    /// `n` (`Program::static_cond_arg` `(0, n)`) is a creature card by its
    /// printed types in exile (CR 607.2a, 611.3a): kept with `FULL_WALK` and
    /// decided by `chars::Walk::cond_holds` through `ce::linked::holds`.
    pub const LINKED_CREATURE_CARD: u8 = 15;
    /// Applies only while the source's controller's this-turn tally
    /// (`Program::static_cond_arg` `(id, n)`, the seat's `history` row) is at
    /// least `n` (CR 611.3a, 500.4): kept with `FULL_WALK` and decided by
    /// `chars::Walk::cond_holds`; a seat's tally facets moving walk it again.
    pub const TURN_HISTORY: u8 = 16;
    /// Applies only while the object the static's source is attached to passes
    /// the static's filter (`Program::static_cond_filter`, CR 611.3a, 303.4):
    /// kept with `FULL_WALK` and decided by `chars::Walk::cond_holds` against
    /// the host's walk entry as the layers stand; with no host it never holds.
    pub const HOST_MATCHES: u8 = 17;
    /// Applies only while the source's controller has max speed (`speed >= 4`,
    /// CR 702.178a, 702.179e, 611.3a): kept with `FULL_WALK` and decided by
    /// `chars::Walk::cond_holds` against the walk's layer-2 controller and the
    /// seat's `speed` byte.
    pub const MAX_SPEED: u8 = 18;
    /// Start your engines! on a permanent (CR 702.179a): carried as a 0-part
    /// static row; checked by `gx-view::sba_cand` and `gx-core::control::sba`,
    /// never a layer entry.
    pub const START_YOUR_ENGINES: u8 = 19;
    /// Applies only while some living opponent of the static's controller has
    /// at least `n` seat counters of kind `id` (`Program::static_cond_arg`
    /// `(id, n)`, CR 122.1f, 611.3a, 102.2, 800.4a): kept with `FULL_WALK` and
    /// decided by `chars::Walk::cond_holds`.
    pub const OPPONENT_SEAT_COUNTERS: u8 = 20;
    /// Applies only while the static's own source passes the static's filter
    /// (`Program::static_cond_filter`, CR 611.3a, 122.1): kept with
    /// `FULL_WALK` and decided by `chars::Walk::cond_holds` against the
    /// source's walk entry, counters and status as they stand.
    pub const SOURCE_MATCHES: u8 = 21;
    /// Mask bit in `Program::static_cond_arg`.0 for [`SOURCE_MATCHES`]
    /// requiring that the source's alternative cost was paid (`facts::ALT != 0`,
    /// CR 118.9, 702.176a).
    pub const SOURCE_ALT_PAID: u16 = 1;
    /// Applies only while the cards in the source's controller's own
    /// graveyard have at least `n` different card types among them
    /// (`Program::static_cond_arg` `(0, n)`, CR 611.3a, 205.2a, 404.1, 709.4):
    /// kept with `FULL_WALK` and decided by `chars::Walk::cond_holds` over the
    /// graveyard segment, the types folded as a resolving `COUNT_DISTINCT`
    /// folds them (`chars::sig::type_bits`). Shares the `dyn_code` bit of
    /// [`YARD_AT_LEAST`]: it reads the same things.
    pub const YARD_TYPES_AT_LEAST: u8 = 22;
    /// Applies only while the source's controller has at least `n` cards in
    /// their hand (`Program::static_cond_arg` `(0, n)`, CR 611.3a, 402.1):
    /// kept with `FULL_WALK` and decided by `chars::Walk::cond_holds` from the
    /// hand zone's length. Shares the `dyn_code` bit of [`YARD_AT_LEAST`]: a
    /// card moving to or from a hand moves its slot's `ZONE`.
    pub const HAND_AT_LEAST: u8 = 23;
    /// Applies only while the source's controller has at least `n` cards of a
    /// subtype in their own graveyard (`Program::static_cond_arg`
    /// `(subtype id, n)`, CR 611.3a, 404.1, 205.3): kept with `FULL_WALK` and
    /// decided by `chars::Walk::cond_holds` over the graveyard segment. Shares
    /// the `dyn_code` bit of [`YARD_AT_LEAST`]: it reads the same things.
    pub const YARD_SUBTYPE_AT_LEAST: u8 = 24;
    /// Applies only while the source's controller's devotion to the colours of a
    /// mask is at least `n` (`Program::static_cond_arg` `(mask, n)`, CR 611.3a,
    /// 700.5): kept with `FULL_WALK` and decided by `chars::Walk::cond_holds`
    /// from the mana costs of the permanents as the copy and control layers left
    /// them (CR 700.5a). Shares the `dyn_code` bit of [`CONTROLS_AT_LEAST`]: it
    /// reads the same things.
    pub const DEVOTION_AT_LEAST: u8 = 25;
    /// The flag of a negated gate: the top bit of the count byte of
    /// `Program::static_cond_arg` (CR 611.3a, 508.1c, 509.1b). The gate keeps
    /// its code, its reader and its `dyn_code` bit; its answer is turned
    /// round, and a gate whose source is gone holds neither way. Read through
    /// `ce::cond::arg` and `ce::cond::negated`, never raw.
    pub const NOT: u8 = 0x80;
    /// The first dynamic code: codes at or above it read board state
    /// (`Program::has_dynamic_static_conds`). [`UNLESS_OTHER_POWER`] and
    /// [`START_YOUR_ENGINES`] are above it but are not dynamic: neither changes
    /// entries during a layer build.
    pub const DYNAMIC: u8 = SOURCE_UNTAPPED;

    /// The zones ([`super::zone_bit`]) whose cards condition `code` reads, beside
    /// the battlefield and exile, which every condition is taken to read (CR
    /// 611.3a). A card that moves between two other zones decides no condition
    /// and is walked alone (`chars::seed::unread`), so a zone missing here keeps
    /// a wrong answer. A code with no arm reads every zone: right, and dearer.
    /// The test `every_condition_follows_a_card_through_every_zone` takes a card
    /// through the zones beside every code there can be.
    pub const fn zones(code: u8) -> u8 {
        use super::zone_bit;
        match code {
            // Their own source or its host, the permanents, a seat, or the
            // cards a source exiled.
            SOURCE_UNTAPPED
            | SOURCE_ATTACKING
            | SOURCE_MATCHES
            | HOST_MATCHES
            | HOST_CONTROLLER_MONARCH
            | HOST_CONTROLLER_NOT_MONARCH
            | CONTROLS_AT_LEAST
            | DEVOTION_AT_LEAST
            | CONTROLS_COMMANDER
            | LIFE_AT_LEAST
            | LIFE_OVER_START
            | DURING_YOUR_TURN
            | MAX_SPEED
            | OPPONENT_SEAT_COUNTERS
            | LINKED_CREATURE_CARD => 0,
            YARD_AT_LEAST | YARD_TYPES_AT_LEAST | YARD_SUBTYPE_AT_LEAST => zone_bit::GRAVEYARD,
            HAND_AT_LEAST => zone_bit::HAND,
            // Its bit also says that a scope reads an object's own history.
            TURN_HISTORY => zone_bit::ALL & !zone_bit::STACK,
            _ => zone_bit::ALL,
        }
    }

    /// Whether a static with condition `code` applies given `monarch` and
    /// whether its controller holds the city's blessing.
    #[inline]
    pub const fn active(code: u8, monarch: bool, controller_blessed: bool) -> bool {
        match code {
            MONARCH => monarch,
            TEN_PERMANENTS => false,
            CITYS_BLESSING => controller_blessed,
            _ => true,
        }
    }
}

/// Linked part codes (CR 607.2a, 613.4b, 613.1d): the low byte of the `arg` of
/// a layer-7b `SetPt` or layer-4 `AddChosenType` part, the link in bits 8..16.
/// The walk resolves it against the last card exiled with its source
/// (`ce::linked::part_of`); a plain part of either op has `arg` 0.
pub mod linked {
    /// Base size becomes the last linked card's printed one (CR 613.4b).
    pub const SET_PT: u64 = 1;
    /// The last linked card's creature types are added (CR 613.1d, 205.3m).
    pub const ADD_TYPES: u64 = 2;

    /// The `arg` of a linked part of kind `kind` under link `link`.
    pub const fn arg(kind: u64, link: u8) -> u64 {
        kind | ((link as u64) << 8)
    }
}

/// [`super::Face::attach`] codes.
pub mod attach {
    /// Not an attachment: attached to anything, it becomes unattached (704.5p).
    pub const NONE: u8 = 0;
    /// An Aura (CR 303.4): attached illegally, it goes to the graveyard (704.5m).
    pub const AURA: u8 = 1;
    /// Equipment (CR 301.5): attaches to a creature; otherwise unattached (704.5n).
    pub const EQUIPMENT: u8 = 2;
    /// A Fortification (CR 301.6): attaches to a land; otherwise unattached (704.5n).
    pub const FORTIFICATION: u8 = 3;
    /// Bit in [`super::Face::enchant`] (bit 15, the spare bit no card type
    /// uses; `02-signature.toml`): this Aura enchants a player rather than a
    /// permanent (CR 702.5d, 303.4a). Which player is read from
    /// [`super::Program::enchant_controller`] (`ANY`, `YOU`, or `OPPONENT`).
    pub const ENCHANT_PLAYER: u16 = 0x8000;
}
