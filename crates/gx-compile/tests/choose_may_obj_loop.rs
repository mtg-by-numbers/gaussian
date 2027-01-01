//! Compile-time refusal of `CHOOSE_MAY` inside a non-`EVENT_GROUP`
//! `FOR_EACH_OBJ` loop (Doc 27 Slice 3, #3117, #3153), and inside a
//! `FOR_EACH_IN` loop over more than one object unless it is the single pile
//! pick (#6266).
//!
//! A per-object anonymous yes/no loop over candidate objects cannot be lifted
//! to a pick list and is refused at compile time. A `FOR_EACH_OBJ` over
//! `atom::EVENT_GROUP` (e.g. `evmember::each` around `Effect::Explore`) loads
//! the triggering event's subject and remains allowed.

gx_alloc::install!();

use gx_compile::filter::{self, Site, Subtypes};
use gx_compile::layout;
use gx_compile::routine::validate::{CHOOSE_MAY_IN_OBJ_LOOP, check_routine};
use gx_compile::routine::{self, assemble_text};
use gx_front::{lower, ogram};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::players::{ForEach, Seats};
use gx_ir::value::Value;
use gx_prog::filter::Filter as ProgFilter;
use gx_prog::op::{Arg, Instr, Opcode};

fn encode_filter(pf: &ProgFilter) -> Vec<u32> {
    let mut words = vec![0u32; pf.words()];
    pf.encode(&mut words);
    words
}

fn creature_you_control_words() -> Vec<u32> {
    let f = Filter::AllOf(vec![
        Filter::Zone(Zone::Battlefield),
        Filter::Permanent,
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    ]);
    let pf = filter::compile_x(&f, Site::Routine, &Subtypes::default()).expect("filter compiles");
    assert!(!pf.is_event_group());
    encode_filter(&pf)
}

fn event_group_words() -> Vec<u32> {
    assert!(ProgFilter::EVENT_GROUP.is_event_group());
    encode_filter(&ProgFilter::EVENT_GROUP)
}

#[test]
fn choose_may_inside_candidate_for_each_obj_is_refused() {
    let words = creature_you_control_words();
    let ops = assemble_text(
        "FOR_EACH_OBJ r0, #0, #5\n\
         CHOOSE_MAY r1, ctx.controller\n\
         JUMP_IF_NOT r1, #4\n\
         DESTROY r0\n\
         NEXT #0\n\
         RET",
    )
    .expect("assembles");
    assert_eq!(
        check_routine(&ops, 0, &words).err().as_deref(),
        Some(CHOOSE_MAY_IN_OBJ_LOOP)
    );
}

#[test]
fn choose_may_inside_candidate_loop_with_adds_offset_is_refused() {
    let words = creature_you_control_words();
    let ops = assemble_text(
        "FOR_EACH_OBJ r0, #2, #5\n\
         CHOOSE_MAY r1, ctx.controller\n\
         JUMP_IF_NOT r1, #4\n\
         DESTROY r0\n\
         NEXT #0\n\
         RET",
    )
    .expect("assembles");
    assert_eq!(
        check_routine(&ops, 2, &words).err().as_deref(),
        Some(CHOOSE_MAY_IN_OBJ_LOOP)
    );
}

#[test]
fn choose_may_inside_nested_event_group_within_candidate_loop_is_refused() {
    let cand = creature_you_control_words();
    let eg_off = cand.len();
    let mut words = cand;
    words.extend(event_group_words());
    let ops = assemble_text(&format!(
        "FOR_EACH_OBJ r0, #0, #7\n\
         FOR_EACH_OBJ r1, #{eg_off}, #6\n\
         CHOOSE_MAY r2, ctx.controller\n\
         JUMP_IF_NOT r2, #5\n\
         DESTROY r0\n\
         NEXT #1\n\
         NEXT #0\n\
         RET"
    ))
    .expect("assembles");
    assert_eq!(
        check_routine(&ops, 0, &words).err().as_deref(),
        Some(CHOOSE_MAY_IN_OBJ_LOOP)
    );
}

