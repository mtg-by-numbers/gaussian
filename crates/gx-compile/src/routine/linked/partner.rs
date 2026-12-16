//! `gx-compile::routine::partner`: the partner name a face carries for
//! "partner with [name]" (CR 702.124j) or meld (CR 701.42a, 701.42b).
//!
//! Both print the partner's name, which the program does not give the compiler
//! as an id: the engine reads the card the source's pair names
//! (`Program::meld_pair`, `FilterCx::meld_name`). So a name compiles to the
//! meld-partner atom only for the one name the face's own ability carries:
//!
//! - `Keyword::PartnerWith(name)` in a library search (`is_partner`),
//! - `Effect::Meld`'s partner name in a count condition (`is_meld_partner_filter`).
//!
//! Any other name keeps `engine:name filter`. The scope is the face being
//! compiled: [`super::face`] sets it with the link.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use std::cell::RefCell;

use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjSet};
use gx_ir::keyword::Keyword;

thread_local! {
    /// The name the face being compiled has a "partner with" ability for, set by [`super::face`].
    static NAME: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The meld partner name carried by an `Effect::Meld` on the face being compiled.
    static MELD: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// The face's partner names until dropped, then the previous ones are restored.
pub(super) struct Held {
    partner_with: Option<String>,
    meld: Option<String>,
}

impl Drop for Held {
    fn drop(&mut self) {
        NAME.replace(self.partner_with.take());
        MELD.replace(self.meld.take());
    }
}

/// Collects every `Filter::Named` inside `f`.
fn all_named<'a>(f: &'a Filter, out: &mut Vec<&'a str>) {
    match f {
        Filter::Named(n) => out.push(n.as_str()),
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().for_each(|x| all_named(x, out)),
        Filter::Not(x) => all_named(x, out),
        _ => {}
    }
}

/// The single non-empty meld partner name named by `Effect::Meld` on `c`, if
/// every `Effect::Meld` on `c` agrees on it.
fn meld_partner(c: &Card) -> Option<String> {
    let mut names = Vec::new();
    for a in &c.abilities {
        let body = match a {
            Ability::Spell(b) | Ability::Activated { body: b, .. } => b,
            Ability::Triggered { body: b, .. } => b,
            _ => continue,
        };
        for e in crate::walk::all(&body.effects) {
            if let Effect::Meld {
                objects: ObjSet::Zone { filter, .. },
                ..
            } = e
            {
                all_named(filter, &mut names);
            }
        }
    }
    let &first = names.first()?;
    (!first.is_empty() && names.iter().all(|&n| n == first)).then(|| first.to_owned())
}

/// Marks `c`'s "partner with" and meld partner names as the face's while the
/// guard lives.
pub(super) fn hold(c: &Card) -> Held {
    let name = c.abilities.iter().find_map(|a| match a {
        Ability::Keyword(Keyword::PartnerWith(n)) => Some(n.clone()),
        _ => None,
    });
    let meld = meld_partner(c);
    Held {
        partner_with: NAME.replace(name),
        meld: MELD.replace(meld),
    }
}

/// Whether `f` is the one name the face's "partner with" ability carries.
pub(crate) fn is_partner(f: &Filter) -> bool {
    matches!(f, Filter::Named(n) if NAME.with_borrow(|p| p.as_deref() == Some(n.as_str())))
}

/// Whether `f` holds at least one `Filter::Named` and every such name matches
/// the face's `Effect::Meld` partner name (CR 701.42b).
pub(crate) fn is_meld_partner_filter(f: &Filter) -> bool {
    let mut names = Vec::new();
    all_named(f, &mut names);
    !names.is_empty()
        && MELD.with_borrow(|p| {
            p.as_deref()
                .is_some_and(|want| names.iter().all(|&n| n == want))
        })
}
