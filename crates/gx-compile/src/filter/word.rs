//! `gx-compile::filter::word`: the defined words that are lists of types,
//! supertypes and subtypes ("historic", CR 700.6; "outlaw", CR 700.12). The
//! grammar's release spells such a word out as an `AnyOf` of its members, so
//! the filter compiler reads the definition from the list; [`cut`] is the
//! test-only wrong compile that forgets one member (docs/hld/16-scenarios.md,
//! "Oracle faces").

use gx_ir::filter::{Filter, Supertype};
use std::borrow::Cow;

/// The members of the `AnyOf` list `v` the compile keeps: all of them, unless
/// a wrong compile that forgets one is on.
pub(super) fn cut(v: &[Filter]) -> Cow<'_, [Filter]> {
    let forgets = |m: &Filter| match m {
        Filter::Subtype(s) if s == "Saga" => crate::toggle::on("historic-forgets-sagas"),
        Filter::Supertype(Supertype::Legendary) => {
            crate::toggle::on("historic-forgets-legendaries")
        }
        Filter::Subtype(s) if s == "Pirate" => crate::toggle::on("outlaw-forgets-pirates"),
        _ => false,
    };
    if v.iter().any(forgets) {
        Cow::Owned(v.iter().filter(|m| !forgets(m)).cloned().collect())
    } else {
        Cow::Borrowed(v)
    }
}
