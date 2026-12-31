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
const CARDS: [(&str, &str, bool); 19] = [
    ("0cf18002-1bbe-40b3-ae15-fa51e61e9391", ONCE, true),
    ("13979fb6-91ba-4dd2-9bb9-8dbc7307d433", ONCE, false),
    ("3bdd3090-4503-4382-9a11-3e1cfcdffd71", ONCE, true),
    ("68a2e371-ccf0-4c2a-aeef-c66852811e1a", ONCE, true),
    ("6de2d53c-06e3-4c56-a5cf-c9cb2db42527", ONCE, true),
    ("70538676-2ffb-4cad-827e-b55e81088678", EACH, false),
    ("8512bd08-ecba-4e0e-b65c-8209764a65e5", EACH, false),
    ("8de50bda-1ef6-4ccf-9efc-fab10b7eb2e5", EACH, false),
    ("8f6a3dcf-32e0-48c7-9265-0e298df4a5e4", ONCE, true),
    ("99c8647f-e08d-4217-b637-3f8f2bffdaa3", ONCE, false),
    ("99c8647f-e08d-4217-b637-3f8f2bffdaa3", ONCE, true),
    ("a2900c79-8e55-49f9-b548-5890a753932e", EACH, false),
    ("aab55af7-8084-47b6-910f-75a75a6313a4", EACH, true),
    ("c38cc5fe-936a-4d61-a816-9be773ae1d02", ONCE, true),
    ("c629feae-084c-452f-9c09-4b9716331498", ONCE, true),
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
        st.next_judged();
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
