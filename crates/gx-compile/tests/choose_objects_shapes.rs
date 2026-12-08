//! Compiling the extended `Operation::ChooseObjects` shapes (CR 608.2d, 700.2,
//! 608.2c, 400.3, 610.3a): unit checks for `ChosenUpTo` (`Tap`, `Move`,
//! `Destroy`), generalized `ChooseMove`, and `ChooseCards` (`AnyNumber`,
//! `LibraryShuffled`), plus end-to-end compile of real faces from the release.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::effect::{Body, ChooseCards, Destination, Effect};
use gx_ir::filter::{CardType, ChosenUpTo, Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::value::Value;
use gx_prog::op::Opcode;

fn bf(filter: Filter) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    }
}

fn chosen(n: u8, filter: Filter) -> ObjSet {
    ObjSet::ChosenUpTo(Box::new(ChosenUpTo {
        player: PlayerRef::You,
        set: bf(filter),
        n,
    }))
}

fn body(effects: Vec<Effect>) -> Body {
    Body {
        targets: Vec::new(),
        effects,
        ..Default::default()
    }
}

/// CR 608.2d, 400.3, 608.2c: returning any number of permanents uses one
/// `CHOOSE_OBJS` pick list (`255 << 8`), `MOVE_SET s0, #1, #0`, and leaves
/// `s0` for a later `Count(Moved(0))`.
#[test]
fn move_chosen_any_number_and_count_compiles() {
    let b = body(vec![
        Effect::Move(
            chosen(
                u8::MAX,
                Filter::AllOf(vec![
                    Filter::Permanent,
                    Filter::Type(CardType::Land),
                    Filter::Controller(Relation::You),
                ]),
            ),
            Destination::Hand,
        ),
        Effect::Draw(
            PlayerSet::One(PlayerRef::You),
            Value::Count(Box::new(ObjSet::Moved(0))),
        ),
    ]);
    let got = routine::compile(&b, &Subtypes::default()).expect("compiles");
    let ops: Vec<u16> = got.ops.iter().map(|o| o.code()).collect();
    assert!(
        ops.contains(&(Opcode::ChooseObjs as u16)),
        "CHOOSE_OBJS missing: {ops:?}"
    );
    assert!(
        ops.contains(&(Opcode::MoveSet as u16)),
        "MOVE_SET missing: {ops:?}"
    );
    assert!(
        ops.contains(&(Opcode::CountSet as u16)),
        "COUNT_SET missing: {ops:?}"
    );
}

/// CR 608.2d, 701.26a: tapping up to N permanents compiles to `CHOOSE_OBJS`
/// plus a batched `TAP` loop over `s0`.
#[test]
fn tap_chosen_up_to_compiles() {
    let b = body(vec![Effect::Tap(chosen(
        2,
        Filter::Type(CardType::Creature),
    ))]);
    let got = routine::compile(&b, &Subtypes::default()).expect("compiles");
    let want = assemble_text(
        "ADD r0, ctx.controller, #512\nCHOOSE_OBJS r1, #0, r0\nBATCH_OPEN\n\
         FOR_EACH_IN r2, s0, #6\nTAP r2\nNEXT #3\nBATCH_CLOSE\nRET",
    )
    .expect("expected text");
    assert_eq!(format!("{:?}", got.ops), format!("{want:?}"));
}

/// CR 608.2d, 701.24a: shuffling any number of cards from your hand into your
/// library compiles to `CHOOSE_HAND` with the up-to bit and no count (`8192`),
/// `MOVE_SET`, and `SHUFFLE`.
#[test]
fn choose_cards_any_number_shuffled_compiles() {
    let b = body(vec![
        Effect::ChooseCards(Box::new(ChooseCards {
            player: PlayerRef::You,
            set: ObjSet::Zone {
                zone: Zone::Hand,
                players: Some(PlayerSet::One(PlayerRef::You)),
                filter: Filter::Card,
            },
            n: 0,
            upto: true,
            to: Some(Destination::LibraryShuffled),
            tapped: false,
        })),
        Effect::Draw(
            PlayerSet::One(PlayerRef::You),
            Value::Count(Box::new(ObjSet::Moved(0))),
        ),
    ]);
    let got = routine::compile(&b, &Subtypes::default()).expect("compiles");
    let codes: Vec<u16> = got.ops.iter().map(|o| o.code()).collect();
    assert!(
        codes.contains(&(Opcode::ChooseHand as u16)),
        "CHOOSE_HAND missing: {codes:?}"
    );
    assert!(
        codes.contains(&(Opcode::MoveSet as u16)),
        "MOVE_SET missing: {codes:?}"
    );
    assert!(
        codes.contains(&(Opcode::Shuffle as u16)),
        "SHUFFLE missing: {codes:?}"
    );
    assert!(
        codes.contains(&(Opcode::CountSet as u16)),
        "COUNT_SET missing: {codes:?}"
    );
}

/// Real cards lowered by the extended `m1p_choose` and `m1_t15` lanes compile
/// cleanly end to end.
#[test]
fn real_choose_objects_cards_compile() {
    let Some(dir) = ogram::default_dir() else {
        println!("choose_objects_shapes: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release");
    let ix = Index::open(&rel).expect("lowered index");
    let st = Subtypes::default();
    let ids = [
        // Tap any number of untapped permanents + read count
        "38a3e144-93ad-497b-9b29-7040b6f337e1",
        "6c943c9d-090b-41c1-9003-24c91601e589",
        // Return / exile any number or up to N permanents (CHOOSE_OBJS)
        "b1d43244-38b3-498d-8522-9b4011998a66",
        "cd76e1a4-d6ff-419a-a881-1b77eb6ae581",
        "d9ecb346-7745-4106-a3e1-c467a3b91ec7",
        "121f6c96-2911-4ee3-b14e-d3b143eb14c3",
        "6bdc4996-f7d9-4dc4-b70a-aa63f6816b1d",
        "cab092f9-b7ff-43b9-935f-310869a4daf8",
        // Choose any number of cards from hand
        "ff0ab867-b710-4b1a-baed-95fc3cf68f79",
        "e7f735ce-e53b-40c0-b449-1f28fdfb2484",
        "8496a8f1-f505-403a-8007-c35aedb90e2d",
        "3999cd64-ff5c-4e2c-8aa6-d14f9f8a2b4c",
        // Single card from hand to library / exile
        "00749bad-dded-4fec-bf34-ff14cf561c26",
        "4f9942ee-d3fd-4c01-93eb-870d642ebd83",
        "b019cc20-d32d-4cdf-80cc-eafb3f78db88",
        // Generalized ChooseMove
        "acc74d59-f587-46a2-a90b-865f721d494d",
        "1820b6e9-83fd-40b9-953e-ba1a8ae69614",
        "c6c1e576-7197-4067-8cd1-aa535188e1b8",
    ];
    let mut errs = Vec::new();
    for id in ids {
        let l = ix
            .lower_one(id)
            .expect("read")
            .unwrap_or_else(|| panic!("{id} should lower"));
        let faces: Vec<&gx_ir::card::Card> = std::iter::once(&l.card).chain(&l.faces).collect();
        if let Err(e) = gx_compile::layout::compile_lowered(&faces, l.layout, &[], None, &st) {
            errs.push(format!("{id}: {e}"));
        }
    }
    assert!(errs.is_empty(), "compile failures:\n{}", errs.join("\n"));
}
