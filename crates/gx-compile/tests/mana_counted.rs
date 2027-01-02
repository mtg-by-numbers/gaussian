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

/// The effect "add X mana of any one colour" lowers to (`Mana::Any`).
fn lowered_any() -> Effect {
    let unit = |c: &str| {
        format!(r#"{{"Amount":{{"amount":{{"kind":"Constant","args":1}},"color":"{c}"}}}}"#)
    };
    let all: Vec<String> = ["White", "Blue", "Black", "Red", "Green"]
        .iter()
        .map(|c| unit(c))
        .collect();
    let text = format!(
        r#"{{"kind":"AddMana","args":{{"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},
        "restriction":null,"mana":{{"Repeat":{{"amount":{ELVES},"choice":"Once",
        "production":{{"ChooseOne":[{}]}}}}}}}}}}"#,
        all.join(",")
    );
    ability::effect(&parse(text.as_bytes()).expect("sample JSON parses"))
        .expect("a counted choice lowers")
}

fn tap_body(e: Effect) -> Ability {
    Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Tap],
        },
        limits: Limits::default(),
        body: Body {
            targets: Vec::new(),
            effects: vec![e],
            ..Default::default()
        },
    }
}

/// CR 106.1, 605.1a: a counted number of mana of one chosen colour is one mana
/// ability per colour, in W U B R G order, each with the count's computed word.
#[test]
fn a_counted_choice_of_colour_is_one_mana_ability_per_colour() {
    let card = Card {
        types: vec![CardType::Creature],
        abilities: vec![tap_body(lowered_any())],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("a counted choice compiles");
    assert_eq!(row.abilities.len(), 5, "one ability per colour");
    for (ty, a) in (0..5u32).zip(&row.abilities) {
        assert!(a.mana, "605.1a: a mana ability");
        assert_eq!(adds_from_register(&a.ops), 1);
        assert!(has_pair(&a.words, base(ty)), "type {ty}: {:?}", a.words);
    }
}

/// CR 106.1, 608.2d: the same choice in a spell (or a trigger) is made as it
/// resolves: one `CHOOSE_VALUE`, then one computed `ADD_MANA` for each colour.
#[test]
fn a_counted_choice_of_colour_in_a_spell_is_chosen_on_resolution() {
    let card = Card {
        types: vec![CardType::Instant],
        abilities: vec![Ability::Spell(Body {
            targets: Vec::new(),
            effects: vec![lowered_any()],
            ..Default::default()
        })],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("a counted choice compiles");
    let ins = decoded(&row.ops);
    let of = |o: Opcode| ins.iter().filter(|i| i.op == o).count();
    assert_eq!(of(Opcode::ChooseValue), 1, "the colour is asked once");
    assert_eq!(adds_from_register(&row.ops), 5, "one arm per colour");
    for ty in 0..5 {
        assert!(row.words.contains(&base(ty)), "type {ty}: {:?}", row.words);
    }
}

/// CR 106.4, 107.1b, 122.1, 208.1: an amount read from the source's power or
/// its counters is a `GET` or `COUNT_COUNTERS` of `ctx.self` ahead of the
/// computed word, and a number below 0 is clamped to 0 before the word is built.
#[test]
fn an_amount_read_from_the_source_is_clamped_at_zero() {
    use gx_ir::arith::Expr;
    use gx_ir::effect::Counter;
    use gx_ir::filter::{ObjRef, Prop};
    use gx_ir::value::Value;
    for (expr, read) in [
        (Expr::Of(Prop::Power, ObjRef::Source), Opcode::Get),
        (Expr::CountersOn(Some(Counter::Charge), ObjRef::Source), Opcode::CountCounters),
    ] {
        let card = Card {
            types: vec![CardType::Creature],
            abilities: vec![tap_body(Effect::AddManaCounted {
                mana: gx_ir::effect::Mana::C,
                per: 1,
                count: Value::Expr(Box::new(expr)),
            })],
            ..Card::default()
        };
        let row = compile(&card, &Subtypes::default()).expect("the amount compiles");
        let a = &row.abilities[0];
        assert!(a.mana, "605.1a: a mana ability");
        let ins = decoded(&a.ops);
        let at = |o: Opcode| ins.iter().position(|i| i.op == o);
        let (r, mx, mn) = (at(read), at(Opcode::Max), at(Opcode::Min));
        assert!(r < mx && mx < mn, "read, clamp at 0, cap: {ins:?}");
        assert_eq!(adds_from_register(&a.ops), 1);
    }
}

/// CR 608.2h, 605.3b: a mana ability that sacrifices its source and reads the
/// source's counters or power would read it after it left, with no last-known
/// row held for a mana ability: refused by name, never a wrong number.
#[test]
fn a_sacrificed_source_read_after_it_left_refuses() {
    use gx_ir::arith::Expr;
    use gx_ir::effect::Counter;
    use gx_ir::filter::{ObjRef, ObjSet, Prop};
    use gx_ir::value::Value;
    for expr in [
        Expr::Of(Prop::Power, ObjRef::Source),
        Expr::CountersOn(Some(Counter::Charge), ObjRef::Source),
    ] {
        let card = Card {
            types: vec![CardType::Artifact],
            abilities: vec![Ability::Activated {
                cost: Cost {
                    parts: vec![
                        CostPart::Tap,
                        CostPart::Sacrifice {
                            set: ObjSet::One(ObjRef::Source),
                            count: 1,
                        },
                    ],
                },
                limits: Limits::default(),
                body: Body {
                    targets: Vec::new(),
                    effects: vec![Effect::AddManaCounted {
                        mana: gx_ir::effect::Mana::C,
                        per: 1,
                        count: Value::Expr(Box::new(expr)),
                    }],
                    ..Default::default()
                },
            }],
            ..Card::default()
        };
        assert_eq!(
            compile(&card, &Subtypes::default()).err().as_deref(),
            Some("engine:counters as it last existed")
        );
    }
}

/// The effect "add X mana in any combination of colours" counted by Elves.
fn lowered_each(colours: &[&str]) -> Effect {
    let unit = |c: &str| {
        format!(r#"{{"Amount":{{"amount":{{"kind":"Constant","args":1}},"color":"{c}"}}}}"#)
    };
    let all: Vec<String> = colours.iter().map(|c| unit(c)).collect();
    let text = format!(
        r#"{{"kind":"AddMana","args":{{"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},
        "restriction":null,"mana":{{"Repeat":{{"amount":{ELVES},"choice":"EachUnit",
        "production":{{"ChooseOne":[{}]}}}}}}}}}}"#,
        all.join(",")
    );
    ability::effect(&parse(text.as_bytes()).expect("sample JSON parses"))
        .expect("a pick for each unit lowers")
}

