//! The class of #4812 (CR 603.2h, 603.2c): "this ability triggers only once each turn" over several
//! events is one limit of one ability. A split gives one trigger row for each event, so over every
//! card of the pinned release that compiles, two neighbouring once-each-turn rows with the same
//! routine are the events of one printed ability and the second must say it shares the first's
//! limit (`TriggerRow::once_with_prev`). Without the release it skips.

gx_alloc::install!();
use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, TriggerRow};
use gx_front::{lower, ogram};
use gx_prog::spell::this;

fn limited(t: &TriggerRow) -> bool {
    t.this & this::ONCE_EACH_TURN != 0
}

fn same_body(a: &TriggerRow, b: &TriggerRow) -> bool {
    a.ops == b.ops && a.words == b.words && a.targets == b.targets && a.cond == b.cond
}

#[test]
fn a_split_ability_with_a_limit_has_rows_that_share_it() {
    let Some(dir) = ogram::default_dir() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let run = lower::census_with_tokens_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let (mut split, mut broken) = (0, Vec::new());
    for l in run.cards.iter() {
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
        let Ok(rows) = layout::compile_lowered(&faces, l.layout, &levels, case, &st) else {
            continue;
        };
        for r in &rows {
            let mut any = false;
            for w in r.triggers.windows(2) {
                if limited(&w[0]) && limited(&w[1]) && same_body(&w[0], &w[1]) {
                    any = true;
                    if !w[1].once_with_prev {
                        broken.push(l.oracle_id.clone());
                    }
                }
            }
            split += usize::from(any);
        }
    }
    println!("census: shared-limit split abilities {split}");
    assert!(broken.is_empty(), "rows of one limited ability that do not share it: {broken:?}");
    assert!(split >= 2, "the census found {split} split abilities with a limit");
}
