//! Aftermath and fuse on a split card (CR 702.127a, 702.102a-d): face 0's
//! `split` byte carries them, a fuse card's face 0 becomes the fused spell
//! (both halves' targets in order, a lone `RET`, the larger register counts),
//! and what a fused spell cannot be refuses by name. Real faces of the pinned
//! release (fails, never skips, without it) and hand-built halves.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::fused as split;
use gx_compile::layout::{Row, compile_card};
use gx_compile::routine;
use gx_front::{lower, ogram};
use gx_ir::ability::Ability;
use gx_ir::card::{Card, Layout};
use gx_ir::cost::ManaCost;
use gx_ir::filter::CardType;
use gx_ir::keyword::Keyword;

const AFTERMATH: &str = "16da9e4b-c6ee-4e70-8653-31ca147f3b01";
const FUSE: &str = "0741151a-fec0-4ed3-9295-0d0f56d24165";
const FUSE_NO_TARGETS: &str = "44c7c6bb-2592-4d7c-8485-1815093e70be";
const FUSE_ANY_NUMBER: &str = "d4424585-9564-4ec2-8267-3f5438e1f29e";

fn rows(id: &str) -> Vec<Row> {
    compiled(id).expect("the split card compiles")
}

fn compiled(id: &str) -> Result<Vec<Row>, String> {
    let dir = ogram::default_dir().expect(ogram::ABSENT);
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let l = cards
        .iter()
        .find(|l| l.oracle_id == id)
        .expect("in the pool");
    let faces: Vec<&Card> = std::iter::once(&l.card).chain(&l.faces).collect();
    compile_card(&faces, l.layout, &Subtypes::default())
}

#[test]
fn the_split_bits_are_the_views() {
    assert_eq!((split::FUSE, split::AFTERMATH), (1, 2));
}

#[test]
fn aftermath_sets_its_bit_on_face_zero() {
    let r = rows(AFTERMATH);
    assert_eq!(r.len(), 3);
    assert_eq!(r[0].split, split::AFTERMATH);
    assert_eq!((r[1].split, r[2].split), (0, 0));
}

#[test]
fn a_fuse_card_face_zero_is_the_fused_spell() {
    let r = rows(FUSE);
    assert_eq!(r[0].split, split::FUSE);
    let want: Vec<_> = r[1].targets.iter().chain(&r[2].targets).collect();
    assert_eq!(r[0].targets.len(), 4);
    assert_eq!(r[0].targets.iter().collect::<Vec<_>>(), want);
    let (l, h) = (r[1].regs, r[2].regs);
    assert_eq!(
        r[0].regs,
        (l & 0xf).max(h & 0xf) | ((l >> 4).max(h >> 4) << 4)
    );
    assert_eq!(r[0].ops, routine::assemble_text("RET").expect("RET"));
    assert!(r[0].words.is_empty() && r[0].adds.is_empty());
    // The combined cost stays (CR 702.102c).
    assert_eq!(r[0].mana_value, r[1].mana_value + r[2].mana_value);
}

#[test]
fn a_fuse_card_without_targets_has_none() {
    let r = rows(FUSE_NO_TARGETS);
    assert_eq!(r[0].split, split::FUSE);
    assert!(r[0].targets.is_empty());
}

/// CR 601.2c: "any number of targets" in a half has no place in the fused row (a fused cast
/// would lose its picks), so the card stays refused by name.
#[test]
fn a_fused_half_with_any_number_of_targets_refuses() {
    assert_eq!(
        compiled(FUSE_ANY_NUMBER).err(),
        Some("engine:fused target count".into())
    );
}

fn half(x: u8) -> Card {
    Card {
        types: vec![CardType::Instant],
        cost: Some(ManaCost {
            generic: 1,
            x,
            ..ManaCost::default()
        }),
        ..Card::default()
    }
}

fn with(c: Card, k: Keyword) -> Card {
    let mut c = c;
    c.abilities.push(Ability::Keyword(k));
    c
}

#[test]
fn aftermath_on_the_left_half_refuses() {
    let st = Subtypes::default();
    let (c, l, r) = (half(0), with(half(0), Keyword::Aftermath), half(0));
    assert_eq!(
        compile_card(&[&c, &l, &r], Layout::Split, &st).err(),
        Some("engine:aftermath left half".into())
    );
}

#[test]
fn a_fused_half_with_x_refuses() {
    let st = Subtypes::default();
    let c = with(half(0), Keyword::Fuse);
    let (l, r) = (with(half(1), Keyword::Fuse), with(half(0), Keyword::Fuse));
    assert_eq!(
        compile_card(&[&c, &l, &r], Layout::Split, &st).err(),
        Some("engine:fused spell".into())
    );
}

#[test]
fn a_plain_split_keeps_split_zero() {
    let st = Subtypes::default();
    let (c, l, r) = (half(0), half(0), half(0));
    let rows = compile_card(&[&c, &l, &r], Layout::Split, &st).expect("compiles");
    assert_eq!(rows[0].split, 0);
}
