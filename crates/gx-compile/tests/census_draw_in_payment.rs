//! A draw that is replaced by a routine, which asks or looks at cards, can't be made while a cost is being paid:
//! the engine stops there by name (`gx-core`'s `control::replace::ran`). No compiled card leads there, for no mana
//! ability draws (CR 605.1a: one that moves a card from a library uses the stack) and no cost does. This fails
//! for the first card that can: the routine must run inside a payment first, or that card be refused by name.
//! Without the release it skips.

gx_alloc::install!();
use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::{lower, ogram};
use gx_ir::ability::Ability;
use gx_ir::cost::CostPart;
use gx_prog::op::Opcode;

/// Whether to pay `p` draws a card. Every part is named, so a new one is asked here too.
fn draws(p: &CostPart) -> bool {
    match p {
        CostPart::OneOf(costs) => costs.iter().any(|c| c.parts.iter().any(draws)),
        CostPart::Mana(_)
        | CostPart::Tap
        | CostPart::Untap
        | CostPart::Sacrifice { .. }
        | CostPart::Discard { .. }
        | CostPart::PayLife(_)
        | CostPart::RemoveCounters { .. }
        | CostPart::TapUntapped { .. }
        | CostPart::TapPower { .. }
        | CostPart::ReduceGenericEach { .. }
        | CostPart::Move { .. }
        | CostPart::ReduceGenericIf { .. }
        | CostPart::PutCountersOnSource { .. }
        | CostPart::Loyalty(_)
        | CostPart::LoyaltyX
        | CostPart::Behold(_)
        | CostPart::ManaAnyNumberOfTimes(_)
        | CostPart::DiscardHand
        | CostPart::TapX { .. }
        | CostPart::PayEnergy(_)
        | CostPart::PayEnergyAnyAmount
        | CostPart::SacrificeX { .. }
        | CostPart::ManaChosenX(_)
        | CostPart::CollectEvidence(_)
        | CostPart::Blight(_)
        | CostPart::Exert
        | CostPart::TapHost
        | CostPart::DiscardX { .. }
        | CostPart::ExileX { .. }
        | CostPart::RevealHand
        | CostPart::ManaCostOf(_)
        | CostPart::SacrificeAll { .. }
        | CostPart::PayEnergyOneOrMore
        | CostPart::ManaCounted { .. }
        | CostPart::RemoveCountersFrom { .. }
        | CostPart::RevealCards { .. } => false,
    }
}

#[test]
fn no_card_is_drawn_inside_a_payment() {
    let Some(dir) = ogram::default_dir() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let run = lower::census_with_tokens_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let (mut mana, mut drawing, mut found) = (0, 0, Vec::new());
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
        let paid = faces
            .iter()
            .flat_map(|f| &f.abilities)
            .any(|a| matches!(a, Ability::Activated { cost, .. } if cost.parts.iter().any(draws)));
        let mut inside = paid;
        for a in rows.iter().flat_map(|r| &r.abilities) {
            let draw = a.ops.iter().any(|o| o.opcode == Opcode::Draw as u8);
            mana += usize::from(a.mana);
            drawing += usize::from(draw);
            inside |= a.mana && draw;
        }
        if inside {
            found.push(l.oracle_id.clone());
        }
    }
    println!("census: mana abilities {mana}, abilities that draw {drawing}, both {found:?}");
    assert!(found.is_empty(), "draws while a cost is paid: {found:?}");
    assert!(
        mana > 1000 && drawing > 100,
        "the census found {mana} and {drawing}"
    );
}
