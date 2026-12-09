//! `gx-ir::rule`: the typed IR: rule-changing static effects, such as what may attack or block (CR 613.11, 508.1).
//!
//! A [`Rule`] is one change a static ability or a continuous effect makes
//! to a rule of the game, applied after the layers (CR 613.11): a
//! restriction on declaring attackers or blockers (CR 508.1c, 509.1b), an
//! attack requirement ("attacks each combat if able", CR 508.1d), a
//! block-all requirement ("all creatures able to block it do so", CR 509.1c),
//! or a mana tax on declaring one (CR 508.1g-508.1h, 509.1d). The affected
//! set is the change's own, as for any other [`crate::change::Change`]. Other
//! blocking requirements and player-specific attack requirements are not
//! lowered yet.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::cost::ManaCost;

/// One rule-changing effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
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
}

impl Rule {
    /// A small number that orders the variants (`crate::statics::key`): the
    /// variant in the low nibble (3 and 4 for the two taxes, 5 for
    /// [`Self::MustAttack`], 6 for [`Self::CantUntap`], 7 to 9 for the three
    /// player rules, 10 for [`Self::MustBeBlockedByAll`]), and for a payload
    /// the whole value above it, so two rules with different payloads differ.
    ///
    /// The payload is the 64 bits of the two words: bits 0 to 3 the variant
    /// (3 and 4, so the low byte reads as one of them), bit 7 `walkers`, bits
    /// 8 to 16 the generic amount and bits 16 to 64 the six coloured pip
    /// counts (CR 107.4a). Every field is exact; `x` and the hybrid side-list
    /// hold no bits, so two taxes differing only in one of them order alike
    /// (the compile refuses both, `engine:combat tax cost`).
    pub fn code(self) -> (i32, i32) {
        let (variant, cost, walkers) = match self {
            Self::CantAttack => return (0, 0),
            Self::CantBlock => return (1, 0),
            Self::CantBeBlocked => return (2, 0),
            Self::CantUntap => return (6, 0),
            Self::NoMaxHandSize => return (7, 0),
            Self::ExtraLands(n) => return (8, i32::from(n)),
            Self::Hexproof => return (9, 0),
            Self::MustBeBlockedByAll => return (10, 0),
            Self::AttackTax { cost, walkers } => (3u64, cost, walkers),
            Self::BlockTax(cost) => (4u64, cost, false),
            Self::MustAttack => return (5, 0),
        };
        let mut v = variant | ((walkers as u64) << 7) | (u64::from(cost.generic) << 8);
        for (i, &p) in cost.pips.iter().enumerate() {
            v |= u64::from(p) << (16 + 8 * i);
        }
        (v as i32, (v >> 32) as i32)
    }
}
