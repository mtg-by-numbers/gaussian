//! CR 702.33g over the pinned release: every face whose lowered spell has a
//! `TargetKind::KickedOnly` target compiles to a spell whose `kicked_only`
//! targets come after its always targets. Selects by shape, never by name.
//! Skips, saying so, when the release is absent.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::{lower, ogram};
use gx_ir::ability::Ability;
use gx_ir::effect::TargetKind;

#[test]
fn kicked_only_faces_compile_with_marked_targets_last() {
    let Some(dir) = ogram::default_dir() else {
        println!("kicked-target: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let (mut found, mut compiled, mut after_always) = (0usize, 0usize, 0usize);
    for l in cards.iter() {
        st.next_judged();
        let has = l.card.abilities.iter().any(|a| match a {
            Ability::Spell(b) => b
                .targets
                .iter()
                .any(|t| matches!(t.kind, TargetKind::KickedOnly(_))),
            _ => false,
        });
        if !has {
            continue;
        }
        found += 1;
        let Ok(row) = layout::compile(&l.card, &st) else {
            continue;
        };
        compiled += 1;
        let marked: Vec<bool> = row.targets.iter().map(|t| t.kicked_only).collect();
        assert!(
            marked.contains(&true),
            "{}: no kicked_only target",
            l.oracle_id
        );
        let first = marked.iter().position(|&m| m).unwrap_or(0);
        after_always += usize::from(first > 0);
        assert!(
            marked[first..].iter().all(|&m| m),
            "{}: kicked_only targets are not last",
            l.oracle_id
        );
    }
    println!("kicked-target: faces {found}, compiled {compiled}, after always {after_always}");
    assert!(found > 0, "no face lowers a kicked-only target");
    assert!(compiled > 0, "no kicked-only face compiles");
    assert!(
        after_always > 0,
        "no compiled face has an always target first"
    );
}
