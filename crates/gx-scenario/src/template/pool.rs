//! Template `short-pool`: a permanent spell and a mana pool equal to, or one unit short of, its cost.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Templates and relations".
//! Text: `templates/short-pool.tpl`. The expected facts come from the printed cost.

use super::expand::{self, Bindings};
use super::face::{Corpus, Face, Sym};
use super::{Case, Expansion};

const TPL: &str = include_str!("../../templates/short-pool.tpl");

/// A permanent that is not a land or an Aura, with a plain mana cost, no X, and no ability that
/// changes costs, grants flash or forbids casting: only keywords other than flash, triggered
/// and activated abilities are allowed.
fn wanted(f: &Face) -> bool {
    let permanent = ["Artifact", "Creature", "Enchantment", "Planeswalker"]
        .iter()
        .any(|t| f.is(t));
    permanent
        && !f.is("Land")
        && !f.is("Instant")
        && !f.is("Sorcery")
        && !f.is("Battle")
        && !f.subtypes.iter().any(|s| s == "Aura")
        && !f.cost.is_empty()
        && !f.cost.contains(&Sym::X)
        && expand::units(&f.cost, 0) > 0
        && expand::mana(&f.cost, 0).is_some()
        && !f.has_keyword("Flash")
        && f.abilities
            .iter()
            .all(|a| matches!(a.kind.as_str(), "Keyword" | "Triggered" | "Activated"))
}

fn class(f: &Face) -> String {
    let kind = |s: &Sym| match s {
        Sym::Generic(_) => 'n',
        Sym::Color(_) => 'c',
        Sym::Hybrid(..) => 'h',
        _ => '?',
    };
    let mut kinds: Vec<char> = f.cost.iter().map(kind).collect();
    kinds.sort_unstable();
    kinds.dedup();
    let coloured = f
        .cost
        .iter()
        .filter(|s| matches!(s, Sym::Color(_) | Sym::Hybrid(..)))
        .count();
    format!(
        "{}/{}/{}/{}",
        f.types.join("+"),
        kinds.iter().collect::<String>(),
        f.colours.len(),
        coloured.min(4)
    )
}

/// Whether the face has a hybrid symbol (used by the wrong-engine test).
pub fn hybrid(f: &Face) -> bool {
    wanted(f) && f.cost.iter().any(|s| matches!(s, Sym::Hybrid(..)))
}

pub fn expand(corpus: &Corpus) -> Expansion {
    let picked = expand::pick(
        corpus.faces.iter().filter(|f| wanted(f)),
        class,
        |f| corpus.supported(&f.oracle_id),
        expand::PER_CLASS,
        expand::CAP,
    );
    let mut cases = Vec::new();
    for f in &picked.faces {
        for (form, castable) in [("exact", true), ("short", false)] {
            let (c, _) = expand::seats(cases.len());
            let pool = if castable {
                expand::mana(&f.cost, 0)
            } else {
                expand::mana_short(&f.cost, 0)
            };
            let Some(pool) = pool else { continue };
            let b: Bindings = [
                ("name", super::case_name("short-pool", f, form)),
                ("id", f.oracle_id.clone()),
                ("c", c.to_string()),
                (
                    "mana",
                    if pool.is_empty() {
                        String::new()
                    } else {
                        format!("mana p{c} {pool}")
                    },
                ),
                (
                    "fact",
                    format!("{}castable @a", if castable { "" } else { "not-" }),
                ),
            ]
            .into();
            cases.push(Case::new("short-pool", &b, TPL));
        }
    }
    cases.truncate(expand::CAP);
    Expansion {
        cases,
        unsupported: picked.unsupported,
    }
}
