//! `gx-front::lower::library::zones`: a search of several of your zones in one instruction
//! (CR 701.23a, 701.23b, 701.24a), onto [`Library::SearchZones`].
//!
//! `Search` with `also` (the graveyard, the hand or both) and `either` is "search your library
//! and/or graveyard (and/or hand)": the searcher chooses whether the library is searched, and a
//! later `Condition::Searched` of that result ([`searched`]) is `Cond::LibrarySearched`. Without
//! `either` every zone is searched. The choices are one, of up to a constant number of cards, or
//! two to five of up to one card each ([`super::pair`]'s form).
//!
//! Refused by name: a number that is not "up to" a constant or "any number" (`shape:search count`); a
//! constraint (`shape:search constraint`); a zone named twice or another zone (`shape:search also`);
//! several choices with every zone searched, where each kind's graveyard match has to be found
//! (`shape:search also`); another player's zones (`engine:search another library`): the release does
//! not tell "all cards", which finds every match of a public graveyard, from "any number of cards"
//! (CR 400.2, 701.23b).

use super::{count, field, seats};
use crate::json::Value;
use crate::lower::filter::filter;
use crate::lower::{Refusal, args, empty, shape};
use gx_ir::flow::Cond;
use gx_ir::library::{Library, SearchZones};

/// The most kinds of card one search asks for.
const MAX_KINDS: usize = 5;

/// The `Search` with arguments `a`, which names zones in `also`.
pub(super) fn search(a: &Value) -> Result<Library, Refusal> {
    let (mut graveyard, mut hand) = (false, false);
    for z in field(a, "also").arr().unwrap_or(&[]) {
        let named = match z.str() {
            Some("Graveyard") => &mut graveyard,
            Some("Hand") => &mut hand,
            _ => return Err(shape("search also")),
        };
        if core::mem::replace(named, true) {
            return Err(shape("search also"));
        }
    }
    let asked = matches!(a.get("either"), Some(Value::Bool(true)));
    let choices = field(a, "choices").arr().unwrap_or(&[]);
    if choices.is_empty() || choices.len() > MAX_KINDS || (choices.len() > 1 && !asked) {
        return Err(shape("search also"));
    }
    let mut filters = Vec::with_capacity(choices.len());
    let mut max = 1;
    for c in choices {
        if !empty(c.get("constraints")) {
            return Err(shape("search constraint"));
        }
        let (n, exact) = count(field(c, "count"))?;
        if exact || (choices.len() > 1 && n != 1) {
            return Err(shape("search count"));
        }
        max = n;
        filters.push(filter(field(c, "filter"))?);
    }
    let (searcher, owner) = seats(a)?;
    if searcher != owner {
        return Err("engine:search another library".into());
    }
    Ok(Library::SearchZones(Box::new(SearchZones {
        searcher,
        owner,
        asked,
        graveyard,
        hand,
        filters,
        max,
        every: false,
        into: 0,
    })))
}

/// `Condition::Searched(r)`, "if you search your library this way" (CR 701.24a, 608.2c): of the
/// search most recently walked only.
pub(crate) fn searched(c: &Value) -> Result<Cond, Refusal> {
    let r = args(c).int().and_then(|n| u8::try_from(n).ok());
    if !r.is_some_and(super::live_search) {
        return Err(shape("searched"));
    }
    Ok(Cond::LibrarySearched)
}
