//! "Becomes the creature type of your choice" (CR 205.3m, 608.2d, 613.1d) as a
//! resolved effect: one layer-4 part that reads the choice's register. Hand-built
//! release JSON.

gx_alloc::install!();

use gx_compile::effects::X_REGS;
use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::statics::Op;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};
use gx_prog::op::d02_ir_program_filters::Op as Raw;
use gx_prog::op::{Arg, CHOICE_TYPE, CHOICE_TYPE_EXCEPT, Instr, Opcode};

const CHOOSE: &str = r#"{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"ChooseValue","args":{"choosers":{"kind":"One","args":{"kind":"AbilityController"}},"kind":"CreatureType","terms":{"count":{"Exactly":{"kind":"Constant","args":1}},"except":[],"options":[],"ordered":false,"random":false,"secret":false,"unchosen":false}}}}}"#;
const BECOME: &str = r#"{"kind":"Effect","args":{"result":4294967294,"operation":{"kind":"CreateContinuousEffect","args":{"affected":{"Objects":{"kind":"One","args":{"kind":"Source"}}},"changes":[{"kind":"ChosenType","args":{"kind":"CreatureType","mode":"Set"}}],"duration":"EndOfTurn","evaluation":"Snapshot","source":{"kind":"Source"}}}}}"#;

fn card(instructions: &[&str]) -> FaceRec {
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Instant"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Color":"Blue"}}],"power_toughness":null}},"abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{}]}}}}}}]}}"#,
        instructions.join(",")
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(body.as_bytes()).expect("valid json"),
    }
}

/// CR 205.3m, 608.2d: the effect after a creature-type choice sets the creature types
/// from the registers.
#[test]
fn the_effect_after_the_choice_reads_the_registers() {
    let c = lower::lower(&card(&[CHOOSE, BECOME])).expect("lowers");
    let row = layout::compile(&c, &Subtypes::default()).expect("compiles");
    let part = &row.effects.spell[0][0];
    assert_eq!(part.op, Op::SetCreatureTypes(0));
    assert!(part.from_regs);
    assert_eq!(X_REGS.0 + 1, X_REGS.1);
}

/// With no choice before it, the effect has no type to read: it refuses by name.
#[test]
fn the_effect_with_no_choice_before_it_is_refused() {
    let c = lower::lower(&card(&[BECOME])).expect("lowers");
    let e = layout::compile(&c, &Subtypes::default()).expect_err("refused");
    assert_eq!(e, "engine:chosen type before choice");
}

/// How many times a routine reads its creature-type choice into the first X register, and
/// whether one of those reads finds another value: a register that is not the choice's, or one
/// that an op between the two names first (an op's first operand is what it writes).
fn choice_reads(ops: &[Raw]) -> (usize, bool) {
    let (mut read, mut lost) = (0, false);
    let (mut held, mut over) = (None, false);
    for i in ops.iter().filter_map(|&o| Instr::decode(o).ok()) {
        let from_reg = matches!(i.args[1], Arg::Reg(_));
        let of_type = [CHOICE_TYPE, CHOICE_TYPE_EXCEPT].map(Arg::Imm);
        if i.op == Opcode::ChooseValue && of_type.contains(&i.args[1]) {
            (held, over) = (Some(i.args[0]), false);
        } else if i.op == Opcode::Load && i.args[0] == Arg::Reg(X_REGS.0) && from_reg {
            read += 1;
            lost |= over || held != Some(i.args[1]);
        } else {
            over |= held == Some(i.args[0]);
        }
    }
    (read, lost)
}

/// CR 608.2d (#6749): over every card of the pinned release that compiles, an effect that sets
/// the chosen creature type reads the register the choice wrote, and nothing writes over it in
/// between. Without the release it skips.
#[test]
fn every_card_that_sets_a_chosen_type_reads_the_choice() {
    let Some(dir) = ogram::default_dir() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let run = lower::census_with_tokens_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let (mut read, mut lost) = (0, Vec::new());
    let sets = |t: &gx_compile::effects::Table| {
        t.iter()
            .flatten()
            .any(|p| p.from_regs && matches!(p.op, Op::SetCreatureTypes(_)))
    };
    for l in run.cards.iter() {
        st.next_judged();
        let faces: Vec<&gx_ir::card::Card> = std::iter::once(&l.card).chain(&l.faces).collect();
        let Ok(rows) = layout::compile_lowered(&faces, l.layout, &[], None, &st) else {
            continue;
        };
        for r in &rows {
            let spell = std::iter::once((&r.ops, &r.effects.spell));
            let abilities = r.abilities.iter().map(|a| &a.ops);
            let triggers = r.triggers.iter().map(|t| &t.ops);
            let bodies = spell
                .chain(abilities.zip(&r.effects.abilities))
                .chain(triggers.zip(&r.effects.triggers));
            for (ops, _) in bodies.filter(|b| sets(b.1)) {
                let (n, bad) = choice_reads(ops);
                read += n;
                if bad || n == 0 {
                    lost.push(l.oracle_id.clone());
                }
            }
        }
    }
    println!("census: chosen creature types set {read}, lost {}", lost.len());
    assert!(lost.is_empty(), "the chosen type is not what the effect reads: {lost:?}");
    assert!(read >= 10, "the census found {read} effects that set a chosen type");
}
