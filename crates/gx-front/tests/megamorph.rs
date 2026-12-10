//! Lowering for Megamorph (CR 702.37b): a mana-only turn-face-up cost with no
//! filter or amount lowers to `Ability::Keyword(Keyword::Megamorph(cost))`;
//! non-mana costs, `{X}` costs, or a filter/amount refuse
//! `engine:mechanic Megamorph`; real megamorph faces lower cleanly.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::index::Index;
use gx_front::lower::mech;
use gx_front::ogram::{self, Release};
use gx_ir::ability::Ability;
use gx_ir::cost::ManaCost;
use gx_ir::keyword::Keyword;

/// Real pure-megamorph creature (6/5, cost `{5}{G}`, megamorph `{6}{G}`).
const MEGAMORPH_CREATURE: &str = "05221ba6-53fd-4f45-b8b4-493724f75963";

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn mana(pips: [u8; 6], generic: u8) -> ManaCost {
    ManaCost {
        pips,
        generic,
        ..ManaCost::default()
    }
}

#[test]
fn megamorph_mechanic_lowers_to_keyword() {
    assert!(mech::MECHANICS.contains(&"Megamorph"));
    let v = json(
        r#"{"kind":"Mechanic","args":{"mechanic":"Megamorph","cost":{"parts":[{"Mana":[{"Generic":2},{"Color":"Green"}]}]},"amount":null,"filter":null}}"#,
    );
    assert_eq!(
        mech::ability(&v),
        Some(Ok(Ability::Keyword(Keyword::Megamorph(mana(
            [0, 0, 0, 0, 1, 0],
            2
        )))))
    );
}

#[test]
fn megamorph_with_non_mana_x_or_extra_fields_refuses() {
    for sample in [
        r#"{"kind":"Mechanic","args":{"mechanic":"Megamorph","cost":{"parts":[{"Life":{"kind":"Constant","args":2}}]},"amount":null,"filter":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Megamorph","cost":{"parts":[{"Mana":["X",{"Color":"Green"}]}]},"amount":null,"filter":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Megamorph","cost":{"parts":[{"Mana":[{"Generic":2}]}]},"amount":{"kind":"Constant","args":1},"filter":null}}"#,
        r#"{"kind":"Mechanic","args":{"mechanic":"Megamorph","cost":{"parts":[{"Mana":[{"Generic":2}]}]},"amount":null,"filter":{"kind":"Any"}}}"#,
    ] {
        let v = json(sample);
        assert_eq!(
            mech::ability(&v),
            Some(Err("engine:mechanic Megamorph".to_owned())),
            "sample should refuse: {sample}"
        );
    }
}

#[test]
fn real_megamorph_face_lowers() {
    let Some(dir) = ogram::default_dir() else {
        println!("megamorph: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    let lowered = ix
        .lower_one(MEGAMORPH_CREATURE)
        .expect("lower_one succeeds")
        .expect("megamorph face lowers");
    assert_eq!(
        lowered.card.abilities,
        vec![Ability::Keyword(Keyword::Megamorph(mana(
            [0, 0, 0, 0, 1, 0],
            6
        )))]
    );
}
