//! The reader of the tokens an effect makes.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::{Num, Op, Token, at_node, colour, keyword, num, only, variant, who, words};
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
            let made = t.get("recipe")?;
            let ("Defined", r) = variant(made)? else {
                return at_node("token-recipe", made, None);
            };
            only(r, &fields)?;
            // CR 111.10: a predefined artifact token's ability goes with its name; the board
            // checks that it can be activated.
            let sacrificed = words(r.get("card_types"))? == ["Artifact"]
                && ["Treasure", "Gold", "Food", "Clue", "Lander"]
                    .iter()
                    .any(|n| words(r.get("subtypes")).is_some_and(|s| s == [*n]));
            let keywords = arr_at(r, &["abilities"])?
                .iter()
                .filter(|b| !(sacrificed && str_at(b, &["kind"]) == Some("Activated")))
                .map(|b| {
                    let word =
                        (str_at(b, &["kind"]) == Some("Keyword")).then(|| keyword(b.get("args")?));
                    at_node("token-ability", b, word.flatten())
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