#[test]
fn choose_may_inside_candidate_loop_within_event_group_is_refused() {
    let eg = event_group_words();
    let cand_off = eg.len();
    let mut words = eg;
    words.extend(creature_you_control_words());
    let ops = assemble_text(&format!(
        "FOR_EACH_OBJ r0, #0, #7\n\
         FOR_EACH_OBJ r1, #{cand_off}, #6\n\
         CHOOSE_MAY r2, ctx.controller\n\
         JUMP_IF_NOT r2, #5\n\
         DESTROY r1\n\
         NEXT #1\n\
         NEXT #0\n\
         RET"
    ))
    .expect("assembles");
    assert_eq!(
        check_routine(&ops, 0, &words).err().as_deref(),
        Some(CHOOSE_MAY_IN_OBJ_LOOP)
    );
}

#[test]
fn choose_may_in_out_of_line_block_returning_to_next_is_refused() {
    let words = creature_you_control_words();
    let ops = assemble_text(
        "FOR_EACH_OBJ r0, #0, #4\n\
         JUMP #5\n\
         DESTROY r0\n\
         NEXT #0\n\
         RET\n\
         CHOOSE_MAY r1, ctx.controller\n\
         JUMP_IF_NOT r1, #3\n\
         JUMP #2",
    )
    .expect("assembles");
    assert_eq!(
        check_routine(&ops, 0, &words).err().as_deref(),
        Some(CHOOSE_MAY_IN_OBJ_LOOP)
    );
}

#[test]
fn explore_event_subject_compiles_with_event_group_for_each_obj_and_choose_may() {
    let body = Body {
        effects: vec![Effect::Explore(ObjRef::EventSubject)],
        ..Default::default()
    };
    let compiled = routine::compile_trigger(&body, &Subtypes::default(), Zone::Graveyard)
        .expect("explore over EventSubject compiles");
    assert!(
        compiled
            .ops
            .iter()
            .any(|o| o.opcode == Opcode::ChooseMay as u8),
        "expected CHOOSE_MAY in explore routine"
    );
    let mut saw_event_group_loop = false;
    for &op in &compiled.ops {
        let Ok(Instr {
            op: Opcode::ForEachObj,
            args: [_, Arg::Imm(idx), _],
        }) = Instr::decode(op)
        else {
            continue;
        };
        let off = usize::from(idx) - compiled.adds.len();
        let pf = ProgFilter::decode(&compiled.words[off..]).expect("filter decodes");
        assert!(pf.is_event_group(), "expected EVENT_GROUP filter");
        saw_event_group_loop = true;
    }
    assert!(saw_event_group_loop, "expected FOR_EACH_OBJ over EVENT_GROUP");
    check_routine(&compiled.ops, compiled.adds.len(), &compiled.words)
        .expect("EVENT_GROUP explore loop passes validation");
}

#[test]
fn event_group_for_each_obj_with_adds_and_choose_may_is_allowed() {
    let words = event_group_words();
    let ops = assemble_text(
        "FOR_EACH_OBJ r0, #2, #5\n\
         CHOOSE_MAY r1, ctx.controller\n\
         JUMP_IF_NOT r1, #4\n\
         DESTROY r0\n\
         NEXT #0\n\
         RET",
    )
    .expect("assembles");
    assert_eq!(check_routine(&ops, 2, &words), Ok(()));
}

#[test]
fn choose_may_after_candidate_for_each_obj_is_allowed() {
    let words = creature_you_control_words();
    let ops = assemble_text(
        "FOR_EACH_OBJ r0, #0, #3\n\
         DESTROY r0\n\
         NEXT #0\n\
         CHOOSE_MAY r1, ctx.controller\n\
         RET",
    )
    .expect("assembles");
    assert_eq!(check_routine(&ops, 0, &words), Ok(()));
}

#[test]
fn choose_may_in_outer_for_each_seat_after_for_each_obj_is_allowed() {
    let words = creature_you_control_words();
    let ops = assemble_text(
        "FOR_EACH_SEAT r0, #0, #8\n\
         FOR_EACH_OBJ r1, #0, #4\n\
         DESTROY r1\n\
         NEXT #1\n\
         CHOOSE_MAY r2, r0\n\
         JUMP_IF_NOT r2, #7\n\
         DRAW r0, #1\n\
         NEXT #0\n\
         RET",
    )
    .expect("assembles");
    assert_eq!(check_routine(&ops, 0, &words), Ok(()));
}

#[test]
fn for_each_player_with_may_compiles() {
    let body = Body {
        effects: vec![Effect::ForEachPlayer(Box::new(ForEach {
            binding: 0,
            seats: Seats::All,
            body: vec![Effect::MayBy(
                PlayerRef::Bound(0),
                vec![Effect::Draw(PlayerSet::One(PlayerRef::Bound(0)), Value::Fixed(1))],
            )],
        }))],
        ..Default::default()
    };
    let compiled = routine::compile(&body, &Subtypes::default())
        .expect("ForEachPlayer with MayBy compiles");
    assert!(
        compiled
            .ops
            .iter()
            .any(|o| o.opcode == Opcode::ChooseMay as u8)
    );
}