/// CR 106.1, 605.3b: a pick for each of a counted amount in a `{T}` ability is one mana ability with a loop
/// over the count, one pick a pass; the engine keeps what is left of the count across a pick.
#[test]
fn a_counted_pick_in_a_mana_ability_is_a_loop() {
    let card = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits::default(),
            body: Body {
                targets: Vec::new(),
                effects: vec![lowered_each(&["Red", "Green"])],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("a counted pick compiles");
    let [a] = &row.abilities[..] else {
        panic!("{} abilities", row.abilities.len());
    };
    assert!(a.mana);
    let ins = decoded(&a.ops);
    let count = |op| ins.iter().filter(|i| i.op == op).count();
    assert_eq!(count(Opcode::ChooseValue), 1, "one pick a pass");
    let head = ins.iter().position(|i| i.op == Opcode::JumpIfNot).expect("a test");
    let back = ins.iter().rposition(|i| i.op == Opcode::Jump).expect("a jump back");
    assert_eq!(ins[back].args[0], Arg::Imm(u16::try_from(head).unwrap()));
}

/// CR 106.1, 106.4, 608.2d: a pick for each of a counted amount, in a spell,
/// is a loop over the count: one `CHOOSE_VALUE` and one one-unit `ADD_MANA` per
/// type in the loop body, closed by a `JUMP` back to the test of the counter;
/// the constants are the one-unit words.
#[test]
fn a_counted_pick_in_a_spell_is_the_same_loop() {
    let card = Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(Body {
            targets: Vec::new(),
            effects: vec![lowered_each(&["Black", "Green"])],
            ..Default::default()
        })],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("a counted pick compiles");
    let ins = decoded(&row.ops);
    let count = |op| ins.iter().filter(|i| i.op == op).count();
    assert_eq!(count(Opcode::ChooseValue), 1, "one pick a pass");
    assert_eq!(count(Opcode::AddMana), 2, "one arm a type");
    let head = ins.iter().position(|i| i.op == Opcode::JumpIfNot).expect("a test");
    let back = ins.iter().rposition(|i| i.op == Opcode::Jump).expect("a jump back");
    assert_eq!(ins[back].args[0], Arg::Imm(u16::try_from(head).unwrap()));
    assert!(row.words.contains(&(base(2) | 1 << 16)), "{:?}", row.words);
    assert!(row.words.contains(&(base(4) | 1 << 16)), "{:?}", row.words);
}

/// CR 108.2, 707.12: a copy that waits in exile to be cast is no card there, and the count behind a mana
/// ability would take it for one (#7828), so a mana ability that counts in exile is refused by name.
#[test]
fn a_mana_ability_that_counts_in_exile_is_refused_by_name() {
    let exiled = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{
        "filter":{"kind":"CardType","args":"Artifact"},"kind":"Card","scope":{"Shared":"Exile"}}}}"#;
    let card = |abilities| Card {
        types: vec![CardType::Artifact],
        abilities,
        ..Card::default()
    };
    let body = Body {
        effects: vec![lowered(exiled, "Green")],
        ..Default::default()
    };
    let tap = Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Tap],
        },
        limits: Limits::default(),
        body: body.clone(),
    };
    let why = compile(&card(vec![tap]), &Subtypes::default()).expect_err("counted in exile");
    assert_eq!(why, "engine:mana counted in exile");
}
