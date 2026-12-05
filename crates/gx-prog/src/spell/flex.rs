//! `gx-prog::spell::flex`: hybrid and Phyrexian mana symbols, the optional
//! side-list of a spell's cost ([`FlexPip`]); re-exported from
//! [`super`] so paths do not change.

use super::{GENERIC, Pips};

/// Kind of a hybrid or Phyrexian mana symbol in a spell's optional side-list
/// (CR 107.4e, 107.4f, 118.13).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FlexKind {
    /// Two-colour hybrid `{a/b}`: option 0 = colour `a`, option 1 = colour `b`.
    Hybrid,
    /// Monocoloured hybrid `{2/a}`: option 0 = colour `a`, option 1 = `{2}` generic.
    TwoGeneric,
    /// Single-colour Phyrexian `{a/P}`: option 0 = colour `a`, option 1 = 2 life.
    Phyrexian,
    /// Hybrid Phyrexian `{a/b/P}`: option 0 = `a`, option 1 = `b`, option 2 = 2 life.
    HybridPhyrexian,
}

/// One hybrid or Phyrexian mana symbol in a spell's optional side-list
/// (CR 107.4e, 107.4f, 202.3f, 202.3g).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FlexPip {
    /// Which symbol shape.
    pub kind: FlexKind,
    /// First colour index (0..5 = W U B R G).
    pub a: u8,
    /// Second colour index (0..5 = W U B R G; 0 when unused).
    pub b: u8,
}

impl FlexPip {
    /// Two-colour hybrid `{a/b}` (CR 107.4e).
    pub const fn hybrid(a: u8, b: u8) -> Self {
        Self {
            kind: FlexKind::Hybrid,
            a,
            b,
        }
    }

    /// Monocoloured two-generic hybrid `{2/a}` (CR 107.4e, 202.3f).
    pub const fn two_generic(a: u8) -> Self {
        Self {
            kind: FlexKind::TwoGeneric,
            a,
            b: 0,
        }
    }

    /// Single-colour Phyrexian `{a/P}` (CR 107.4f, 202.3g).
    pub const fn phyrexian(a: u8) -> Self {
        Self {
            kind: FlexKind::Phyrexian,
            a,
            b: 0,
        }
    }

    /// Hybrid Phyrexian `{a/b/P}` (CR 107.4f, 202.3g).
    pub const fn hybrid_phyrexian(a: u8, b: u8) -> Self {
        Self {
            kind: FlexKind::HybridPhyrexian,
            a,
            b,
        }
    }

    /// Number of payment choices (CR 118.13).
    pub const fn options(self) -> u8 {
        match self.kind {
            FlexKind::HybridPhyrexian => 3,
            FlexKind::Hybrid | FlexKind::TwoGeneric | FlexKind::Phyrexian => 2,
        }
    }

    /// Whether choice `opt` pays 2 life instead of mana (CR 107.4f, 118.3).
    pub const fn is_life(self, opt: u8) -> bool {
        match self.kind {
            FlexKind::Phyrexian => opt == 1,
            FlexKind::HybridPhyrexian => opt == 2,
            FlexKind::Hybrid | FlexKind::TwoGeneric => false,
        }
    }

    /// Mana value contribution (CR 202.3f, 202.3g).
    pub const fn mana_value(self) -> u8 {
        match self.kind {
            FlexKind::TwoGeneric => 2,
            FlexKind::Hybrid | FlexKind::Phyrexian | FlexKind::HybridPhyrexian => 1,
        }
    }

    /// WUBRG colour bits this symbol contributes (CR 202.2).
    pub const fn colour_mask(self) -> u8 {
        let m = 1u8 << (self.a & 7);
        match self.kind {
            FlexKind::Hybrid | FlexKind::HybridPhyrexian => m | (1u8 << (self.b & 7)),
            FlexKind::TwoGeneric | FlexKind::Phyrexian => m,
        }
    }

    /// Expands choice `opt` into the fixed `pips` vector and `life` payment.
    pub fn apply(self, opt: u8, pips: &mut Pips, life: &mut u16) {
        let add_lane = |pips: &mut Pips, lane: u8, n: u8| {
            if let Some(p) = pips.get_mut(usize::from(lane)) {
                *p = p.saturating_add(n);
            }
        };
        match (self.kind, opt) {
            (FlexKind::Hybrid, 0)
            | (FlexKind::TwoGeneric, 0)
            | (FlexKind::Phyrexian, 0)
            | (FlexKind::HybridPhyrexian, 0) => add_lane(pips, self.a, 1),
            (FlexKind::Hybrid, _) | (FlexKind::HybridPhyrexian, 1) => add_lane(pips, self.b, 1),
            (FlexKind::TwoGeneric, _) => add_lane(pips, GENERIC as u8, 2),
            (FlexKind::Phyrexian, _) | (FlexKind::HybridPhyrexian, _) => {
                *life = life.saturating_add(2);
            }
        }
    }
}