#[test]
fn choose_may_inside_set_loop_is_refused() {
    let ops = assemble_text(
        "FOR_EACH_IN r0, s0, #5\n\
         CHOOSE_MAY r1, ctx.controller\n\
         JUMP_IF_NOT r1, #4\n\
         DESTROY r0\n\
         NEXT #0\n\
         RET",
    )
    .expect("assembles");
    assert_eq!(
        check_routine(&ops, 0, &[]).err().as_deref(),
        Some(CHOOSE_MAY_IN_OBJ_LOOP)
    );
}

#[test]
fn choose_may_in_set_loop_after_a_many_card_take_is_refused() {
    let ops = assemble_text(
        "TAKE_TOP s0, ctx.controller, #3\n\
         FOR_EACH_IN r0, s0, #6\n\
         CHOOSE_MAY r1, ctx.controller\n\
         JUMP_IF_NOT r1, #5\n\
         DESTROY r0\n\
         NEXT #1\n\
         RET",
    )
    .expect("assembles");
    assert_eq!(
        check_routine(&ops, 0, &[]).err().as_deref(),
        Some(CHOOSE_MAY_IN_OBJ_LOOP)
    );
}

#[test]
fn choose_may_in_set_loop_after_a_one_card_take_of_another_set_is_refused() {
    let ops = assemble_text(
        "TAKE_TOP s1, ctx.controller, #1\n\
         FOR_EACH_IN r0, s0, #6\n\
         CHOOSE_MAY r1, ctx.controller\n\
         JUMP_IF_NOT r1, #5\n\
         DESTROY r0\n\
         NEXT #1\n\
         RET",
    )
    .expect("assembles");
    assert_eq!(
        check_routine(&ops, 0, &[]).err().as_deref(),
        Some(CHOOSE_MAY_IN_OBJ_LOOP)
    );
}

#[test]
fn choose_may_in_set_loop_entered_past_its_one_card_take_is_refused() {
    let ops = assemble_text(
        "JUMP #2\n\
         TAKE_TOP s0, ctx.controller, #1\n\
         FOR_EACH_IN r0, s0, #7\n\
         CHOOSE_MAY r1, ctx.controller\n\
         JUMP_IF_NOT r1, #6\n\
         DESTROY r0\n\
         NEXT #2\n\
         RET",
    )
    .expect("assembles");
    assert_eq!(
        check_routine(&ops, 0, &[]).err().as_deref(),
        Some(CHOOSE_MAY_IN_OBJ_LOOP)
    );
}

#[test]
fn choose_may_in_per_seat_one_card_set_loop_is_allowed() {
    // Clash's shape (CR 701.30c): per seat, that seat's one revealed card.
    let ops = assemble_text(
        "FOR_EACH_SEAT r0, #0, #8\n\
         TAKE_TOP s0, r0, #1\n\
         FOR_EACH_IN r1, s0, #7\n\
         CHOOSE_MAY r2, r0\n\
         JUMP_IF_NOT r2, #6\n\
         SET_ADD s1, r1, #0\n\
         NEXT #2\n\
         NEXT #0\n\
         RET",
    )
    .expect("assembles");
    assert_eq!(check_routine(&ops, 0, &[]), Ok(()));
}

#[test]
fn choose_may_in_set_loop_without_a_back_edge_is_allowed() {
    // Explore's shape (CR 701.44a): the body sees the first object and leaves.
    let ops = assemble_text(
        "FOR_EACH_IN r0, s0, #5\n\
         CHOOSE_MAY r1, ctx.controller\n\
         JUMP_IF_NOT r1, #5\n\
         DESTROY r0\n\
         JUMP #5\n\
         RET",
    )
    .expect("assembles");
    assert_eq!(check_routine(&ops, 0, &[]), Ok(()));
}

