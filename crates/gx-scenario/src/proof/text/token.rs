//! The reader of the tokens an effect makes.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::{Num, Op, Token, colour, keyword, num, only, variant, who, words};
use crate::template::face::{arr_at, at, str_at};
use gx_front::json::Value;

pub(super) fn tokens(a: &Value) -> Option<Vec<Op>> {
    only(a, &["entry", "players", "tokens"])?;
    let w = who(a.get("players")?)?;
    let tapped = only(a.get("entry")?, &["tapped"])?.get("tapped") == Some(&Value::Bool(true));
    let fields = [
        "abilities",
        "card_types",
        "colors",
        "name",
        "power_toughness",
        "subtypes",
        "supertypes",
    ];
    arr_at(a, &["tokens"])?
        .iter()
        .map(|t| {
            only(t, &["amount", "recipe", "words"])?;
            let ("Defined", r) = variant(t.get("recipe")?)? else {
                return None;
            };
            only(r, &fields)?;
            let keywords = arr_at(r, &["abilities"])?
                .iter()
                .map(|b| {
                    (str_at(b, &["kind"]) == Some("Keyword")).then(|| keyword(b.get("args")?))?
                })
                .collect::<Option<_>>()?;
            let fixed = |v: &Value| match num(v)? {
                Num::Is(n) => Some(n),
                _ => None,
            };
            let size = match at(r, &["power_toughness"])? {
                Value::Null => None,
                v => match v.arr()? {
                    [p, t] => Some((fixed(p)?, fixed(t)?)),
                    _ => return None,
                },
            };
            let mut colours: Vec<char> = arr_at(r, &["colors"])?
                .iter()
                .map(colour)
                .collect::<Option<_>>()?;
            colours.sort_unstable();
            let token = Token {
                types: words(r.get("card_types"))?,
                subtypes: words(r.get("subtypes"))?,
                supertypes: words(r.get("supertypes"))?,
                colours,
                size,
                keywords,
                tapped,
            };
            Some(Op::Tokens(w.clone(), num(t.get("amount")?)?, token))
        })
        .collect()
}
