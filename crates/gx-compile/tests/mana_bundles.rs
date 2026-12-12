//! A filter land's mana ability (CR 106.1, 605.3b): a choice among bundles of
//! mana behind a cost with one hybrid pip compiles to one ability per half
//! and per bundle, six rows beside the land's `{T}: Add {C}`. Two hybrid
//! pips, or a Phyrexian one, keep the refusal. Invented cards only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{compile, identity};
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, FlexList, FlexPip, ManaCost};
use gx_ir::effect::{Body, Effect, Mana};
use gx_ir::filter::{CardType, Colour};

/// "`{R/G}`, `{T}`: Add `{R}{R}`, `{R}{G}` or `{G}{G}`" with the hybrid pips
/// of `flex`, beside "`{T}`: Add `{C}`".
fn filter_land(flex: &[FlexPip], out: [Mana; 2]) -> Card {
    let mut list = FlexList::EMPTY;
    for f in flex {
        assert!(list.push(*f));
    }
    let arm = |v: &[(Mana, u8)]| vec![Effect::AddMana(v.to_vec())];
    let choice = Effect::ChooseAmong(vec![
        arm(&[(out[0], 2)]),
        arm(&[(out[0], 1), (out[1], 1)]),
        arm(&[(out[1], 2)]),
    ]);
    let body = |e| Body {
        effects: vec![e],
        ..Default::default()
    };
    Card {
        types: vec![CardType::Land],
        abilities: vec![
            Ability::Activated {
                cost: Cost {
                    parts: vec![CostPart::Tap],
                },
                limits: Limits::default(),
                body: body(Effect::AddMana(vec![(Mana::C, 1)])),
            },
            Ability::Activated {
                cost: Cost {
                    parts: vec![
                        CostPart::Mana(ManaCost {
                            flex: list,
                            ..Default::default()
                        }),
                        CostPart::Tap,
                    ],
                },
                limits: Limits::default(),
                body: body(choice),
            },
        ],
        ..Card::default()
    }
}

const RG: FlexPip = FlexPip::Hybrid(Colour::R, Colour::G);

/// CR 106.1, 107.4e, 605.3b: `{C}`, then each half of the hybrid pip with
/// each bundle: 7 abilities. Cost and yield are read per row.
#[test]
fn the_six_rows_pay_a_half_and_make_a_bundle() {
    let st = Subtypes::default();
    let row = compile(&filter_land(&[RG], [Mana::U, Mana::B]), &st).expect("a filter land compiles");
    assert_eq!(row.abilities.len(), 7, "one {{C}} and 2 halves x 3 bundles");
    let r = |i: usize| (row.abilities[i].cost, row.abilities[i].adds.clone());
    assert_eq!(r(0).1, vec![(5, 1)], "the first ability adds {{C}}");
    // Pips: W U B R G C snow generic. Halves in printed order: R, then G.
    let bundles = [
        vec![(1, 2)],
        vec![(1, 1), (2, 1)],
        vec![(2, 2)],
    ];
    for (half, pip) in [(0usize, 3usize), (1, 4)] {
        for (k, want) in bundles.iter().enumerate() {
            let (cost, adds) = r(1 + half * 3 + k);
            let mut one = [0u8; 8];
            one[pip] = 1;
            assert_eq!(cost, one, "half {half}: one fixed pip");
            assert_eq!(&adds, want, "half {half}, bundle {k}");
            assert!(row.abilities[1 + half * 3 + k].mana, "a mana ability");
        }
    }
}

/// CR 903.4: the identity holds both halves of the cost and both outputs.
#[test]
fn identity_holds_both_halves_and_both_outputs() {
    let card = filter_land(&[RG], [Mana::U, Mana::B]);
    // W U B R G: U and B made, R and G in the cost.
    assert_eq!(identity(&card), 0b11110);
}

/// Two hybrid pips, or a Phyrexian one, cannot be chosen inside a mana
/// ability: the cost's refusal stands.
#[test]
fn two_hybrid_pips_or_a_phyrexian_pip_still_refuse() {
    let st = Subtypes::default();
    let two = compile(&filter_land(&[RG, RG], [Mana::U, Mana::B]), &st);
    assert!(two.is_err(), "two hybrid pips refuse");
    let phy = compile(
        &filter_land(&[FlexPip::Phyrexian(Colour::R)], [Mana::U, Mana::B]),
        &st,
    );
    assert!(phy.is_err(), "a Phyrexian pip refuses");
}