#[test]
fn pile_pick_inside_a_set_loop_is_allowed() {
    // One choice between two piles (CR 700.3): yes keeps them, no swaps them.
    let ops = assemble_text(
        "FOR_EACH_IN r0, s0, #9\n\
         CHOOSE_MAY r1, ctx.controller\n\
         JUMP_IF r1, #6\n\
         SET_OP s3, s1, #1\n\
         SET_OP s1, s2, #1\n\
         SET_OP s2, s3, #1\n\
         MOVE_SET s1, #3, #0\n\
         MOVE_SET s2, #5, #0\n\
         NEXT #0\n\
         RET",
    )
    .expect("assembles");
    assert_eq!(check_routine(&ops, 0, &[]), Ok(()));
}

#[test]
fn per_object_yes_no_beside_a_pile_pick_in_a_set_loop_is_refused() {
    let ops = assemble_text(
        "FOR_EACH_IN r0, s0, #11\n\
         CHOOSE_MAY r1, ctx.controller\n\
         JUMP_IF r1, #6\n\
         SET_OP s3, s1, #1\n\
         SET_OP s1, s2, #1\n\
         SET_OP s2, s3, #1\n\
         MOVE_SET s1, #3, #0\n\
         CHOOSE_MAY r1, ctx.controller\n\
         JUMP_IF_NOT r1, #10\n\
         DESTROY r0\n\
         NEXT #0\n\
         RET",
    )
    .expect("assembles");
    assert_eq!(
        check_routine(&ops, 0, &[]).err().as_deref(),
        Some(CHOOSE_MAY_IN_OBJ_LOOP)
    );
}

#[test]
fn choose_may_after_a_set_loop_is_allowed() {
    let ops = assemble_text(
        "FOR_EACH_IN r0, s0, #3\n\
         DESTROY r0\n\
         NEXT #0\n\
         CHOOSE_MAY r1, ctx.controller\n\
         RET",
    )
    .expect("assembles");
    assert_eq!(check_routine(&ops, 0, &[]), Ok(()));
}

#[test]
fn census_no_choose_may_in_candidate_obj_loop() {
    let Some(dir) = ogram::default_dir() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let run = lower::census_with_tokens_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let (mut compiled, mut with_both, mut with_set_loop, mut bad) =
        (0usize, 0usize, 0usize, Vec::new());
    for l in run.cards.iter() {
        st.next_judged();
        let faces: Vec<&gx_ir::card::Card> = std::iter::once(&l.card).chain(&l.faces).collect();
        let levels: Vec<gx_compile::class::ClassBar> = l
            .levels
            .iter()
            .map(|lv| gx_compile::class::ClassBar {
                cost: lv.cost,
                first: lv.first,
            })
            .collect();
        let case = l.case.map(|m| gx_compile::case::CaseBar {
            to_solve: m.to_solve,
            solved_first: m.solved_first,
        });
        let rows = match layout::compile_lowered(&faces, l.layout, &levels, case, &st) {
            Ok(rows) => rows,
            Err(e) if e == CHOOSE_MAY_IN_OBJ_LOOP => {
                bad.push(l.oracle_id.clone());
                continue;
            }
            Err(_) => continue,
        };
        compiled += 1;
        for r in &rows {
            let routines = std::iter::once((r.ops.as_slice(), r.adds.len(), r.words.as_slice()))
                .chain(
                    r.abilities
                        .iter()
                        .map(|a| (a.ops.as_slice(), a.adds.len(), a.words.as_slice())),
                )
                .chain(
                    r.triggers
                        .iter()
                        .map(|t| (t.ops.as_slice(), t.adds.len(), t.words.as_slice())),
                );
            for (ops, adds, words) in routines {
                if let Err(e) = check_routine(ops, adds, words) {
                    bad.push(format!("{}: {e}", l.oracle_id));
                }
                if ops.iter().any(|o| o.opcode == Opcode::ChooseMay as u8) {
                    if ops.iter().any(|o| o.opcode == Opcode::ForEachObj as u8) {
                        with_both += 1;
                    }
                    if ops.iter().any(|o| o.opcode == Opcode::ForEachIn as u8) {
                        with_set_loop += 1;
                    }
                }
            }
        }
    }
    println!(
        "census: choose-may-obj-loop compiled {compiled}, routines-with-both {with_both}, \
         with-set-loop {with_set_loop}, violations {}",
        bad.len()
    );
    assert!(
        bad.is_empty(),
        "CHOOSE_MAY inside a candidate FOR_EACH_OBJ or a set FOR_EACH_IN: {bad:?}"
    );
    assert!(compiled > 0, "expected compiled pool cards");
    assert!(
        with_both > 0,
        "expected at least one compiled routine with EVENT_GROUP FOR_EACH_OBJ + CHOOSE_MAY"
    );
}
