//! CR 107.4e, 605.3b: a hybrid, Phyrexian or two-generic symbol in a cost is announced, and a mana
//! ability has no step to announce one. So the compiler makes one ability of each half of a hybrid
//! symbol (`layout::mana_split`), and over every card of the pinned release that compiles no mana
//! ability keeps such a symbol: the payment judge leaves one out as "not known". Without the
//! release it skips.

gx_alloc::install!();
use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::{lower, ogram};
use gx_ir::ability::Ability;
use gx_ir::cost::CostPart;
use gx_prog::spell::leg;

/// Whether `a` is a mana ability with a symbol to announce in its cost.
fn flex(a: &Ability, st: &Subtypes) -> bool {
    let Ability::Activated { cost, limits, body } = a else {
        return false;
    };
    let part = |p: &CostPart| matches!(p, CostPart::Mana(m) if m.flex.iter().next().is_some());
    cost.parts.iter().any(part)
        && layout::mana_split(cost, limits, body, st).is_ok_and(|parts| parts.is_some())
}

#[test]
fn no_mana_ability_has_a_symbol_to_announce() {
    let Some(dir) = ogram::default_dir() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let run = lower::census_with_tokens_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let (mut mana, mut split, mut kept) = (0, 0, Vec::new());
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
        for (f, r) in faces.iter().zip(&rows) {
            let of_mana = r.abilities.iter().filter(|a| a.mana);
            mana += of_mana.clone().count();
            if of_mana.clone().any(|a| a.legs.iter().any(|l| l.kind == leg::FLEX_PIP)) {
                kept.push(l.oracle_id.clone());
            }
            split += usize::from(of_mana.count() > 1 && f.abilities.iter().any(|a| flex(a, &st)));
        }
    }
    println!("census: mana abilities {mana}, faces with a split symbol {split}, kept {kept:?}");
    assert!(kept.is_empty(), "a mana ability keeps a symbol to announce: {kept:?}");
    assert!(split >= 10, "the census found {split} faces with a split symbol");
}
