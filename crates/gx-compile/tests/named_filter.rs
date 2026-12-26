//! A card name in a filter (CR 201.4): `Filter::Named` outside a meld set compiles
//! to the `NAME_IS` atom of the card the program's name table gives, and refuses
//! `engine:name filter` when the table lacks the name. Invented cards only.

gx_alloc::install!();

use gx_compile::filter::{Site, Subtypes, compile};
use gx_ir::filter::Filter;
use gx_prog::filter::{atom, cmp};

fn atoms(f: &gx_prog::filter::Filter) -> Vec<(u8, u8, i16)> {
    f.atoms[..usize::from(f.atoms_n)]
        .iter()
        .map(|a| (a.kind, a.cmp, a.value))
        .collect()
}

#[test]
fn a_named_filter_compiles_to_the_name_table_id() {
    let st = Subtypes::default();
    st.set_card_names([("Stand In", 3), ("Other", 4)]);
    let f = compile(&Filter::Named("Stand In".into()), Site::Routine, &st).expect("compiles");
    assert_eq!(atoms(&f), [(atom::NAME_IS, cmp::EQ, 3)]);
    let n = compile(
        &Filter::Not(Box::new(Filter::Named("Other".into()))),
        Site::Routine,
        &st,
    )
    .expect("compiles");
    assert_eq!(atoms(&n), [(atom::NAME_IS, cmp::NE, 4)]);
}

#[test]
fn a_name_the_table_lacks_refuses() {
    let e = compile(&Filter::Named("Stand In".into()), Site::Routine, &Subtypes::default());
    assert_eq!(e.err().as_deref(), Some("engine:name filter"));
}

#[test]
fn an_absent_name_on_an_active_table_gets_one_stable_noncard_id() {
    let st = Subtypes::default();
    st.set_card_names([("Stand In", 1)]);
    let a = compile(&Filter::Named("Absent Partner".into()), Site::Routine, &st).expect("compiles");
    let b = compile(&Filter::Named("Absent Partner".into()), Site::Routine, &st).expect("compiles");
    let c = compile(&Filter::Named("Other Token".into()), Site::Routine, &st).expect("compiles");
    let id_a = atoms(&a)[0].2 as u16;
    let id_b = atoms(&b)[0].2 as u16;
    let id_c = atoms(&c)[0].2 as u16;
    assert!(id_a >= 0xC000 && id_a != 0xFFFF);
    assert_eq!(id_a, id_b, "repeated lookups share one id");
    assert_ne!(id_a, id_c, "distinct absent names get distinct ids");
    assert_eq!(st.card_name("Absent Partner"), Some(id_a));
    assert_eq!(st.card_name("Other Token"), Some(id_c));
}
