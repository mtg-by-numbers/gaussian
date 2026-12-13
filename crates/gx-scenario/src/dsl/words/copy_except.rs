//! `gx-scenario::dsl::words::copy_except`: the `token-copy-except` word
//! (CR 707.9, 707.9b, 707.9f). It makes a token copy of the spell's target
//! with the exceptions it lists, and `if-creature` gates the keywords it
//! gives on what the copy would be (CR 707.9f). `Def::cr2_tokens` holds the
//! result; `run::engine::program::cr2_tokens` links it. Parsing is tooling:
//! it allocates.

use super::{Def, Problem};
use crate::dsl::{Cur, err};

/// One `token-copy-except ...` word: create a token copy of the spell's
/// target creature with copy-exception overrides (CR 707.9b).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct CopyExceptWord {
    /// `colour C...`: replaces colours with this W U B R G mask.
    pub colours: Option<u8>,
    /// `pt P/T`: replaces base power and toughness.
    pub pt: Option<(i16, i16)>,
    /// `subtype NAME`: subtypes added in addition to copied ones.
    pub add_subtypes: Vec<String>,
    /// `no-cost`: removes mana cost (`mana_value = 0`).
    pub no_cost: bool,
    /// `add-type NAME`: card types added to the copied ones (bit mask).
    pub add_types: u16,
    /// `not-legendary`: the copy has no legendary supertype.
    pub not_legendary: bool,
    /// `keyword NAME`: keyword bits (`face::keyword`) the copy has in addition.
    pub keywords: u64,
    pub name: Option<String>, // `name "DEF"`: the copy's name (CR 201.2)
    /// `if-creature`: the `keyword`s are the copy's only when the copy, with
    /// the other exceptions applied, is a creature (CR 707.9f).
    pub if_creature: bool,
}

/// `token-copy-except [colour C...] [pt P/T] [subtype NAME]... [no-cost]`:
/// create a token copy of the target creature with copy exceptions (CR 707.9b).
pub(super) fn token_copy_except(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    if d.cr2_tokens.copy_except.is_some() {
        return err(line, "a def has at most one token-copy-except word");
    }
    let mut ex = CopyExceptWord::default();
    while let Some(w) = c.peek_word() {
        match w {
            "colour" => {
                c.i += 1;
                ex.colours = Some(super::face::colour_words(c, "token-copy-except colour")?);
            }
            "pt" => {
                c.i += 1;
                let s = c.word("P/T")?;
                let Some((p, t)) = s
                    .split_once('/')
                    .and_then(|(p, t)| Some((p.parse().ok()?, t.parse().ok()?)))
                else {
                    return err(line, format!("token-copy-except pt {s:?}: P/T"));
                };
                ex.pt = Some((p, t));
            }
            "subtype" => {
                c.i += 1;
                if ex.add_subtypes.len() >= gx_prog::filter::SUBTYPE_CELLS {
                    return err(line, "token-copy-except: at most four added subtypes");
                }
                ex.add_subtypes.push(c.word("a subtype")?.to_string());
            }
            "add-type" => {
                c.i += 1;
                let w = c.word("a card type")?;
                let Some(i) = crate::dsl::def::TYPES.iter().position(|t| *t == w) else {
                    return err(
                        line,
                        format!("token-copy-except add-type {w:?}: a card type"),
                    );
                };
                ex.add_types |= 1 << i;
            }
            "no-cost" | "not-legendary" => {
                c.i += 1;
                ex.no_cost |= w == "no-cost";
                ex.not_legendary |= w == "not-legendary";
            }
            "keyword" => {
                c.i += 1;
                let w = c.word("a keyword")?;
                let Some(m) = super::face::keyword(w) else {
                    return err(
                        line,
                        format!("token-copy-except keyword {w:?}: a keyword name"),
                    );
                };
                ex.keywords |= m;
            }
            "if-creature" => {
                c.i += 1;
                ex.if_creature = true;
            }
            "name" => {
                c.i += 1;
                ex.name = Some(c.string("the name of a def")?);
            }
            _ => break,
        }
    }
    if ex == CopyExceptWord::default() {
        return err(
            line,
            "token-copy-except: at least one of colour, pt, subtype, no-cost, add-type, not-legendary, keyword or name",
        );
    }
    d.cr2_tokens.copy_except = Some(ex);
    Ok(())
}
