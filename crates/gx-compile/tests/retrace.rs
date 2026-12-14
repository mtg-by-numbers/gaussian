//! Compilation of `Casting::Retrace` (CR 702.81a) into `flag::RETRACE`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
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

#[test]
fn real_retrace_faces_compile_with_retrace_flag() {
    let Some(dir) = ogram::default_dir() else {
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let idx = Index::open(&rel).expect("index opens");
    let st = Subtypes::default();
    for id in [
        "a21c85f3-482b-47e5-9321-0ca21e110bd8",
        "380e9992-b5d2-4fbe-a8c3-c37220846e0a",
        "05eccdee-84f8-42d5-b79c-36d081656915",
        "0f58f791-469a-4a22-996e-4906c0914858",
    ] {
        let lowered = idx
            .lower_one(id)
            .expect("oracle lookup ok")
            .unwrap_or_else(|| panic!("real retrace face {id} lowers"));
        let row = compile(&lowered.card, &st)
            .unwrap_or_else(|e| panic!("real retrace face {id} compiles: {e}"));
        assert!(
            row.casting.records.iter().any(gx_prog::casting::Casting::retrace),
            "{id} missing flag::RETRACE"
        );
    }
}

#[test]
fn jump_start_compiles_once_and_refuses_beside_retrace() {
    let st = Subtypes::default();
    let row = compile(
        &sorcery([0; 6], 1, vec![c_ab(Casting::JumpStart), c_ab(Casting::JumpStart)]),
        &st,
    )
    .expect("jump-start compiles");
    assert_eq!(row.casting.records.len(), 1);
    let r = row.casting.records[0];
    assert!(r.jump_start() && !r.retrace() && !r.flashback());
    let both = compile(&sorcery([0; 6], 1, vec![c_ab(Casting::Retrace), c_ab(Casting::JumpStart)]), &st);
    assert_eq!(both.err().as_deref(), Some("engine:jump-start cost"));
}

#[test]
fn escape_compiles_to_one_exile_leg_and_refuses_beside_other_legs() {
    use gx_ir::effect::Destination;
    let st = Subtypes::default();
    let yard = ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Not(Box::new(Filter::SameObject(gx_ir::filter::ObjRef::Source))),
    };
    let cost = Cost {
        parts: vec![
            CostPart::Mana(ManaCost { pips: [0, 0, 0, 2, 0, 0], generic: 2, ..ManaCost::default() }),
            CostPart::Move { set: yard, count: 3, to: Destination::Exile },
        ],
    };
    let esc = || c_ab(Casting::Escape(Box::new(cost.clone())));
    let row = compile(&sorcery([0; 6], 1, vec![esc()]), &st).expect("escape compiles");
    let r = row.casting.records[0];
    assert!(r.escape() && !r.alternative() && !r.flashback());
    assert_eq!(r.alt.kind, gx_prog::spell_legs::EXILE_FROM_GRAVEYARD);
    assert_eq!(r.alt.n, 3);
    let flash = c_ab(Casting::Retrace);
    let bad = compile(&sorcery([0; 6], 1, vec![flash, esc()]), &st);
    assert_eq!(bad.err().as_deref(), Some("engine:escape cost"));
}
