//! A split card compiles to three rows (CR 709.4): face 0 is the combination
//! (summed cost, union of types), then the left and right halves, each with
//! its own cost and timing; face 0's identity is the union (CR 903.4e). Real
//! faces of the pinned release (fails, never skips, without it).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{Row, compile_card, types};
use gx_front::{lower, ogram};
use gx_ir::card::{Card, Layout};
use gx_prog::spell::Timing;

const SPLIT: &str = "087018b6-6355-4534-9a35-9336b4b7fccc";
const BOTH_TYPES: &str = "19053c47-97ce-4a25-a92c-1f4061e85bf3";

fn rows(id: &str) -> Vec<Row> {
    let dir = ogram::default_dir().expect(ogram::ABSENT);
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let l = cards
        .iter()
        .find(|l| l.oracle_id == id)
        .expect("in the pool");
    assert_eq!(l.layout, Layout::Split);
    let faces: Vec<&Card> = std::iter::once(&l.card).chain(&l.faces).collect();
    compile_card(&faces, l.layout, &Subtypes::default()).expect("the split card compiles")
}

#[test]
fn a_split_card_is_three_rows() {
    let r = rows(SPLIT);
    assert_eq!(r.len(), 3);
    // Face 0 is the combined cost and colours (CR 709.4).
    assert_eq!(r[0].mana_value, r[1].mana_value + r[2].mana_value);
    let halves = (r[1].colours | r[2].colours) & 0x1f;
    assert_eq!(r[0].colours & 0x1f, halves);
    for h in &r[1..] {
        assert!(h.types & (types::INSTANT | types::SORCERY) != 0);
        assert_eq!(
            h.timing,
            if h.types & types::INSTANT != 0 {
                Timing::Instant
            } else {
                Timing::Sorcery
            }
        );
    }
}

#[test]
fn face_zero_identity_is_the_union() {
    let r = rows(SPLIT);
    assert_eq!(r[0].identity, r[0].identity | r[1].identity | r[2].identity);
    assert_eq!(
        r[0].identity & (r[1].colours | r[2].colours) & 0x1f,
        (r[1].colours | r[2].colours) & 0x1f
    );
}

#[test]
fn an_instant_and_a_sorcery_half_make_face_zero_both() {
    let r = rows(BOTH_TYPES);
    assert!(r[0].types & types::INSTANT != 0 && r[0].types & types::SORCERY != 0);
    assert_ne!(r[1].timing, r[2].timing);
}
