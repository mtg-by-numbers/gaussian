//! `gx-scenario::run::engine::mutant::statics`: mutations for the
//! card-table words `static pump` and `static grant` (w7-static; CR 604,
//! 301.5c, 303.4e, 613.1f). Each reads the card table wrongly (`program::words`): a
//! static's layer-7c and layer-6 parts dropped, its controller relation
//! dropped, or an attachment's bonus put on its source. A fixture, never a
//! game.

use super::Mutation;

/// One wrong engine for static abilities from card words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StaticWord {
    /// A static's power and toughness change and keyword grant apply
    /// nothing (CR 604.1, 604.2, 613.1f).
    StaticPumpIgnored,
    /// A static's controller relation is dropped: "creatures you control"
    /// reads as every creature (CR 604.2: the effect is the one its
    /// ability describes).
    StaticHitsEveryone,
    /// "Enchanted" or "equipped" reads as the source itself (CR 301.5c,
    /// 303.4e).
    AttachedBonusOnSource,
}

impl Mutation {
    /// Whether this is the static-word mutation `w`.
    pub(in crate::run::engine) fn is_static(self, w: StaticWord) -> bool {
        self == Mutation::Statics(w)
    }
}
