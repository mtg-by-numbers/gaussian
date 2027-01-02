//! The cost-order census (CR 601.2h, 118.3): over every face of the pinned
//! release's pool that `layout::compile` accepts, count the activated
//! abilities with two or more non-mana cost parts, by shape. `unlocked` (over faces that compile; `unlocked-any-face` over every face) is the
//! shape this crate fixes: "this" leaves play (sacrifice, return, exile) in
//! the printed order before a part that needs the source (counters, untap), so
//! printed order pays nothing; the compiler now pays the self-leaving part
//! last. The other shapes are counted so a follow-up can see whether two
//! orders are each payable with different results (`life + sacrifice`,
//! `discard + exile from graveyard`). It prints `census: cost-order <shape>
//! <bodies>`, counts and kind names only, and skips, saying so, when the
//! release is absent.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::{lower, ogram};
use gx_ir::ability::Ability;
use gx_ir::cost::CostPart;
use gx_ir::effect::Destination;
use gx_ir::filter::{ObjRef, ObjSet};

/// "This" leaves play as the part is paid.
fn leaves(p: &CostPart) -> bool {
    match p {
        CostPart::Sacrifice { set, .. } => matches!(set, ObjSet::One(ObjRef::Source)),
        CostPart::Move { set, to, .. } => {
            matches!(set, ObjSet::One(ObjRef::Source))
                && matches!(to, Destination::Hand | Destination::Exile)
        }
        _ => false,
    }
}

/// The part reads or changes the source, so it needs it in play.
fn needs_source(p: &CostPart) -> bool {
    matches!(
        p,
        CostPart::RemoveCounters { .. }
            | CostPart::PutCountersOnSource { .. }
            | CostPart::Untap
            | CostPart::Loyalty(_)
            | CostPart::LoyaltyX
    )
}

fn non_mana(p: &&CostPart) -> bool {
    !matches!(p, CostPart::Mana(_) | CostPart::Tap)
}

#[test]
fn cost_order_census() {
    let Some(dir) = ogram::default_dir() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let (
        mut shape_in_pool,
        mut unlocked,
        mut printed_ok,
        mut life_sac,
        mut discard_yard,
        mut other,
        mut total,
    ) = (0, 0, 0, 0, 0, 0, 0);
    for c in cards.iter() {
        st.next_judged();
        let compiles = layout::compile(&c.card, &st).is_ok();
        for a in &c.card.abilities {
            let Ability::Activated { cost, .. } = a else {
                continue;
            };
            let parts: Vec<&CostPart> = cost.parts.iter().filter(non_mana).collect();
            if parts.len() < 2 {
                continue;
            }
            let first_leave = parts.iter().position(|p| leaves(p));
            if first_leave.is_some_and(|i| parts[i + 1..].iter().any(|p| needs_source(p))) {
                shape_in_pool += 1;
            }
            if !compiles {
                continue;
            }
            total += 1;
            let reads_after = |i: usize| parts[i + 1..].iter().any(|p| needs_source(p));
            let life = parts.iter().any(|p| matches!(p, CostPart::PayLife(_)));
            let sac = parts
                .iter()
                .any(|p| matches!(p, CostPart::Sacrifice { .. }));
            let discard = parts.iter().any(|p| matches!(p, CostPart::Discard { .. }));
            let yard = parts.iter().any(|p| matches!(p, CostPart::Move { .. }));
            match first_leave {
                Some(i) if reads_after(i) => unlocked += 1,
                Some(_) if parts.iter().any(|p| needs_source(p)) => printed_ok += 1,
                _ if life && sac => life_sac += 1,
                _ if discard && yard => discard_yard += 1,
                _ => other += 1,
            }
        }
    }
    println!("census: cost-order unlocked {unlocked}");
    println!("census: cost-order unlocked-any-face {shape_in_pool}");
    println!("census: cost-order self-leaving-already-last {printed_ok}");
    println!("census: cost-order life+sacrifice {life_sac}");
    println!("census: cost-order discard+exile-from-graveyard {discard_yard}");
    println!("census: cost-order other {other}");
    println!("census: cost-order bodies {total}");
    assert!(total != 0, "the walker stopped seeing the pool's costs");
}
