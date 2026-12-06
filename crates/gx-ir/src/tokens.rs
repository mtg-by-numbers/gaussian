//! `gx-ir::tokens`: the typed IR: token making (CR 111, 701.7).
//!
//! An effect that creates tokens names how many, who creates them (that
//! player owns and controls them, CR 111.2) and a [`TokenFace`]: the
//! characteristics the effect defines (CR 111.3). A token named by its
//! subtypes is named those subtypes plus the word "Token" (CR 111.4,
//! [`TokenFace::name`]).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::ability::Ability;
use crate::filter::{CardType, Colour, PlayerRef, Supertype};
use crate::value::Value;

/// The characteristics a token-making effect defines (CR 111.3): types,
/// supertypes, subtypes, colours, power and toughness, and abilities
/// (keywords among them). It has no mana cost (CR 111.3), so its mana
/// value is 0.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TokenFace {
    /// Card types (CR 205.2).
    pub types: Vec<CardType>,
    /// Supertypes (CR 205.4).
    pub supertypes: Vec<Supertype>,
    /// Subtype names (CR 205.3), in printed order.
    pub subtypes: Vec<String>,
    /// Colours (CR 105.2, 202.2: the effect sets them, not a mana cost).
    pub colours: Vec<Colour>,
    /// Power and toughness, for a creature (CR 208.1).
    pub pt: Option<(i16, i16)>,
    /// Abilities, keywords included, in printed order.
    pub abilities: Vec<Ability>,
    /// The name the effect gives it ("tokens named Cadet", "create X, a
    /// legendary ..."), or `None` for one named by its subtypes (CR 111.4).
    pub name: Option<String>,
}

impl TokenFace {
    /// Its name (CR 111.4): the name the effect gives it, else its subtypes
    /// in printed order, then "Token".
    pub fn name(&self) -> String {
        if let Some(n) = &self.name {
            return n.clone();
        }
        let mut s = self.subtypes.join(" ");
        if !s.is_empty() {
            s.push(' ');
        }
        s.push_str("Token");
        s
    }
}

/// "Create N tokens" (CR 701.7a): how many, who creates them and what
/// they are.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CreateTokens {
    /// How many: a fixed number, X, or a count (CR 107.3).
    pub count: Value,
    /// The player who creates them, their owner and controller (CR 111.2).
    pub who: PlayerRef,
    /// What each one is.
    pub face: TokenFace,
}

/// "Create N tokens that are copies of an object" (CR 707.2, 701.7a): how
/// many, who creates them (their owner and controller, CR 111.2) and the
/// object whose copiable values each one takes. No copy exception (CR
/// 707.9) rides here: one refuses where it is lowered.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CopyTokens {
    /// How many: a fixed number, X, or a count (CR 107.3).
    pub count: Value,
    /// The player who creates them.
    pub who: PlayerRef,
    /// The object copied.
    pub of: crate::filter::ObjRef,
}
