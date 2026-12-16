//! `gx-ir::rule`: the typed IR: rule-changing static effects, such as what may attack or block (CR 613.11, 508.1).
//!
//! A [`Rule`] is one change a static ability or a continuous effect makes
//! to a rule of the game, applied after the layers (CR 613.11): a
//! restriction on declaring attackers or blockers (CR 508.1c, 509.1b), an
//! attack requirement ("attacks each combat if able", "attacks enchanted
//! creature's controller each combat if able", CR 508.1d), a blocking
//! requirement ("must be blocked if able", "all creatures [matching filter]
//! able to block it do so", CR 509.1c), or a mana tax on declaring one
//! (CR 508.1g-508.1h, 509.1d). The affected set is the change's own, as for
//! any other [`crate::change::Change`].
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::cost::ManaCost;
use crate::filter::Filter;

/// One rule-changing effect.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rule {
    /// The objects can't attack (CR 508.1c).
    CantAttack,
    /// The objects can't block (CR 509.1b).
    CantBlock,
    /// The objects can't be blocked (CR 509.1b).
    CantBeBlocked,
    /// Creatures can't attack the source's controller, or also a planeswalker
    /// that player controls when `walkers`, unless their controller pays
    /// `cost` for each (CR 508.1g, 508.1h).
    AttackTax {
        /// The mana cost each attacking creature's controller pays.
        cost: ManaCost,
        /// Whether the tax covers planeswalkers that player controls too.
        walkers: bool,
    },
    /// Creatures can't block unless their controller pays `cost` for each
    /// (CR 509.1d).
    BlockTax(ManaCost),
    /// The objects attack each combat if able (CR 508.1d).
    MustAttack,
    /// The objects do not untap during their controller's untap step (CR 502.3).
    CantUntap,
    /// The seat has no maximum hand size (CR 402.2).
    NoMaxHandSize,
    /// The seat may play `n` additional lands each turn (CR 305.2).
    ExtraLands(u8),
    /// The seat has hexproof: an opponent's spell or ability can't target it
    /// (CR 702.11c).
    Hexproof,
    /// All creatures able to block the objects do so (CR 509.1c).
    MustBeBlockedByAll,
    /// The objects must be blocked by at least one creature if able (CR 509.1c).
    MustBeBlocked,
    /// All creatures matching the filter that are able to block the objects do
    /// so (CR 509.1c).
    MustBeBlockedByAllMatching(Filter),
    /// The objects attack the controller of the permanent the source is
    /// attached to each combat if able (CR 508.1d).
    MustAttackHostController,
    /// Creatures can't attack the source's controller, nor with `walkers` a
    /// planeswalker that player controls (CR 508.1c, 802.3a).
    CantAttackYou {
        /// Whether the planeswalkers that player controls are covered too.
        walkers: bool,
    },
    /// Creatures can't attack a defending player who controls no permanent
    /// that passes the filter, read with that player as "you" (CR 508.1c,
    /// 802.3a).
    CantAttackUnless(Filter),
    /// The objects are goaded by the controller of the effect that made this, or
    /// of the source of the static that does: each attacks each combat if able and
    /// attacks a player other than that controller if able (CR 701.15a, 701.15b).
    /// An effect's lasts as the effect says; a static's, as long as the static.
    Goad,
    /// The objects may attack although they have defender; they keep the
    /// keyword (CR 702.3b, 609.4, 508.1a).
    IgnoreDefender,
    /// The objects assign combat damage equal to their toughness rather than
    /// their power (CR 510.1c, 609.4).
    ToughnessDamage,
    // SIGN: #5223 PR 2 (detain), appended
    /// The objects' activated abilities can't be activated, mana abilities
    /// and loyalty abilities among them (CR 701.35a).
    CantActivate,
    /// Optional attack cost: the attacking player may exert this creature as
    /// it attacks (CR 701.43d, 508.1g).
    MayExert,
    // SIGN: #5159 deck 117 (appended)
    /// The objects crew Vehicles as though their power were `n` greater
    /// (CR 702.122a, 609.4).
    CrewBonus(u8),
    /// The static's controller's creatures untap during each other player's untap step
    /// (CR 502.3, 611.3a): a rule of the seat, served as a player rule.
    UntapEachOtherStep,
    // #2732: appended
    /// The seat may cast spells that pass the filter as though they had flash
    /// (CR 601.3e, 702.8a): given for the turn by `Effect::TurnRule`, or as a
    /// static's change through `Change::FlashFor`.
    FlashSpells(Filter),
    // SIGN: #5152 (appended)
    /// The seat may cast spells that pass the filter from its graveyard
    /// (CR 601.3, 611.2a): given for the turn by `Effect::TurnRule`.
    CastFromGraveyard(Filter),
}

