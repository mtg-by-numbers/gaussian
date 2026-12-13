//! A prepare card compiles to two rows (CR 723.1, 903.4): face 0 the creature
//! with only its own characteristics (CR 723.4), face 1 the prepare spell;
//! face 0's colour identity is the union over both faces. Real faces of the
//! pinned release (fails, never skips, without it); a hand-built spell face that
//! is not an instant or sorcery refuses.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{compile_card, types};
use gx_front::{lower, ogram};
use gx_ir::card::{Card, Layout};
use gx_ir::filter::CardType;

const COLLECTOR: &str = "84bb960c-c34e-4979-8c0f-893c85cee27d";

fn pool() -> std::sync::Arc<Vec<lower::Lowered>> {
    let dir = ogram::default_dir().expect(ogram::ABSENT);
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    lower::cached_shared(&rel).expect("the faces decode")
}

fn rows_of(l: &lower::Lowered) -> Result<Vec<gx_compile::layout::Row>, String> {
    let st = Subtypes::default();
    let faces: Vec<&Card> = std::iter::once(&l.card).chain(&l.faces).collect();
    compile_card(&faces, l.layout, &st)
}

#[test]
fn a_prepare_card_is_two_rows_and_face_zero_has_only_its_own_types() {
    let cards = pool();
    let l = cards
        .iter()
        .find(|l| l.oracle_id == COLLECTOR)
        .expect("in the pool");
    assert_eq!(l.layout, Layout::Prepare);
    let rows = rows_of(l).expect("the prepare card compiles");
    assert_eq!(rows.len(), 2);
    assert!(rows[1].types & types::SORCERY != 0);
    assert!(!rows[1].ops.is_empty());
    // CR 723.4: the spell's type and cost are not the card's.
    assert_eq!(rows[0].types & (types::INSTANT | types::SORCERY), 0);
    assert_ne!(rows[0].types & types::CREATURE, 0);
}

#[test]
fn face_zero_identity_holds_every_colour_of_the_prepare_spell() {
    let mut n = 0;
    for l in pool().iter().filter(|l| l.layout == Layout::Prepare) {
        let Ok(rows) = rows_of(l) else { continue };
        n += 1;
        let spell = rows[1].colours & 0x1f;
        assert_eq!(rows[0].identity & spell, spell, "{}", l.oracle_id);
    }
    assert!(n > 0, "no prepare card compiles");
}

#[test]
fn a_prepare_spell_that_is_not_an_instant_or_sorcery_refuses() {
    let st = Subtypes::default();
    let face = Card {
        types: vec![CardType::Creature],
        pt: Some((1, 1)),
        ..Card::default()
    };
    assert_eq!(
        compile_card(&[&face, &face], Layout::Prepare, &st).err(),
        Some("compile:prepare spell".into())
    );
}
