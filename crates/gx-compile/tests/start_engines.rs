//! Start your engines! and Max speed compilation (`gx_compile::mech`, `statics`,
//! `layout::parts`, `routine::flow`; CR 702.178a-b, 702.179a-f). Real cards
//! cited by Oracle id only.

gx_alloc::install!();

use gx_compile::{cycling, filter::Subtypes, layout::compile, statics::cond as scond};
use gx_front::{census::Schema, lower, ogram};
use gx_ir::ability::{Ability, ActCond, Limits, TriggerEvent};
use gx_ir::change::{Amount, Change};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_ir::statics::{Scope, StaticAbility, StaticCond};
use gx_ir::{card::Card, cost::Cost, flow::Cond, keyword::Keyword, value::Value};
use gx_prog::{filter::prop, op::Opcode, spell::{cond as tcond, leg}};

#[test]
fn start_engines_and_max_speed_ir_compile() {
    let gain1 = Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(1));
    let card = Card {
        types: vec![CardType::Creature],
        pt: Some((2, 2)),
        abilities: vec![
            Ability::Keyword(Keyword::StartYourEngines),
            Ability::Static(StaticAbility {
                scope: Scope::This,
                changes: vec![Change::Pump { power: Amount::Fixed(1), toughness: Amount::Fixed(1) }],
                cond: Some(StaticCond::MaxSpeed),
            }),
            Ability::Activated {
                cost: Cost::default(),
                limits: Limits { cond: Some(ActCond::MaxSpeed), ..Limits::default() },
                body: Body {
                    effects: vec![Effect::If {
                        cond: Cond::MaxSpeed(PlayerRef::You),
                        then: vec![gain1.clone()],
                        otherwise: Vec::new(),
                    }],
                    ..Body::default()
                },
            },
            Ability::Triggered {
                event: TriggerEvent::GainsLife(PlayerSet::One(PlayerRef::You)),
                body: Body {
                    effects: vec![Effect::Intervening(Cond::MaxSpeed(PlayerRef::You)), gain1],
                    ..Body::default()
                },
            },
        ],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!((row.statics.len(), row.statics[0].cond, row.statics[1].cond), (2, scond::START_YOUR_ENGINES, scond::MAX_SPEED));
    assert!(row.statics[0].parts.is_empty());
    assert!(row.abilities[0].legs.iter().any(|l| l.kind == leg::REQUIRES_CONTROL && l.n == leg::MAX_SPEED));
    assert!(row.abilities[0].ops.iter().any(|o| o.opcode == Opcode::Get as u8 && o.c == u16::from(prop::MAX_SPEED)));
    assert_eq!((row.triggers[0].cond.kind, row.triggers[0].cond.value, row.triggers[0].cond.cmp), (tcond::MAX_SPEED, 0, 0));
}

#[test]
fn real_issue_3947_cards_lower_and_compile() {
    let Some(dir) = ogram::default_dir() else {
        println!("start_engines: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("pinned release");
    let schema = Schema::new(&rel.schema).expect("schema");
    let oids = [
        "b5fa5651-d714-44d6-867b-be0e3224b7ed",
        "237758f3-84b2-4e5b-a2c7-b28c893e2790",
        "b4d970ed-f332-440c-8c2f-8a8a0191410b",
        "791b8ac8-8db8-44b4-8c85-fcc9017c17ef",
        "2af236b0-6b30-4ddc-8735-864d2ffad68e",
    ];
    let mut seen = [false; 5];
    rel.faces(|f, _| {
        let Some(pos) = oids.iter().position(|&id| id == f.oracle_id) else {
            return;
        };
        if f.layout != "normal" || seen[pos] {
            return;
        }
        seen[pos] = true;
        let l = lower::judge(&schema, f).unwrap_or_else(|e| panic!("{}: {e:?}", f.oracle_id));
        let r = compile(&l.card, &Subtypes::default()).unwrap_or_else(|e| panic!("{}: {e}", f.oracle_id));
        assert!(r.statics.iter().any(|s| s.cond == scond::START_YOUR_ENGINES));
        let ok = match pos {
            0 | 2 => r.abilities.iter().any(|a| a.zone == 0 && a.legs.iter().any(|l| l.n == leg::MAX_SPEED)),
            1 => r.abilities.iter().any(|a| a.zone == cycling::GRAVEYARD && a.legs.iter().any(|l| l.n == leg::MAX_SPEED)),
            3 => r.statics.iter().any(|s| s.cond == scond::MAX_SPEED),
            4 => r.triggers.iter().any(|t| t.cond.kind == tcond::MAX_SPEED),
            _ => unreachable!(),
        };
        assert!(ok, "missing expected MaxSpeed compile on {}", f.oracle_id);
    })
    .expect("faces decode");
    assert!(seen.iter().all(|&s| s), "seen: {seen:?}");
}
