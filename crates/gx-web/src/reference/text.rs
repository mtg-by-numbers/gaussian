//! `gx-web::reference::text`: a pasted Commander list read into a
//! [`List`], and the reference `DeckReport` on it.
//!
//! The list is plain text: `Commander` and `Deck` headings (also
//! `Commanders`, `Main`, `Mainboard`, or any heading ending in `:`), then
//! one card per line, `[count[x]] name`, a trailing `(SET) 123` ignored.
//! Names are resolved through the card data, else the engine's pool; a
//! name neither holds is reported, never guessed. A sideboard is not part
//! of a Commander deck and is reported as a problem.
//!
//! Design: [docs/hld/21-web-client.md](../../../../docs/hld/21-web-client.md), "Reference client routes".

use crate::decks::{self, Check, Standing};
use crate::lobby::Lobby;
use crate::out::W;
use crate::pool::List;

/// The longest pasted list read, in bytes.
pub const TEXT_MAX: usize = 32 * 1024;

/// A pasted list, read.
#[derive(Debug, Default)]
pub struct Read {
    /// The resolved cards.
    pub list: List,
    /// Names neither the card data nor the pool holds, first seen first.
    pub unknown: Vec<String>,
    /// Construction problems found while reading.
    pub problems: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Commander,
    Main,
    Side,
}

/// The section a heading line opens, if `line` is one.
fn heading(line: &str) -> Option<Section> {
    let l = line.trim().trim_end_matches(':').to_lowercase();
    match l.as_str() {
        "commander" | "commanders" => Some(Section::Commander),
        "deck" | "main" | "mainboard" => Some(Section::Main),
        "sideboard" | "maybeboard" | "considering" => Some(Section::Side),
        _ if line.trim().ends_with(':') => Some(Section::Main),
        _ => None,
    }
}

/// Reads `text` against the lobby's card data and pool. `Err` is a
/// refusal of the whole text (too long, too many lines, a bad line).
pub fn read(l: &Lobby, text: &str) -> Result<Read, String> {
    if text.len() > TEXT_MAX {
        return Err(format!("a list is at most {} KiB", TEXT_MAX / 1024));
    }
    if text.lines().count() > decks::LINES_MAX {
        return Err(format!("a list has at most {} lines", decks::LINES_MAX));
    }
    let mut out = Read::default();
    let mut at = Section::Main;
    let mut side = 0u32;
    for line in text.lines() {
        if let Some(h) = heading(line) {
            at = h;
            continue;
        }
        let Some(r) = decks::import_line(line) else {
            continue;
        };
        let (n, name) = r?;
        if at == Section::Side {
            side += u32::from(n);
            continue;
        }
        add(l, &mut out, at, n, name);
    }
    if side > 0 {
        out.problems.push(format!(
            "{side} sideboard cards: a Commander deck has no sideboard"
        ));
    }
    if out.list.commanders.is_empty() && out.unknown.is_empty() {
        out.problems
            .push("no commander: name it under a \"Commander\" heading".into());
    }
    Ok(out)
}

fn add(l: &Lobby, out: &mut Read, at: Section, n: u16, name: String) {
    let id =
        l.db.as_ref()
            .and_then(|d| d.oracle_of(&name))
            .or_else(|| l.pool.and_then(|p| p.oracle_of(&name)));
    let Some(id) = id.map(str::to_owned) else {
        if !out.unknown.contains(&name) {
            out.unknown.push(name);
        }
        return;
    };
    let list = &mut out.list;
    if at == Section::Commander {
        if !list.commanders.contains(&id) {
            list.commanders.push(id);
        }
        return;
    }
    match list.main.iter_mut().find(|(o, _)| *o == id) {
        Some((_, k)) => *k = k.saturating_add(n),
        None => list.main.push((id, n)),
    }
}

/// The engine's check of a read list (the deck check of [`decks::check`]);
/// `None` without the release's pool.
pub fn check(l: &Lobby, r: &Read) -> Option<Check> {
    let pool = l.pool?;
    let standing = |id: &str| {
        l.db.as_ref()
            .map_or(Standing::Legal, |d| Standing::of(d.commander(id)))
    };
    Some(decks::check(pool, &r.list, &standing))
}

/// Whether the list may be played: every name known, no problem read, and
/// the engine's check passes.
pub fn playable(r: &Read, c: Option<&Check>) -> bool {
    r.unknown.is_empty() && r.problems.is_empty() && c.is_some_and(Check::playable)
}

/// The reference `DeckReport` on a read list.
pub fn report(l: &Lobby, r: &Read, c: Option<&Check>) -> String {
    let name = |id: &str| super::name_of(l, id);
    let mut problems = r.problems.clone();
    match c {
        None => problems.push("the card release is absent on this server".into()),
        Some(c) => problems.extend(c.illegal.clone()),
    }
    let mut w = W::new();
    w.obj()
        .str("name", "Pasted deck")
        .str("format", "commander");
    w.str("engine", "gaussian")
        .int("cards", r.list.len() as i64);
    w.arr_at("commanders");
    for id in &r.list.commanders {
        w.item_str(&name(id));
    }
    w.end_arr();
    let identity = r
        .list
        .commanders
        .first()
        .map(|id| super::identity_of(l, id))
        .unwrap_or_default();
    w.str("identity", &identity);
    w.bool("legal", problems.is_empty() && r.unknown.is_empty());
    strings(&mut w, "problems", &problems);
    strings(&mut w, "unknown", &r.unknown);
    w.arr_at("unsupported");
    let mut cards: Vec<(String, u16, &[String])> = c.map_or_else(Vec::new, |c| {
        c.unsupported
            .iter()
            .map(|(id, n, why)| (name(id), *n, why.as_slice()))
            .collect()
    });
    cards.sort_by(|a, b| a.0.cmp(&b.0));
    for (n, k, why) in cards {
        w.obj().str("name", &n).int("count", i64::from(k));
        strings(&mut w, "needs", why);
        w.end_obj();
    }
    w.end_arr().arr_at("substituted").end_arr();
    w.bool("playable", playable(r, c));
    w.end_obj();
    w.finish()
}

fn strings(w: &mut W, k: &str, v: &[String]) {
    w.arr_at(k);
    for s in v {
        w.item_str(s);
    }
    w.end_arr();
}
