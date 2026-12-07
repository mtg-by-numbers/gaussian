//! "Add {R} for each ..." (CR 106.4, 605.3b): a counted production compiles to
//! a mana ability (or a spell routine) whose one `ADD_MANA` takes a word
//! computed from the count: the type's word with no units plus the count
//! times the units each adds, capped at the word's one byte.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_front::json::parse;
use gx_front::lower::ability;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::CardType;
use gx_prog::op::{Arg, Instr, Opcode};

/// The unrestricted word of type `ty` with no units (`gx_state::event::mana`:
/// type in bits 8 to 11, the generic attribute 2 in bits 12 to 15).
const fn base(ty: u32) -> u32 {
    ty << 8 | 2 << 12
}

/// The effect the real "add {R} for each tapped land your opponents control"
/// and "add {G} for each Elf you control" lower to.
fn lowered(count: &str, colour: &str) -> Effect {
    let text = format!(
        r#"{{"kind":"AddMana","args":{{"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},
        "restriction":null,"mana":{{"Repeat":{{"amount":{count},"choice":"Once",
        "production":{{"Amount":{{"amount":{{"kind":"Constant","args":1}},"color":"{colour}"}}}}}}}}}}}}"#
    );
    ability::effect(&parse(text.as_bytes()).expect("sample JSON parses"))
        .expect("a counted production lowers")
}

const ELVES: &str = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{
    "filter":{"kind":"AllOf","args":[{"kind":"Subtype","args":"Elf"},
        {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]},
    "kind":"Permanent","scope":{"Shared":"Battlefield"}}}}"#;

const TAPPED_LANDS: &str = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{
    "filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Land"},
        {"kind":"ControlledBy","args":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}},
        {"kind":"Tapped"}]},
    "kind":"Permanent","scope":{"Shared":"Battlefield"}}}}"#;

fn decoded(ops: &[gx_prog::op::d02_ir_program_filters::Op]) -> Vec<Instr> {
    ops.iter()
        .map(|o| Instr::decode(*o).expect("a valid op"))
        .collect()
}

/// The `ADD_MANA`s of a routine: each must name a register, never a constant.
fn adds_from_register(ops: &[gx_prog::op::d02_ir_program_filters::Op]) -> usize {
    let adds: Vec<Instr> = decoded(ops)
        .into_iter()
        .filter(|i| i.op == Opcode::AddMana)
        .collect();
    for i in &adds {
        assert!(
            matches!(i.args[1], Arg::Reg(_)),
            "the word is computed: {i:?}"
        );
    }
    adds.len()
}

/// CR 605.1a, 106.4: a `{T}` ability counted by Elves is a mana ability whose
/// one `ADD_MANA` reads a computed word; its constants are the green word
/// with no units and the shift of one unit into the amount byte.
#[test]
fn a_counted_tap_ability_is_a_mana_ability_with_a_computed_word() {
    let card = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits::default(),
            body: Body {
                targets: Vec::new(),
                effects: vec![lowered(ELVES, "Green")],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("a counted production compiles");
    let a = &row.abilities[0];
    assert!(a.mana, "605.1a: no target, adds mana: a mana ability");
    assert_eq!(adds_from_register(&a.ops), 1);
    assert!(has_pair(&a.words, base(4)), "G is type 4: {:?}", a.words);
}

/// CR 106.4: the same count in a spell adds when the spell resolves.
#[test]
fn a_counted_spell_adds_from_a_computed_word() {
    let card = Card {
        types: vec![CardType::Instant],
        abilities: vec![Ability::Spell(Body {
            targets: Vec::new(),
            effects: vec![lowered(TAPPED_LANDS, "Red")],
            ..Default::default()
        })],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("a counted production compiles");
    assert_eq!(adds_from_register(&row.ops), 1);
    assert!(
        has_pair(&row.words, base(3)),
        "R is type 3: {:?}",
        row.words
    );
}

/// The word pair the counted `ADD_MANA` reads follows the count's filter words.
fn has_pair(words: &[u32], base: u32) -> bool {
    words.windows(2).any(|w| w == [base, 1 << 16])
}
