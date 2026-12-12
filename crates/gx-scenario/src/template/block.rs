//! Template `block-matrix`: who may block an attacker with an evasion keyword.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Templates and relations".
//! Text: `templates/block-matrix.tpl`. The expected facts come from the printed record.

use super::expand::{self, Bindings};
use super::face::{Corpus, Face};
use super::{Case, Expansion, pass_round};

const TPL: &str = include_str!("../../templates/block-matrix.tpl");
const EVASION: [&str; 6] = [
    "Flying",
    "Fear",
    "Intimidate",
    "Shadow",
    "Horsemanship",
    "Skulk",
];
const EXCLUDED: [&str; 4] = ["Protection", "Defender", "Menace", "Landwalk"];

fn creature(f: &Face) -> bool {
    f.types == ["Creature"]
}

/// The eight fixed blockers, found by shape in the printed record.
const ROLES: [fn(&Face) -> bool; 8] = [
    |f| creature(f) && f.vanilla() && f.size == Some((2, 2)) && f.colours == ['W'],
    |f| creature(f) && f.vanilla() && f.size == Some((2, 2)) && f.colours == ['B'],
    |f| f.types.len() == 2 && f.is("Artifact") && f.is("Creature") && f.vanilla(),
    |f| creature(f) && f.keywords == ["Flying"] && f.only_keywords(),
    |f| creature(f) && f.keywords == ["Reach"] && f.only_keywords(),
    |f| creature(f) && f.keywords == ["Shadow"] && f.only_keywords(),
    |f| creature(f) && f.keywords == ["Horsemanship"] && f.only_keywords(),
    |f| creature(f) && f.vanilla() && f.size.is_some_and(|(p, _)| p >= 9),
];

/// Whether `blocker` may block `attacker`: every keyword of the attacker allows it
/// (CR 702.9b, 702.13b, 702.28b, 702.31b, 702.36b, 702.118b), and a shadow creature blocks only
/// a shadow creature.
pub fn may_block(attacker: &Face, blocker: &Face) -> bool {
    let power = |f: &Face| f.size.map_or(0, |(p, _)| p);
    let by_kw = attacker.keywords.iter().all(|k| match k.as_str() {
        "Flying" => blocker.has_keyword("Flying") || blocker.has_keyword("Reach"),
        "Fear" => blocker.is("Artifact") || blocker.colours.contains(&'B'),
        "Intimidate" => {
            blocker.is("Artifact") || blocker.colours.iter().any(|c| attacker.colours.contains(c))
        }
        "Shadow" => blocker.has_keyword("Shadow"),
        "Horsemanship" => blocker.has_keyword("Horsemanship"),
        "Skulk" => power(blocker) <= power(attacker),
        _ => true,
    });
    by_kw && (attacker.has_keyword("Shadow") || !blocker.has_keyword("Shadow"))
}

fn wanted(f: &Face) -> bool {
    creature(f)
        && f.size.is_some()
        && f.only_keywords()
        && f.keywords.iter().any(|k| EVASION.contains(&k.as_str()))
        && !f.keywords.iter().any(|k| EXCLUDED.contains(&k.as_str()))
}

fn class(f: &Face) -> String {
    let mut kws: Vec<&str> = f
        .keywords
        .iter()
        .map(String::as_str)
        .filter(|k| EVASION.contains(k))
        .collect();
    kws.sort_unstable();
    kws.dedup();
    format!("{}/{}", kws.join("+"), f.colours.iter().collect::<String>())
}

pub fn expand(corpus: &Corpus) -> Expansion {
    let blockers: Option<Vec<&Face>> = ROLES.iter().map(|r| corpus.first(r)).collect();
    let Some(blockers) = blockers else {
        return Expansion::default();
    };
    let picked = expand::pick(
        corpus.faces.iter().filter(|f| wanted(f)),
        class,
        |f| corpus.supported(&f.oracle_id),
        expand::PER_CLASS,
        expand::CAP,
    );
    let mut cases = Vec::new();
    for (i, a) in picked.faces.iter().enumerate() {
        let (c, s) = expand::seats(i);
        let mut defs = format!("def \"Attacker\" oracle {}", a.oracle_id);
        let mut setup = format!("card p{c} battlefield \"Attacker\" as @a");
        let mut facts = String::new();
        for (n, b) in blockers.iter().enumerate() {
            defs.push_str(&format!(
                "\ndef \"Blocker {}\" oracle {}",
                n + 1,
                b.oracle_id
            ));
            setup.push_str(&format!(
                "\ncard p{s} battlefield \"Blocker {}\" as @b{}",
                n + 1,
                n + 1
            ));
            let word = if may_block(a, b) {
                "offered"
            } else {
                "not-offered"
            };
            facts.push_str(&format!("{word} block @b{} @a\n", n + 1));
        }
        let b: Bindings = [
            ("name", super::case_name("block-matrix", a, "")),
            ("defs", defs),
            ("setup", setup),
            ("c", c.to_string()),
            ("s", s.to_string()),
            ("passes", pass_round(c)),
            ("facts", facts.trim_end().to_string()),
        ]
        .into();
        cases.push(Case::new("block-matrix", &b, TPL));
    }
    Expansion {
        cases,
        unsupported: picked.unsupported,
    }
}
