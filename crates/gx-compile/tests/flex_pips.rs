//! Hybrid and Phyrexian mana pip side-list lowering and compilation
//! (CR 107.4e, 107.4f, 202.2, 202.3f, 202.3g, 903.4; issue #835).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::json::parse;
use gx_front::lower::ability::mana_cost;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, FlexPip as IrFlex, ManaCost};
use gx_ir::effect::{Body, Effect, Mana};
use gx_ir::filter::{CardType, Colour};
use gx_prog::spell::{FlexPip, leg};

fn creature_with(cost: ManaCost) -> Card {
    Card {
        types: vec![CardType::Creature],
        cost: Some(cost),
        pt: Some((2, 2)),
        ..Card::default()
    }
}

#[test]
fn hybrid_and_phyrexian_lower_and_compile_to_side_list() {
    let syms = parse(
        br#"[{"Generic":1},{"Hybrid":["White","Blue"]},{"MonocoloredHybrid":"Red"},{"Phyrexian":["Green"]},{"Phyrexian":["Black","Green"]}]"#,
    )
    .unwrap();
    let mc = mana_cost(&syms).unwrap();
    assert_eq!(mc.generic, 1);
    assert_eq!(mc.pips, [0; 6]);
    assert_eq!(mc.flex.len(), 4);
    // MV: 1 (generic) + 1 ({W/U}) + 2 ({2/R}) + 1 ({G/P}) + 1 ({B/G/P}) = 6.
    assert_eq!(mc.value(), 6);
    // Colours: W, U, B, R, G (all 5).
    assert_eq!(mc.colour_mask(), 0b1_1111);

    let row = layout::compile(&creature_with(mc), &Subtypes::default()).unwrap();
    assert_eq!(row.cost, [0, 0, 0, 0, 0, 0, 0, 1]);
    assert_eq!(row.mana_value, 6);
    // WUBRG + multicoloured bit (bit 6).
    assert_eq!(row.colours, 0b0101_1111);
    assert_eq!(row.identity, 0b1_1111);
    assert_eq!(
        row.flex,
        vec![
            FlexPip::hybrid(0, 1),
            FlexPip::two_generic(3),
            FlexPip::phyrexian(4),
            FlexPip::hybrid_phyrexian(2, 4),
        ]
    );
}

#[test]
fn ordinary_card_has_empty_side_list() {
    let syms = parse(br#"[{"Generic":2},{"Color":"Green"}]"#).unwrap();
    let mc = mana_cost(&syms).unwrap();
    assert!(mc.flex.is_empty());
    let row = layout::compile(&creature_with(mc), &Subtypes::default()).unwrap();
    assert!(row.flex.is_empty());
    assert_eq!(row.mana_value, 3);
    assert_eq!(row.colours, 1 << 4);
}

fn with_ability(cost: ManaCost, effects: Vec<Effect>) -> Card {
    let mut c = creature_with(ManaCost::default());
    c.abilities.push(Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Mana(cost), CostPart::Tap],
        },
        limits: Limits::default(),
        body: Body {
            effects,
            ..Body::default()
        },
    });
    c
}

/// CR 107.4e, 107.4f, 602.2b: an activated cost's hybrid and Phyrexian
/// symbols compile to announced legs, in printed order, beside its fixed
/// pips. On main this refused `engine:flex pip in ability cost`.
#[test]
fn flex_pips_in_an_activated_cost_compile_to_announced_legs() {
    let mut mc = ManaCost {
        generic: 1,
        ..ManaCost::default()
    };
    assert!(mc.flex.push(IrFlex::Hybrid(Colour::W, Colour::U)));
    assert!(mc.flex.push(IrFlex::Phyrexian(Colour::B)));
    let c = with_ability(mc, Vec::new());
    let row = layout::compile(&c, &Subtypes::default()).unwrap();
    let ab = &row.abilities[0];
    assert_eq!(ab.cost, [0, 0, 0, 0, 0, 0, 0, 1]);
    assert!(ab.tap);
    let flex: Vec<_> = ab
        .legs
        .iter()
        .filter(|l| l.kind == leg::FLEX_PIP)
        .map(|l| FlexPip::unpack(l.n))
        .collect();
    assert_eq!(flex, vec![FlexPip::hybrid(0, 1), FlexPip::phyrexian(2)]);
}

/// A mana ability resolves inside a payment, where nothing is announced
/// (CR 605.3a, 605.3b): its flex symbols still refuse by name.
#[test]
fn flex_pips_in_a_mana_ability_cost_refuse_by_name() {
    let mut mc = ManaCost::default();
    assert!(mc.flex.push(IrFlex::Phyrexian(Colour::B)));
    let c = with_ability(mc, vec![Effect::AddMana(vec![(Mana::B, 1)])]);
    assert_eq!(
        layout::compile(&c, &Subtypes::default()).unwrap_err(),
        "engine:flex pip in ability cost"
    );
}

/// Every [`FlexPip`] shape survives its leg's packing.
#[test]
fn a_flex_pip_packs_into_a_leg() {
    for p in [
        FlexPip::hybrid(0, 4),
        FlexPip::two_generic(3),
        FlexPip::phyrexian(2),
        FlexPip::hybrid_phyrexian(1, 4),
    ] {
        assert_eq!(FlexPip::unpack(p.pack()), p);
    }
}
