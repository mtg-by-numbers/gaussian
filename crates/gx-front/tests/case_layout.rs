//! `Layout::case` lowering (CR 720.1, 720.3a, 720.3c): a Case face lowers to
//! its ordinary abilities, the to-solve end-step trigger and the solved
//! abilities, with their indices beside the card in `Lowered::case`.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::{Ability, Step, TriggerEvent};
use gx_front::ir::card::Layout;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{PlayerRef, PlayerSet};
use gx_front::lower;
use gx_front::ogram;

#[test]
fn every_case_face_lowers_or_refuses_by_kind() {
    let Some(dir) = ogram::default_dir() else {
        println!("case_layout: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema types");
    let (mut faces, mut lowered) = (0usize, 0usize);
    rel.faces(|f, _| {
        if f.layout != "case" || !f.pool {
            return;
        }
        faces += 1;
        match lower::judge(&schema, f) {
            Ok(l) => {
                lowered += 1;
                assert_eq!(l.layout, Layout::Case);
            }
            Err(kinds) => assert!(!kinds.is_empty(), "a refusal names a kind"),
        }
    })
    .expect("faces read");
    println!("case_layout: {lowered} of {faces} Case faces lower");
    assert!(faces > 0, "the release has Case faces");
    assert!(lowered > 0, "at least one Case face lowers");
}

#[test]
fn a_case_lowers_its_to_solve_trigger_and_solved_abilities() {
    let Some(dir) = ogram::default_dir() else {
        println!("case_layout: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let all = lower::cached_shared(&rel).expect("the release lowers");
    let l = all
        .iter()
        .find(|l| l.layout == Layout::Case)
        .expect("a Case face lowers");
    let marks = l.case.expect("a Case carries its marks");
    let (solve, first) = (usize::from(marks.to_solve), usize::from(marks.solved_first));
    assert_eq!(first, solve + 1, "the solved abilities follow the trigger");
    assert!(
        first < l.card.abilities.len(),
        "at least one solved ability"
    );
    let Some(Ability::Triggered { event, body }) = l.card.abilities.get(solve) else {
        panic!("the to-solve ability is a trigger");
    };
    assert_eq!(
        *event,
        TriggerEvent::Step {
            step: Step::End,
            players: PlayerSet::One(PlayerRef::You),
        }
    );
    assert!(body.targets.is_empty());
    assert!(
        matches!(body.effects.as_slice(), [Effect::Intervening(_)]),
        "the body is the intervening condition alone"
    );
    assert!(l.levels.is_empty(), "a Case has no Class levels (CR 720.1)");
}
