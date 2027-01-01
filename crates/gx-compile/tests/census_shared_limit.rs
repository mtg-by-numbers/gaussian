//! The class of #4812 (CR 603.2h, 603.2c): "this ability triggers only once each turn" over several
//! events is one limit of one ability. A split gives one trigger row for each event, so over every
//! card of the pinned release that compiles, two neighbouring once-each-turn rows with the same
//! routine are the events of one printed ability and the second must say it shares the first's
//! limit (`TriggerRow::once_with_prev`). And every limit of one a turn that the release parsed on a
//! card that compiles is on a trigger row, so none is lost on the way there (#6758). Without the
//! release it skips.

gx_alloc::install!();
use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, TriggerRow};
use gx_front::json::Value;
use gx_front::{lower, ogram};
use gx_prog::spell::{On, this};
use std::collections::BTreeMap;

fn limited(t: &TriggerRow) -> bool {
    t.this & this::ONCE_EACH_TURN != 0
}

/// Whether the row has the limit's mark: a counters row (`this` bit 0x10 on an
/// `On::Enter` row) has a bit of its own (`gx_view::trig_index::counters`).
fn marked(t: &TriggerRow) -> bool {
    if t.on == On::Enter && t.this & 0x10 != 0 {
        t.this & 0x40 != 0
    } else {
        limited(t)
    }
}

/// The parsed limits of one a turn in `v`.
fn parsed_limits(v: &Value) -> usize {
    match v {
        Value::Obj(m) => m
            .iter()
            .map(|(k, x)| usize::from(k == "per_turn" && x.int() == Some(1)) + parsed_limits(x))
            .sum(),
        Value::Arr(a) => a.iter().map(parsed_limits).sum(),
        _ => 0,
    }
}

fn same_body(a: &TriggerRow, b: &TriggerRow) -> bool {
    a.ops == b.ops && a.words == b.words && a.targets == b.targets && a.cond == b.cond
}

#[test]
fn every_limit_is_on_its_rows_and_a_split_ability_shares_it() {
    let Some(dir) = ogram::default_dir() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let run = lower::census_with_tokens_shared(&rel).expect("the faces decode");
    let mut parsed: BTreeMap<String, usize> = BTreeMap::new();
    rel.faces(|f, _| {
        let n = parsed_limits(&f.card);
        if n > 0 {
            *parsed.entry(f.oracle_id.clone()).or_default() += n;
        }
    })
    .expect("the faces decode");
    let st = Subtypes::default();
    let (mut split, mut broken) = (0, Vec::new());
    let (mut cards, mut lost) = (0, Vec::new());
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
        let Ok(rows) = layout::compile_lowered(&faces, l.layout, &levels, case, &st) else {
            continue;
        };
        if let Some(&n) = parsed.get(&l.oracle_id) {
            cards += 1;
            let marks = rows.iter().flat_map(|r| &r.triggers).filter(|t| marked(t));
            if marks.count() < n {
                lost.push(l.oracle_id.clone());
            }
        }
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
    println!("census: shared-limit split abilities {split}, cards with a limit {cards}");
    assert!(lost.is_empty(), "a parsed once-each-turn limit is on no trigger row: {lost:?}");
    assert!(cards >= 70, "the census found {cards} compiled cards with a limit");
    assert!(broken.is_empty(), "rows of one limited ability that do not share it: {broken:?}");
    assert!(split >= 2, "the census found {split} split abilities with a limit");
}
