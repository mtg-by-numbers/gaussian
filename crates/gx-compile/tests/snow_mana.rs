//! Snow mana symbol `{S}` compilation in spell, activated, keyword and
//! inline-payment costs (CR 107.4h, 202.3, 601.2h; issue #3944).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::lower;
use gx_front::ogram::{self, Release};
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_ir::keyword::Keyword;
use gx_ir::pay::Pay;
use gx_ir::value::Value;
use gx_prog::spell::{GENERIC, SNOW};

/// A snow artifact creature costing `{S}`.
const SNOW_SPELL_ID: &str = "29b925e9-1e98-471c-9b23-e0372ac86485";
/// A snow creature with a `{S}` activated pump ability.
const SNOW_ACTIVATE_ID: &str = "1bbcfbad-c4c5-4818-b73c-26d83f7fa22c";

fn release() -> Option<Release> {
    let Some(dir) = ogram::default_dir() else {
        println!("snow_mana: SKIP: {}", ogram::ABSENT);
        return None;
    };
    Some(Release::open(&dir).expect("the pinned release checks"))
}

fn creature_with(cost: ManaCost) -> Card {
    Card {
        types: vec![CardType::Creature],
        cost: Some(cost),
        pt: Some((2, 2)),
        ..Card::default()
    }
}

#[test]
fn snow_spell_cost_emits_snow_pip_and_mana_value_without_colour() {
    let mc = ManaCost {
        snow: 1,
        ..ManaCost::default()
    };
    let row = layout::compile(&creature_with(mc), &Subtypes::default()).unwrap();
    assert_eq!(row.cost, [0, 0, 0, 0, 0, 0, 1, 0]);
    assert_eq!(row.cost[SNOW], 1);
    assert_eq!(row.mana_value, 1);
    assert_eq!(row.colours, 0);
    assert_eq!(row.identity, 0);

    let mixed = ManaCost {
        pips: [0, 1, 0, 0, 0, 0],
        generic: 1,
        snow: 2,
        ..ManaCost::default()
    };
    let row = layout::compile(&creature_with(mixed), &Subtypes::default()).unwrap();
    assert_eq!(row.cost[1], 1);
    assert_eq!(row.cost[SNOW], 2);
    assert_eq!(row.cost[GENERIC], 1);
    assert_eq!(row.mana_value, 4);
    assert_eq!(row.colours, 1 << 1);
    assert_eq!(row.identity, 1 << 1);
}

#[test]
fn snow_activated_cost_emits_snow_pip() {
    let mut c = creature_with(ManaCost::default());
    c.abilities.push(Ability::Activated {
        cost: Cost {
            parts: vec![
                CostPart::Mana(ManaCost {
                    snow: 2,
                    generic: 1,
                    ..ManaCost::default()
                }),
                CostPart::Tap,
            ],
        },
        limits: Limits::default(),
        body: Body {
            effects: vec![Effect::GainLife(
                PlayerSet::One(PlayerRef::You),
                Value::Fixed(1),
            )],
            ..Body::default()
        },
    });
    let row = layout::compile(&c, &Subtypes::default()).unwrap();
    let ab = &row.abilities[0];
    assert_eq!(ab.cost[SNOW], 2);
    assert_eq!(ab.cost[GENERIC], 1);
    assert!(ab.tap);
    assert_eq!(row.identity, 0);
}

#[test]
fn snow_inline_payment_and_keyword_cost_emit_snow_pip() {
    use gx_prog::op::{Arg, Instr, Opcode};

    let snow_one = ManaCost {
        snow: 1,
        ..ManaCost::default()
    };
    let body = Body {
        effects: vec![Effect::Pay(Box::new(Pay {
            cost: Cost {
                parts: vec![CostPart::Mana(snow_one)],
            },
        }))],
        ..Body::default()
    };
    let c = gx_compile::routine::compile(&body, &Subtypes::default()).unwrap();
    let ask = c
        .ops
        .iter()
        .map(|o| Instr::decode(*o).expect("valid op"))
        .find(|i| i.op == Opcode::PayCost)
        .expect("PayCost op");
    let Arg::Imm(at) = ask.args[2] else {
        panic!("expected immediate cost offset: {ask:?}");
    };
    let words = &c.words[usize::from(at) - c.adds.len()..];
    assert_eq!(words[1 + SNOW / 4] >> (8 * (SNOW % 4)) & 0xff, 1);

    let mut creature = creature_with(ManaCost::default());
    creature
        .abilities
        .push(Ability::Keyword(Keyword::Ward(snow_one)));
    let row = layout::compile(&creature, &Subtypes::default()).unwrap();
    assert_eq!(row.mech.ward, Some([0, 0, 0, 0, 0, 0, 1, 0]));
}

#[test]
fn real_snow_cards_compile_with_snow_pips() {
    let Some(rel) = release() else { return };
    let lowered = lower::cached_shared(&rel).expect("cached");
    let find = |id: &str| {
        lowered
            .iter()
            .find(|l| l.oracle_id == id)
            .unwrap_or_else(|| panic!("{id} should lower"))
    };

    let spell_row = layout::compile(&find(SNOW_SPELL_ID).card, &Subtypes::default())
        .expect("real snow spell compiles");
    assert_eq!(spell_row.cost[SNOW], 1);
    assert_eq!(spell_row.mana_value, 1);
    assert_eq!(spell_row.colours, 0);

    let act_row = layout::compile(&find(SNOW_ACTIVATE_ID).card, &Subtypes::default())
        .expect("real snow activated creature compiles");
    assert!(
        act_row.abilities.iter().any(|a| a.cost[SNOW] == 1),
        "{SNOW_ACTIVATE_ID} should compile an activated ability with cost[SNOW] == 1"
    );
}
