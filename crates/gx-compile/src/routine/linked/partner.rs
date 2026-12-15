//! `gx-compile::routine::partner`: the name a "partner with" card's entry
//! search finds (CR 702.124j).
//!
//! The search's name is the printed name of the card's partner, which the
//! program does not give the compiler as an id: the engine reads the card the
//! source's pair names (`Program::meld_pair`, `FilterCx::meld_name`). So a
//! name in a search compiles to that atom only for the one name the face's own
//! "partner with" ability carries; any other name in a search keeps
//! `engine:name filter`. The scope is the face being compiled: [`super::face`]
//! sets it with the link.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use std::cell::RefCell;

use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::filter::Filter;
use gx_ir::keyword::Keyword;

thread_local! {
    /// The name the face being compiled has a "partner with" ability for, set by [`face`].
    static NAME: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// The face's partner name until dropped, then the previous one is restored.
pub(super) struct Held(Option<String>);

impl Drop for Held {
    fn drop(&mut self) {
        NAME.replace(self.0.take());
    }
}

/// Marks `c`'s "partner with" name as the face's, for the searches compiled
/// while the guard lives.
pub(super) fn hold(c: &Card) -> Held {
    let name = c.abilities.iter().find_map(|a| match a {
        Ability::Keyword(Keyword::PartnerWith(n)) => Some(n.clone()),
        _ => None,
    });
    Held(NAME.replace(name))
}

/// Whether `f` is the one name the face's "partner with" ability carries.
pub(crate) fn is_partner(f: &Filter) -> bool {
    matches!(f, Filter::Named(n) if NAME.with_borrow(|p| p.as_deref() == Some(n.as_str())))
}
