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
use crate::keyword::Keyword;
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
    /// The other face of a transforming double-faced token (CR 111.10i,
    /// 712.1, 701.53b), or `None` for a token of one face. A copy of such a
    /// token is a token with the same two faces (CR 707.8a).
    pub back: Option<Box<TokenFace>>,
    /// The effect makes it tapped (CR 614.1d), which no copy of it has (CR 707.2).
    pub tapped: bool,
}

impl TokenFace {
    /// The recipe of a token made by name alone (CR 111.11): it defines nothing,
    /// and the token has the characteristics of the card of that name. It is a
    /// reference to that card, not a face of its own.
    #[must_use]
    pub fn of_card(name: &str) -> Self {
        Self {
            name: Some(name.to_owned()),
            ..Self::default()
        }
    }

    /// The card a recipe names and takes every characteristic from (CR 111.11);
    /// `None` for one that defines its own (CR 111.3), which always has a type.
    #[must_use]
    pub fn card_named(&self) -> Option<&str> {
        self.types
            .is_empty()
            .then_some(self.name.as_deref())
            .flatten()
    }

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

/// Rule-defined artifact tokens the release names explicitly (CR 111.10): the token's
/// name, which is also its one artifact subtype. What such a token does is the rule's, and a card
/// that makes one repeats it in reminder text alone.
pub const NAMED_ARTIFACT_TOKENS: [&str; 1] = ["Heartwood"];

/// A token's size worked out as it is made: power, then toughness (CR 208.2).
pub type Size = (Value, Value);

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

/// Exceptions applied to a token copy's copiable values (CR 707.9b).
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CopyExcept {
    pub set_colours: Option<Vec<Colour>>,
    /// "In addition to its other colors": colours added (CR 707.9b).
    pub add_colours: Vec<Colour>,
    pub add_subtypes: Vec<String>,
    /// The copy has no other subtype of the kind of `add_subtypes`: "it's a Zombie" leaves no other creature
    /// type, "it's a Vehicle artifact" no other artifact type (CR 707.9b, 205.1a).
    pub subtypes_only: bool,
    pub set_pt: Option<(i16, i16)>,
    pub no_mana_cost: bool,
    /// "In addition to its other types": card types added (CR 707.9b, 205.1b).
    pub add_types: Vec<CardType>,
    /// `add_types` are the only card types of the copy ("it loses all other card types", CR 205.1a).
    pub types_only: bool,
    /// "It isn't legendary": supertypes removed (CR 707.9b, 205.4).
    pub remove_supertypes: Vec<Supertype>,
    /// "It's legendary": supertypes added (CR 707.9b, 205.4).
    pub add_supertypes: Vec<Supertype>,
    /// Plain keywords the copy has as a copiable value (CR 707.9a).
    pub add_keywords: Vec<Keyword>,
    /// It has those keywords only if the copy is a creature (CR 707.9f).
    pub if_creature: bool,
    /// Abilities that are no plain keyword, which the copy has as copiable values (CR 707.9a).
    pub add_abilities: Vec<crate::ability::Ability>,
    /// "It has this ability": the ability that makes the copy is one of them (CR 707.9a).
    pub this_ability: bool,
    /// "Its name is X": the copy's name, a copiable value (CR 707.9b, 201.2).
    pub name: Option<String>,
    /// The copy was made by the card's own embalm ability (CR 702.128a): its token
    /// enters marked as embalmed for the entry that asks whether it was.
    pub embalmed: bool,
}

impl CopyExcept {
    pub fn is_empty(&self) -> bool {
        self.set_colours.is_none()
            && self.add_colours.is_empty()
            && self.add_supertypes.is_empty()
            && self.add_subtypes.is_empty()
            && self.set_pt.is_none()
            && !self.no_mana_cost
            && self.add_types.is_empty()
            && self.remove_supertypes.is_empty()
            && self.add_keywords.is_empty()
            && self.add_abilities.is_empty()
            && !self.this_ability
            && self.name.is_none()
            && !self.embalmed
    }
}

/// "Create N tokens that are copies of an object" (CR 707.2, 701.7a, 707.9b):
/// how many, who creates them (their owner and controller, CR 111.2), and the
/// object whose copiable values each one takes (with any `except`ions).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CopyTokens {
    /// How many: a fixed number, X, or a count (CR 107.3).
    pub count: Value,
    /// The player who creates them.
    pub who: PlayerRef,
    /// The object copied.
    pub of: crate::filter::ObjRef,
    /// Copy exceptions applied as part of the copiable values (CR 707.9b).
    pub except: CopyExcept,
    /// Each token enters tapped (CR 701.7a, 110.5b).
    pub tapped: bool,
}

/// "For each object of a set, create a token that is a copy of it" (CR 707.2,
/// 701.7a, 608.2f): one token per member, all made together; the members are read
/// as they are when the effect resolves.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CopyEach {
    /// The player who creates them.
    pub who: PlayerRef,
    /// The objects copied.
    pub of: crate::filter::ObjSet,
    /// Copy exceptions applied as part of the copiable values (CR 707.9b).
    pub except: CopyExcept,
    /// Each token enters tapped (CR 701.7a, 110.5b).
    pub tapped: bool,
}

/// Tokens made by `make`, any effect that creates tokens and nothing else, that enter in `state`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TokensEnter {
    /// How they are made, tapped or not.
    pub make: crate::effect::Effect,
    /// What they are doing as they enter.
    pub state: EnterState,
}

/// What a token is doing as it enters the battlefield.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EnterState {
    /// Attacking this player, or the player or planeswalker its controller chooses (CR 508.4).
    Attacking(Option<PlayerRef>),
    /// Attacking this player or a planeswalker they control, as its controller chooses (CR 508.4).
    AttackingOrWalker(PlayerRef),
    /// Blocking this attacker (CR 509.4).
    Blocking(crate::filter::ObjRef),
    /// Attached to this object (CR 303.4f, 303.7). An Aura with nothing to enchant is not made
    /// (CR 303.4i).
    AttachedTo(crate::filter::ObjRef),
    /// Attached to this player (CR 303.4f, 702.5d).
    AttachedToPlayer(PlayerRef),
}
