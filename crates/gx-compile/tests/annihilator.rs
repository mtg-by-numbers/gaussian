//! Annihilator N (`gx_compile::mech::annihilator`, `gx_compile::layout::granted`;
//! CR 702.86a, 702.86b, 508.5): printed instances compile per instance to
//! `On::Attacks` (`this::SOURCE`); granted instances compile via `Op::GrantTrigger`.
//! Real cards cited by Oracle id only.

gx_alloc::install!();

use gx_compile::{filter::Subtypes, layout::compile, statics::Op};
use gx_front::{census::Schema, lower, ogram};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope, StaticAbility};
use gx_prog::op::{Opcode, d02_ir_program_filters::Op as ProgOp};
use gx_prog::spell::{On, this};

fn ann(n: u8) -> Ability {
    Ability::Keyword(Keyword::Annihilator(n))
}

fn creature(abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Creature],
        pt: Some((5, 5)),
        abilities,
        ..Card::default()
    }
}

fn has_op(ops: &[ProgOp], code: Opcode, c: Option<u16>) -> bool {
    ops.iter()
        .any(|o| o.opcode == code as u8 && c.is_none_or(|v| o.c == v))
}

#[test]
fn printed_and_granted_annihilator_compile() {
    let st = Subtypes::default();
    let r1 = compile(&creature(vec![ann(1)]), &st).expect("annihilator 1");
    let t0 = &r1.triggers[0];
    assert_eq!((r1.own_triggers, r1.triggers.len()), (1, 1));
    assert_eq!((t0.on, t0.this), (On::Attacks, this::SOURCE));
    assert!(has_op(&t0.ops, Opcode::ChooseObj, None) && has_op(&t0.ops, Opcode::MoveSet, None));
    assert!(!has_op(&t0.ops, Opcode::Add, None));

    let r3 = compile(&creature(vec![ann(2), ann(3)]), &st).expect("two instances");
    assert_eq!((r3.own_triggers, r3.triggers.len()), (2, 2));
    assert!(has_op(&r3.triggers[0].ops, Opcode::Add, Some(2 << 8)));
    assert!(has_op(&r3.triggers[1].ops, Opcode::Add, Some(3 << 8)));
    for bad in [0u8, 128] {
        let err = compile(&creature(vec![ann(bad)]), &st).unwrap_err();
        assert_eq!(err, "engine:annihilator amount");
    }

    let grant = |n| vec![Change::GrantAbility(Box::new(ann(n)))];
    let cont = Continuous {
        duration: Duration::EndOfTurn,
        changes: grant(2),
        on: Recipient::Objects(ObjSet::One(ObjRef::Source)),
    };
    let spell = Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(Body {
            effects: vec![Effect::Continuous(cont)],
            ..Default::default()
        })],
        ..Card::default()
    };
    let rs = compile(&spell, &st).expect("effect grant");
    assert_eq!((rs.own_triggers, rs.triggers.len()), (0, 1));
    assert_eq!(
        (rs.triggers[0].on, rs.effects.spell[0][0].op),
        (On::Attacks, Op::GrantTrigger(0))
    );

    let scope = Scope::Objects(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Type(CardType::Creature),
    });
    let lord = creature(vec![
        ann(2),
        Ability::Static(StaticAbility {
            scope,
            changes: grant(1),
            cond: None,
        }),
    ]);
    let rl = compile(&lord, &st).expect("static grant");
    assert_eq!((rl.own_triggers, rl.triggers.len()), (1, 2));
    assert_eq!(rl.statics[0].parts[0].op, Op::GrantTrigger(1));
}

#[test]
fn real_issue_3952_cards_lower_and_compile() {
    let Some(dir) = ogram::default_dir() else {
        println!("annihilator: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema types");
    let oids = [
        ("25a73cfc-a40d-47ea-a7b1-61c7b62a9e6c", 1usize, 0usize),
        ("1e9053b5-5cca-486c-9dd8-b198a7b666bf", 2, 1),
        ("8f48c43e-fa70-4c4f-bb88-be0526303453", 2, 1),
        ("597bce51-af89-4d13-9a97-667b4f4f4694", 1, 0),
    ];
    let mut seen = [false; 4];
    rel.faces(|f, _| {
        let Some(pos) = oids.iter().position(|&(id, _, _)| id == f.oracle_id) else {
            return;
        };
        if f.layout != "normal" || seen[pos] {
            return;
        }
        seen[pos] = true;
        let lowered = lower::judge(&schema, f).unwrap_or_else(|e| panic!("{}: {e:?}", f.oracle_id));
        let row = compile(&lowered.card, &Subtypes::default())
            .unwrap_or_else(|e| panic!("{}: {e}", f.oracle_id));
        assert_eq!(
            (usize::from(row.own_triggers), row.triggers.len()),
            (oids[pos].1, oids[pos].1 + oids[pos].2)
        );
    })
    .expect("faces decode");
    assert!(seen.iter().all(|&s| s), "seen: {seen:?}");
}
