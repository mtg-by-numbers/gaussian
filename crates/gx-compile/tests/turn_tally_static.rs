//! The three cards whose static "as long as you've committed a crime this turn"
//! lowers to the controller's tally of the turn (CR 700.13, 611.3a) compile in
//! full: the compile arm and the gated read already exist. Real cards by
//! Oracle id.

gx_alloc::install!();

use gx_front::ir::arith::History;
use gx_front::ir::{ability::Ability, statics::StaticCond};
use gx_front::{census::Schema, lower, ogram};

#[test]
fn the_three_crime_statics_lower_and_compile() {
    let Some(dir) = ogram::default_dir() else {
        println!("turn_tally_static: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("pinned release");
    let schema = Schema::new(&rel.schema).expect("schema");
    let oids = [
        "2085642e-29be-4e13-81dc-1f2ff6c095eb",
        "852e3d89-64a0-4b32-be2b-b1d6cd7c2f64",
        "8b153452-b4f2-4310-99e2-c729f28be6b9",
    ];
    let mut seen = [false; 3];
    rel.faces(|f, _| {
        let Some(pos) = oids.iter().position(|&id| id == f.oracle_id) else {
            return;
        };
        if f.layout != "normal" || seen[pos] {
            return;
        }
        seen[pos] = true;
        let l = lower::judge(&schema, f).unwrap_or_else(|e| panic!("{}: {e:?}", f.oracle_id));
        let c = gx_compile::layout::compile(&l.card, &gx_compile::filter::Subtypes::default())
            .unwrap_or_else(|e| panic!("{}: compile refuses {e}", f.oracle_id));
        let _ = c;
        assert!(
            l.card.abilities.iter().any(|a| matches!(a, Ability::Static(s)
                if s.cond == Some(StaticCond::TurnHistory(History::Crimes, 1)))),
            "{}: no crime static",
            f.oracle_id
        );
    })
    .expect("faces decode");
    assert!(seen.iter().all(|&s| s), "seen: {seen:?}");
}