impl Rule {
    /// A small number that orders the variants (`crate::statics::key`): the
    /// variant in the low nibble (3 and 4 for the two taxes, 5 for
    /// [`Self::MustAttack`], 6 for [`Self::CantUntap`], 7 to 9 for the three
    /// player rules, 10 for [`Self::MustBeBlockedByAll`], 11 for
    /// [`Self::MustBeBlocked`], 12 for [`Self::MustBeBlockedByAllMatching`],
    /// 13 for [`Self::MustAttackHostController`], 14 and 15 for
    /// [`Self::CantAttackYou`] and [`Self::CantAttackUnless`], 16 for [`Self::Goad`], 17 and 18 for [`Self::IgnoreDefender`] and [`Self::ToughnessDamage`], 19 for [`Self::CantActivate`]: 16 is the one
    /// number whose low nibble is 0, so no tax's word can equal it), and for a payload the whole
    /// value above it (or in the second word), so two rules with different
    /// payloads differ.
    ///
    /// The payload is the 64 bits of the two words: bits 0 to 3 the variant
    /// (3 and 4, so the low byte reads as one of them), bit 7 `walkers`, bits
    /// 8 to 16 the generic amount and bits 16 to 64 the six coloured pip
    /// counts (CR 107.4a). Every field is exact; `x` and the hybrid side-list
    /// hold no bits, so two taxes differing only in one of them order alike
    /// (the compile refuses both, `engine:combat tax cost`).
    pub fn code(&self) -> (i32, i32) {
        let (variant, cost, walkers) = match self {
            Self::CantAttack => return (0, 0),
            Self::CantBlock => return (1, 0),
            Self::CantBeBlocked => return (2, 0),
            Self::CantUntap => return (6, 0),
            Self::NoMaxHandSize => return (7, 0),
            Self::ExtraLands(n) => return (8, i32::from(*n)),
            Self::Hexproof => return (9, 0),
            Self::MustBeBlockedByAll => return (10, 0),
            Self::MustBeBlocked => return (11, 0),
            Self::MustBeBlockedByAllMatching(f) => return (12, filter_hash(f)),
            Self::MustAttackHostController => return (13, 0),
            Self::CantAttackYou { walkers } => return (14, i32::from(*walkers)),
            Self::CantAttackUnless(f) => return (15, filter_hash(f)),
            Self::Goad => return (16, 0),
            Self::IgnoreDefender => return (17, 0),
            Self::ToughnessDamage => return (18, 0),
            Self::CantActivate => return (19, 0),
            Self::MayExert => return (20, 0),
            Self::CrewBonus(n) => return (21, i32::from(*n)),
            Self::UntapEachOtherStep => return (22, 0),
            Self::FlashSpells(f) => return (23, filter_hash(f)),
            Self::CastFromGraveyard(f) => return (24, filter_hash(f)),
            Self::AttackTax { cost, walkers } => (3u64, *cost, *walkers),
            Self::BlockTax(cost) => (4u64, *cost, false),
            Self::MustAttack => return (5, 0),
        };
        let mut v = variant | ((walkers as u64) << 7) | (u64::from(cost.generic) << 8);
        for (i, &p) in cost.pips.iter().enumerate() {
            v |= u64::from(p) << (16 + 8 * i);
        }
        (v as i32, (v >> 32) as i32)
    }
}

/// Deterministic FNV-1a fold of `f`'s derived [`core::hash::Hash`] into `i32`,
/// consistent with its equality (same fold as `crate::cda::Cda::code`).
fn filter_hash(f: &Filter) -> i32 {
    struct Bytes(u64);
    impl core::hash::Hasher for Bytes {
        fn finish(&self) -> u64 {
            self.0
        }
        fn write(&mut self, bytes: &[u8]) {
            for &b in bytes {
                self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
            }
        }
    }
    let mut sink = Bytes(0xcbf2_9ce4_8422_2325);
    core::hash::Hash::hash(f, &mut sink);
    (sink.0 ^ (sink.0 >> 32)) as i32
}
