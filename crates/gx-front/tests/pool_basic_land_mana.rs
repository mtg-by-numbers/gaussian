//! CR 305.6 over the pool of the pinned release: every lowered card face and
//! every token face that is a land with a basic land type has exactly one
//! `{T}: Add` ability per such type, and a face that is not a land has none
//! from its subtypes. Failures name Oracle ids, never names. Skips, saying so,
//! when the release is absent.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::{Effect, Mana};
use gx_front::ir::filter::CardType;
use gx_front::json::Value;
use gx_front::lower::{self, tokens};
use gx_front::ogram::{self, Release};

const BASICS: [(&str, Mana); 5] = [
    ("Plains", Mana::W),
    ("Island", Mana::U),
    ("Swamp", Mana::B),
    ("Mountain", Mana::R),
    ("Forest", Mana::G),
];

/// How many abilities are a lone `{T}: Add` of one `mana`.
fn tap_adds(abilities: &[Ability], mana: Mana) -> usize {
    abilities
        .iter()
        .filter(|a| match a {
            Ability::Activated { cost, body, .. } => {
                cost.parts.len() == 1
                    && matches!(body.effects.as_slice(), [Effect::AddMana(m)] if m.len() == 1 && m[0] == (mana, 1))
            }
            _ => false,
        })
        .count()
}

/// A land has one `{T}: Add` per basic type it has; a face that is not a land
/// has none from its subtypes.
fn check(id: &str, what: &str, types: &[CardType], subs: &[String], ab: &[Ability], bad: &mut Vec<String>) {
    let land = types.contains(&CardType::Land);
    for (name, mana) in BASICS {
        if !subs.iter().any(|s| s == name) {
            continue;
        }
        let (got, want) = (tap_adds(ab, mana), usize::from(land));
        if got != want {
            bad.push(format!("{id} {what}: {got} {mana:?} tap-add abilities, want {want}"));
        }
    }
}

/// Every `recipe.Defined` object under `v`.
fn defined<'a>(v: &'a Value, out: &mut Vec<&'a Value>) {
    match v {
        Value::Obj(m) => {
            for (k, x) in m {
                match (k.as_str(), x.get("Defined")) {
                    ("recipe", Some(d)) => out.push(d),
                    _ => defined(x, out),
                }
            }
        }
        Value::Arr(a) => a.iter().for_each(|x| defined(x, out)),
        _ => {}
    }
}

#[test]
fn pool_faces_have_the_mana_abilities_of_their_basic_types() {
    let Some(dir) = ogram::default_dir() else {
        println!("pool_basic_land_mana: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let mut bad = Vec::new();
    let (mut cards, mut toks) = (0, 0);
    for l in lower::cached_shared(&rel).expect("the lowered table").iter() {
        for (i, c) in std::iter::once(&l.card).chain(&l.faces).enumerate() {
            cards += 1;
            check(&l.oracle_id, &format!("card face {i}"), &c.types, &c.subtypes, &c.abilities, &mut bad);
        }
    }
    rel.faces(|f, _| {
        let mut found = Vec::new();
        defined(&f.card, &mut found);
        for d in found {
            // A recipe the front end refuses is not lowered, so not checked.
            if let Ok(t) = tokens::face(d) {
                toks += 1;
                check(&f.oracle_id, "token face", &t.types, &t.subtypes, &t.abilities, &mut bad);
            }
        }
    })
    .expect("the faces decode");
    bad.sort();
    bad.dedup();
    println!("pool_basic_land_mana: {cards} card faces, {toks} token faces, {} bad", bad.len());
    assert!(cards > 10_000 && toks > 0, "{cards} cards, {toks} tokens");
    assert!(bad.is_empty(), "{} faces:\n{}", bad.len(), bad.join("\n"));
}
