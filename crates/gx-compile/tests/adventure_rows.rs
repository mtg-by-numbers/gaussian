//! An Adventure card compiles to two rows (CR 716.1, 903.4e): face 0 is the
//! creature or land, face 1 the inset instant or sorcery with its own cost and
//! timing; face 0's colour identity is the union over both faces. Real faces
//! of the pinned release (fails, never skips, without it); a hand-built inset
//! that is not an instant or sorcery refuses.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{compile_card, types};
use gx_front::{lower, ogram};
use gx_ir::card::{Card, Layout};
use gx_ir::filter::CardType;
use gx_prog::spell::Timing;

const SORCERY_INSET: &str = "04fbb7aa-0dd4-4ac6-837d-822227fb6356";
const OTHER: &str = "4cc014f3-05e0-442e-9dee-03eab1aa65a3";

fn pool() -> std::sync::Arc<Vec<lower::Lowered>> {
    let dir = ogram::default_dir().expect(ogram::ABSENT);
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    lower::cached_shared(&rel).expect("the faces decode")
}

fn try_rows(l: &lower::Lowered) -> Result<Vec<gx_compile::layout::Row>, String> {
    let st = Subtypes::default();
    let faces: Vec<&Card> = std::iter::once(&l.card).chain(&l.faces).collect();
    compile_card(&faces, l.layout, &st)
}

fn rows_of(l: &lower::Lowered) -> Vec<gx_compile::layout::Row> {
    try_rows(l).expect("the Adventure compiles")
}

#[test]
fn an_adventure_is_two_rows_with_the_inset_timing_and_cost() {
    let cards = pool();
    let l = cards
        .iter()
        .find(|l| l.oracle_id == SORCERY_INSET)
        .expect("in the pool");
    assert_eq!(l.layout, Layout::Adventure);
    let rows = rows_of(l);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].timing, Timing::Sorcery);
    assert!(rows[1].types & types::SORCERY != 0);
    assert_eq!(
        rows[1].mana_value,
        l.faces[0]
            .cost
            .map_or(0, |c| c.generic + c.pips.iter().sum::<u8>())
    );
    assert!(!rows[1].ops.is_empty());
    let other = cards
        .iter()
        .find(|l| l.oracle_id == OTHER)
        .expect("in the pool");
    assert_eq!(rows_of(other).len(), 2);
}

#[test]
fn face_zero_identity_includes_a_colour_only_the_inset_has() {
    let cards = pool();
    let mut found = 0;
    for l in cards.iter().filter(|l| l.layout == Layout::Adventure) {
        let Ok(rows) = try_rows(l) else { continue };
        let (own, inset) = (rows[0].colours & 0x1f, rows[1].colours & 0x1f);
        if inset & !own != 0 {
            found += 1;
            assert_eq!(rows[0].identity & inset, inset, "{}", l.oracle_id);
        }
    }
    assert!(found > 0, "no Adventure card has an inset-only colour");
}

#[test]
fn an_omen_inset_that_is_not_an_instant_or_sorcery_refuses() {
    let st = Subtypes::default();
    let face = Card {
        types: vec![CardType::Creature],
        pt: Some((1, 1)),
        ..Card::default()
    };
    assert_eq!(
        compile_card(&[&face, &face], Layout::Omen, &st).err(),
        Some("compile:omen inset".into())
    );
}

#[test]
fn an_omen_is_two_rows_with_the_inset_timing() {
    let cards = pool();
    let mut n = 0;
    for l in cards.iter().filter(|l| l.layout == Layout::Omen) {
        let Ok(rows) = try_rows(l) else { continue };
        n += 1;
        assert_eq!(rows.len(), 2);
        assert!(rows[1].types & (types::INSTANT | types::SORCERY) != 0);
        assert!(!rows[1].ops.is_empty());
    }
    assert!(n > 0, "no Omen card compiles");
}

#[test]
fn an_inset_that_is_not_an_instant_or_sorcery_refuses() {
    let st = Subtypes::default();
    let face = Card {
        types: vec![CardType::Creature],
        pt: Some((1, 1)),
        ..Card::default()
    };
    assert_eq!(
        compile_card(&[&face, &face], Layout::Adventure, &st).err(),
        Some("compile:adventure inset".into())
    );
}
