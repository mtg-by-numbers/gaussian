//! Every pool card with a cost modifier over the spell's targets (`flag::TARGETING`; CR 601.2c,
//! 601.2f), and how often it applies. An effect about the spell ("spells that target <objects>")
//! applies once however many of its targets pass (`flag::ONCE_PER_SPELL`); an ability a class of
//! permanents has itself applies once for each of them that is a target (CR 113.10).
//!
//! A card new to the list fails here: read its wording, then add it with its class.

gx_alloc::install!();
use gx_compile::{filter::Subtypes, layout};
use gx_front::{lower, ogram};
use gx_ir::ability::Ability;
use gx_prog::costmod::{CostMod, flag};

const ONCE: &str = "once per spell";
const EACH: &str = "per target";

/// Oracle id, class, and whether it adds to the cost.
const CARDS: [(&str, &str, bool); 5] = [
    ("aab55af7-8084-47b6-910f-75a75a6313a4", EACH, true),
    ("ddf38a32-302a-4658-9eaf-b813ebe275c9", ONCE, true),
    ("df561b38-fe2a-4db9-a9d4-ec25b1c7572a", ONCE, true),
    ("e233cb5b-7237-4271-8157-9179cc897b6c", ONCE, false),
    ("faf081dc-1fb2-47ac-a9c7-8001b4904120", EACH, true),
];

/// Whether `a` can compile to a cost modifier row.
fn costs(a: &Ability) -> bool {
    match a {
        Ability::CostMod(_) => true,
        Ability::Scoped(x) => costs(&x.ability),
        Ability::Static(s) => gx_compile::costred::granted(s).is_some(),
        _ => false,
    }
}

fn class(m: &CostMod) -> &'static str {
    if m.flags & flag::ONCE_PER_SPELL != 0 { ONCE } else { EACH }
}

#[test]
fn every_modifier_over_targets_has_its_class() {
    let Some(dir) = ogram::default_dir() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let mut found = Vec::new();
    for l in cards.iter() {
        if !l.card.abilities.iter().any(costs) {
            continue;
        }
        let Ok(row) = layout::compile(&l.card, &st) else { continue };
        for m in &row.cost_mods.mods {
            if m.flags & flag::TARGETING != 0 {
                found.push((l.oracle_id.as_str(), class(m), m.flags & flag::INCREASE != 0));
            } else {
                assert_eq!(m.flags & flag::ONCE_PER_SPELL, 0, "{}: read with TARGETING only", l.oracle_id);
            }
        }
    }
    found.sort_unstable();
    assert_eq!(found, CARDS);
}
