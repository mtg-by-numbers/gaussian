//! Compilation of `Casting::Retrace` (CR 702.81a) into `flag::RETRACE`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::casting::Casting;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_prog::casting::flag;

fn sorcery(pips: [u8; 6], generic: u8, abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Sorcery],
        cost: Some(ManaCost { pips, generic, ..ManaCost::default() }),
        abilities,
        ..Card::default()
    }
}

fn c_ab(c: Casting) -> Ability {
    Ability::Casting(Box::new(c))
}

#[test]
fn retrace_compiles_deduplicates_and_combines_with_mana_reduction() {
    let st = Subtypes::default();
    let row = compile(&sorcery([0, 0, 0, 1, 0, 0], 1, vec![c_ab(Casting::Retrace)]), &st)
        .expect("retrace compiles");
    assert_eq!(row.casting.records.len(), 1);
    let r = row.casting.records[0];
    assert_eq!(r.flags, flag::RETRACE);
    assert!(r.retrace() && !r.flashback() && !r.yard());
    // CR 903.4: retrace adds no colour identity past the mana cost (Red = bit 3).
    assert_eq!(row.identity, 1 << 3);

    let dup = compile(&sorcery([0; 6], 1, vec![c_ab(Casting::Retrace), c_ab(Casting::Retrace)]), &st)
        .expect("duplicate retrace compiles");
    assert_eq!(dup.casting.records.len(), 1);

    let red = compile(
        &sorcery([0; 6], 2, vec![c_ab(Casting::Retrace), c_ab(Casting::ReduceSelf(vec![(None, 1)]))]),
        &st,
    )
    .expect("retrace with reduction compiles");
    assert_eq!(red.casting.records.len(), 2);
    assert!(red.casting.records[0].retrace() && red.casting.records[1].reduces());
}

#[test]
fn retrace_refuses_alternative_or_non_mana_additional_cost() {
    let st = Subtypes::default();
    let alt = Cost { parts: vec![CostPart::Mana(ManaCost { pips: [0, 1, 0, 0, 0, 0], ..ManaCost::default() })] };
    let disc = Cost { parts: vec![CostPart::Discard { count: 1, filter: Filter::Any, random: false }] };
    let sac = Cost {
        parts: vec![CostPart::Sacrifice {
            count: 1,
            set: ObjSet::Zone {
                zone: Zone::Battlefield,
                players: Some(PlayerSet::One(PlayerRef::You)),
                filter: Filter::Type(CardType::Creature),
            },
        }],
    };
    let bad = |abs, want| assert_eq!(compile(&sorcery([0; 6], 1, abs), &st).unwrap_err(), want);
    bad(vec![c_ab(Casting::AlternativeCost(Box::new(alt.clone()))), c_ab(Casting::Retrace)], "engine:retrace cost");
    bad(vec![c_ab(Casting::Retrace), c_ab(Casting::AlternativeCost(Box::new(alt)))], "engine:alternative cost");
    bad(vec![c_ab(Casting::Retrace), c_ab(Casting::AdditionalCost(Box::new(disc)))], "engine:additional cost count");
    bad(vec![c_ab(Casting::Retrace), c_ab(Casting::KickerCost(Box::new(sac)))], "engine:kicker count");
}
